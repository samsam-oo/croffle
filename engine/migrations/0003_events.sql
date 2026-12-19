-- The engine's single shared event log: one ordered stream that every active
-- device replays by cursor. Writers serialize on an advisory lock in
-- engine/src/events.rs before the cursor is allocated, so cursors commit in
-- increasing order; gaps from rolled-back writers are allowed.
--
-- The checks mirror the wire rules for `croffle.v1.Event` so that a stored
-- event can always be sent to a client.
CREATE TABLE croffle.events (
    cursor bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    -- Device that caused the event, taken from the authenticated caller.
    actor_id bigint NOT NULL REFERENCES croffle.devices (id),
    kind text NOT NULL CHECK (kind ~ '^[a-z][a-z0-9_]{0,63}$'),
    -- 0 means "not relevant for this kind".
    bot_id bigint NOT NULL CHECK (bot_id >= 0),
    session_id bigint NOT NULL CHECK (session_id >= 0),
    approval_id bigint NOT NULL CHECK (approval_id >= 0),
    text text NOT NULL CHECK (octet_length(text) <= 16384)
);

-- Append-only: refuse UPDATE, DELETE, and TRUNCATE, even when they would
-- touch no rows. This guards against engine bugs, not against a role that
-- can drop or disable the trigger.
CREATE FUNCTION croffle.refuse_event_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'croffle.events is append-only'
        USING ERRCODE = 'insufficient_privilege';
END
$$;

CREATE TRIGGER events_append_only
    BEFORE UPDATE OR DELETE OR TRUNCATE ON croffle.events
    FOR EACH STATEMENT EXECUTE FUNCTION croffle.refuse_event_mutation();
