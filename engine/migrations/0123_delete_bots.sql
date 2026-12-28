-- Keep the identities, foreign keys, triggers and history of bots and their
-- fixed-membership chats. The original names are automatically updatable
-- views with the same columns; only retirement writes the tombstones.
ALTER TABLE croffle.bots RENAME TO bot_records;
ALTER TABLE croffle.sessions RENAME TO session_records;
ALTER TABLE croffle.bot_records ADD COLUMN deleted_at timestamptz;
ALTER TABLE croffle.session_records ADD COLUMN deleted_at timestamptz;

CREATE VIEW croffle.bots AS
SELECT id, name, is_default, created_by, created_at, profile_photo, profile_named
FROM croffle.bot_records WHERE deleted_at IS NULL;

CREATE VIEW croffle.sessions AS
SELECT id, bot_id, lease, lease_expires, created_at, ai_turn, cancel_requested,
       is_primary, members, title, folder_id, pinned, archived, auto_title,
       parallel_turns, placed_by_hand, channel_only, notes, notes_version, connected_app
FROM croffle.session_records WHERE deleted_at IS NULL;

-- The roster and chat limits apply to active rows, not all past generations.
CREATE INDEX active_bots ON croffle.bot_records (id) WHERE deleted_at IS NULL;
CREATE INDEX active_sessions ON croffle.session_records (id) WHERE deleted_at IS NULL;

-- The lead's foreign key alone now proves only that it once existed. Check
-- every participant on insert, including in channel-only chats. Hold these
-- locks until commit: deletion takes FOR UPDATE on its bot before looking
-- for sessions. A waiting insert rechecks the active view after that lock.
CREATE OR REPLACE FUNCTION croffle.sessions_fixed() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    found_members integer;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF (NEW.bot_id, NEW.is_primary, NEW.members)
            IS DISTINCT FROM (OLD.bot_id, OLD.is_primary, OLD.members)
        THEN
            RAISE EXCEPTION 'a chat keeps its bots' USING ERRCODE = '55000';
        END IF;
    ELSIF cardinality(NEW.members) = 0 THEN
        PERFORM id FROM croffle.bots WHERE id = NEW.bot_id FOR KEY SHARE;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'a chat needs an active bot' USING ERRCODE = '23503';
        END IF;
    ELSE
        PERFORM id FROM croffle.bots WHERE id = ANY (NEW.members) FOR KEY SHARE;
        GET DIAGNOSTICS found_members = ROW_COUNT;
        IF found_members <> cardinality(NEW.members) THEN
            RAISE EXCEPTION 'group members are distinct active bots' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END
$$;
