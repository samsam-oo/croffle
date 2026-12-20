-- Reminders and scheduled prompts (engine/src/ai/tools/schedule.rs). A row
-- is one active schedule of a chat: the engine inserts it only after a
-- device approved its exact text and timing, delivers each occurrence by
-- moving due_at to the next one (or deleting a one-time row) in the
-- transaction that posts the visible events, and deletes it on cancel.
-- Revoking the approving device deletes its schedules with it.
--
-- Clocks live here so every writer computes them the same way, from the
-- server's IANA time zone database:
--   croffle.schedule_zone   whether a name is a known IANA zone
--   croffle.schedule_at     local wall time text in a zone -> instant
--   croffle.schedule_local  instant -> local wall time text in a zone
--   croffle.schedule_next   the next occurrence after an instant

CREATE TABLE croffle.schedules (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    session_id bigint NOT NULL REFERENCES croffle.sessions (id),
    -- The device that approved the schedule.
    device_id bigint NOT NULL REFERENCES croffle.devices (id) ON DELETE CASCADE,
    approval_id bigint NOT NULL UNIQUE REFERENCES croffle.approvals (id),
    -- 'reminder' posts the text as is; 'prompt' runs it as a scheduled AI turn.
    kind text NOT NULL CHECK (kind IN ('reminder', 'prompt')),
    body text NOT NULL CHECK (octet_length(body) BETWEEN 1 AND 2048),
    -- The next occurrence.
    due_at timestamptz NOT NULL,
    -- IANA zone name, as accepted by croffle.schedule_zone.
    zone text NOT NULL,
    recurrence text NOT NULL
        CHECK (recurrence IN ('once', 'daily', 'weekdays', 'weekly', 'interval')),
    -- Period of an 'interval' schedule in seconds of absolute time.
    every_seconds integer CHECK (every_seconds BETWEEN 900 AND 31536000),
    -- Original wall time of a calendar schedule, kept so occurrences return
    -- to it after one moved by a daylight saving gap.
    local_time time without time zone,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((recurrence = 'interval') = (every_seconds IS NOT NULL)),
    CHECK ((recurrence IN ('daily', 'weekdays', 'weekly')) = (local_time IS NOT NULL))
);

CREATE INDEX schedules_due ON croffle.schedules (due_at, id);
CREATE INDEX schedules_session ON croffle.schedules (session_id, due_at, id);
-- Serves the cascade when a device is revoked.
CREATE INDEX schedules_device ON croffle.schedules (device_id);

-- Whether zone_name is exactly (case included) a zone of the server's time
-- zone database. 'posixrules' and 'Factory' are database internals, not
-- places. NULL is not a zone.
CREATE FUNCTION croffle.schedule_zone(zone_name text) RETURNS boolean
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT coalesce(zone_name NOT IN ('posixrules', 'Factory'), false)
        AND EXISTS (SELECT 1 FROM pg_catalog.pg_timezone_names WHERE name = zone_name)
$$;

-- The instant of local_stamp, a wall time 'YYYY-MM-DDTHH:MM:SS' (exactly
-- that form, no offset or fraction) in zone_name. NULL, never an error,
-- for anything else: another form, a date or time that does not exist on
-- the calendar or clock (02-30, 24:00:00, :60), year 0000, a zone
-- croffle.schedule_zone rejects, or a wall time skipped by a daylight
-- saving gap in that zone. A wall time that occurs twice when clocks fall
-- back is the later instant, PostgreSQL's convention (the offset in force
-- after the transition).
CREATE FUNCTION croffle.schedule_at(local_stamp text, zone_name text) RETURNS timestamptz
LANGUAGE plpgsql STABLE PARALLEL SAFE AS $$
DECLARE
    parts text[];
    wall timestamp;
    instant timestamptz;
BEGIN
    parts := regexp_match(
        local_stamp,
        '^([0-9]{4})-([0-9]{2})-([0-9]{2})T([0-9]{2}):([0-9]{2}):([0-9]{2})$'
    );
    IF parts IS NULL OR NOT croffle.schedule_zone(zone_name) THEN
        RETURN NULL;
    END IF;
    -- Each field in range before make_date or make_timestamp sees it, so
    -- neither raises nor normalizes.
    IF parts[1]::integer < 1
        OR parts[2]::integer NOT BETWEEN 1 AND 12
        OR parts[3]::integer < 1
        OR parts[4]::integer > 23
        OR parts[5]::integer > 59
        OR parts[6]::integer > 59
    THEN
        RETURN NULL;
    END IF;
    IF parts[3]::integer > extract(day FROM
        make_date(parts[1]::integer, parts[2]::integer, 1) + interval '1 month - 1 day')
    THEN
        RETURN NULL;
    END IF;
    wall := make_timestamp(
        parts[1]::integer, parts[2]::integer, parts[3]::integer,
        parts[4]::integer, parts[5]::integer, parts[6]::double precision
    );
    instant := wall AT TIME ZONE zone_name;
    -- A skipped wall time comes back as a different one.
    IF (instant AT TIME ZONE zone_name) <> wall THEN
        RETURN NULL;
    END IF;
    RETURN instant;
END
$$;

-- instant as wall time 'YYYY-MM-DDTHH:MM:SS' in zone_name, fraction cut.
CREATE FUNCTION croffle.schedule_local(instant timestamptz, zone_name text) RETURNS text
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT to_char(instant AT TIME ZONE zone_name, 'YYYY-MM-DD"T"HH24:MI:SS')
$$;

-- The first occurrence of a schedule strictly after both its current
-- occurrence due_at and as_of, and for calendar recurrences on a later
-- day than due_at's; NULL for 'once'. Missed occurrences are
-- skipped, never replayed, and the grid never drifts:
--   interval  due_at plus a whole number of every_seconds of absolute
--             time, unaffected by daylight saving.
--   daily     local_time on the next day it is due, in zone.
--   weekdays  the same, Monday to Friday only.
--   weekly    the same, on the ISO weekday of the day due_at belongs to.
-- due_at may be any instant, such as one a relative delay reached; its
-- local wall time should then be local_time.
-- A local_time skipped by a daylight saving gap on some day occurs once,
-- moved forward by the gap (02:30 becomes 03:30); one that occurs twice
-- occurs once, at the later instant. Later days return to local_time.
-- Raises on arguments no schedule row can have.
CREATE FUNCTION croffle.schedule_next(
    due_at timestamptz,
    zone text,
    recurrence text,
    every_seconds integer,
    local_time time without time zone,
    as_of timestamptz
) RETURNS timestamptz
LANGUAGE plpgsql STABLE PARALLEL SAFE AS $$
DECLARE
    since timestamptz := greatest(due_at, as_of);
    due_day date;
    weekday integer;
    occurs_on date;
    candidate timestamptz;
BEGIN
    IF due_at IS NULL OR as_of IS NULL OR zone IS NULL THEN
        RAISE EXCEPTION 'schedule_next needs due_at, zone, and as_of';
    END IF;
    CASE recurrence
    WHEN 'once' THEN
        RETURN NULL;
    WHEN 'interval' THEN
        IF every_seconds IS NULL OR every_seconds < 1 THEN
            RAISE EXCEPTION 'an interval schedule needs a positive every_seconds';
        END IF;
        RETURN due_at + make_interval(secs => (
            (floor(extract(epoch FROM since - due_at) / every_seconds) + 1) * every_seconds
        )::double precision);
    WHEN 'daily', 'weekdays', 'weekly' THEN
        IF local_time IS NULL THEN
            RAISE EXCEPTION 'a % schedule needs local_time', recurrence;
        END IF;
        -- The day due_at belongs to: its local date, or the day before
        -- when local_time on that day was skipped past midnight. Its own
        -- occurrence is due_at, even when due_at is the earlier of two
        -- instants of a doubled local_time, so the next one is on a later
        -- day.
        due_day := (due_at AT TIME ZONE zone)::date;
        IF ((due_day - 1) + local_time) AT TIME ZONE zone = due_at THEN
            due_day := due_day - 1;
        END IF;
        weekday := extract(isodow FROM due_day);
        -- From the day after due_day, or from the day before since's local
        -- date, as that day's occurrence may have been moved past since's
        -- midnight; ten days cover a week plus both ends.
        occurs_on := greatest(due_day + 1, (since AT TIME ZONE zone)::date - 1);
        FOR step IN 1..10 LOOP
            IF NOT (recurrence = 'weekdays' AND extract(isodow FROM occurs_on) > 5)
                AND NOT (recurrence = 'weekly' AND extract(isodow FROM occurs_on) <> weekday)
            THEN
                candidate := (occurs_on + local_time) AT TIME ZONE zone;
                IF candidate > since THEN
                    RETURN candidate;
                END IF;
            END IF;
            occurs_on := occurs_on + 1;
        END LOOP;
        RAISE EXCEPTION 'no % occurrence after %', recurrence, since;
    ELSE
        RAISE EXCEPTION 'unknown recurrence %', coalesce(recurrence, 'NULL');
    END CASE;
END
$$;
