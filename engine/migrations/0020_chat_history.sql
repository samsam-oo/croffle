-- Paged chat history (engine/src/events.rs): a fresh connection replays
-- only the newest events, and older ones are read one session at a time.

-- `POST /api/chat/history`: one session's events around a cursor, in
-- either direction, without reading other sessions' events.
CREATE INDEX events_session_cursor ON croffle.events (session_id, cursor);

-- A fresh connection also gets the request of each still-pending approval
-- older than its window: the newest pending approvals, then each one's
-- `approval_requested` event.
CREATE INDEX approvals_pending ON croffle.approvals (id) WHERE state = 'pending';
CREATE INDEX events_approval_requests ON croffle.events (approval_id)
    WHERE kind = 'approval_requested';
