-- Schedules managed from a paired device (docs/adr/0330).
--
-- bot_id: the bot that answers, until now read from the turn the approval
-- belongs to. An edit from a device is approved without a turn, and a device
-- may choose any member of a group. NULL when no bot may answer: such a
-- schedule never runs. The worker still checks that the bot is of the chat.
-- revision: raised by every edit, so that one made meanwhile is not
-- overwritten.
-- paused: due_at stays as it was, but the schedule is not due.
-- requested_at: a device asked for one extra run that has not started yet.
ALTER TABLE croffle.schedules
    ADD COLUMN bot_id bigint REFERENCES croffle.bot_records (id),
    ADD COLUMN revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
    ADD COLUMN paused boolean NOT NULL DEFAULT false,
    ADD COLUMN requested_at timestamptz;

-- The rule the worker applied: the bot of the approval's turn while it is the
-- chat's bot or a member of its group, or the chat's bot for a direct chat's
-- schedule approved without a turn.
UPDATE croffle.schedules sc
SET bot_id = CASE
    WHEN a.ai_turn IS NULL AND cardinality(s.members) = 0 THEN s.bot_id
    ELSE (SELECT t.bot_id FROM croffle.events t
          WHERE t.cursor = a.ai_turn AND t.kind = 'ai_started' AND t.session_id = s.id
            AND (t.bot_id = s.bot_id OR t.bot_id = ANY (s.members)))
    END
FROM croffle.sessions s, croffle.approvals a
WHERE s.id = sc.session_id AND a.id = sc.approval_id;

-- What the worker looks for on every pass.
DROP INDEX croffle.schedules_due;
CREATE INDEX schedules_due ON croffle.schedules (due_at, id) WHERE NOT paused;
CREATE INDEX schedules_requested ON croffle.schedules (requested_at)
    WHERE requested_at IS NOT NULL;

-- The latest runs of a schedule, written in the transaction that starts one
-- (engine/src/chat/schedule.rs), which also drops those beyond the newest 20.
-- How a run ended is read from its events, never stored here, and neither is
-- any text. Runs go with their schedule, so one that happens once has none,
-- except those asked for before its time.
CREATE TABLE croffle.schedule_runs (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    schedule_id bigint NOT NULL REFERENCES croffle.schedules (id) ON DELETE CASCADE,
    -- The chat it ran in.
    session_id bigint NOT NULL REFERENCES croffle.session_records (id),
    -- Its first event: `scheduled`, `check_back`, or `reminder`.
    cursor bigint NOT NULL REFERENCES croffle.events (cursor),
    -- Its AI turn (cursor of `ai_started`); NULL for a reminder without AI.
    turn bigint REFERENCES croffle.events (cursor),
    -- Asked for by a device, not due.
    manual boolean NOT NULL,
    started_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX schedule_runs_schedule ON croffle.schedule_runs (schedule_id, id DESC);

-- The end of a turn is the first of these by its bot after its start. A chat
-- has many times more events of other kinds.
CREATE INDEX events_endings ON croffle.events (session_id, bot_id, cursor)
    WHERE kind IN ('assistant', 'ai_failed', 'ai_cancelled');

-- The first occurrence of a calendar recurrence strictly after as_of, for a
-- schedule given only by its rule: wall_time in zone every day, from Monday
-- to Friday, or on the ISO weekday (1 Monday; only for 'weekly').
-- croffle.schedule_next counts from an occurrence, so it gets one of the week
-- before last, and moves a wall time skipped by daylight saving as always.
CREATE FUNCTION croffle.schedule_first(
    zone text,
    recurrence text,
    weekday integer,
    wall_time time without time zone,
    as_of timestamptz
) RETURNS timestamptz
LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT croffle.schedule_next(
        (today - 7 - mod(extract(isodow FROM today)::integer - coalesce(weekday, 1) + 7, 7)
            + wall_time) AT TIME ZONE zone,
        zone, recurrence, NULL, wall_time, as_of)
    FROM (SELECT (as_of AT TIME ZONE zone)::date AS today) d
$$;
