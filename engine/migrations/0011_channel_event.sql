-- Channel commands move from user chat to the AI turn's `croffle` tool
-- (engine/src/ai/tools.rs), which can also read recent channel messages
-- (engine/src/channels.rs, `Channels::recent`).

-- The `channel` event a received message was stored as, set in the
-- transaction that stores both. NULL for messages stored before this
-- migration, whose event cannot be told apart reliably; they are left out
-- of recent messages.
ALTER TABLE croffle.channel_messages
    ADD COLUMN event_cursor bigint UNIQUE REFERENCES croffle.events (cursor);

CREATE INDEX channel_messages_recent
    ON croffle.channel_messages (platform, room, event_cursor)
    WHERE event_cursor IS NOT NULL;

-- A `/say` or `/react` typed by a user and still awaiting approval would
-- otherwise be sent once approved, although users can no longer send
-- channel commands. Close each as an expired denial by its requesting
-- device, with the `approval_denied` event the engine writes for expired
-- approvals, so every device sees it closed. Approvals of AI turns carry
-- `ai_turn` and are closed by the engine when their turn ends.
--
-- The advisory lock is the event log's write lock (engine/src/events.rs),
-- so the cursors stay in commit order while another engine instance runs.
SELECT pg_advisory_xact_lock(7165912442795816564);

WITH closed AS (
    UPDATE croffle.approvals
    SET state = 'denied', decided_by = requested_by, decided_at = now()
    WHERE state = 'pending' AND room IS NOT NULL AND ai_turn IS NULL
    RETURNING id, session_id, requested_by
)
INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text)
SELECT closed.requested_by, 'approval_denied', s.bot_id, closed.session_id, closed.id, 'expired'
FROM closed
JOIN croffle.sessions s ON s.id = closed.session_id
ORDER BY closed.id;
