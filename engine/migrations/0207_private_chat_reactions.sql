-- Private-chat reactions use ordinary chat_react events, not another store.
-- Scope by workspace like every event index. Hidden deltas must not win over
-- visible ones after a rewind; undo brings them back through the same index.
-- Guard the expression as well as the partial predicate so the query is safe
-- with a sequential plan that evaluates it before its kind filter.
CREATE INDEX events_chat_reactions ON croffle.event_records (
    workspace_id,
    session_id,
    (CASE WHEN kind = 'chat_react' THEN (text::jsonb->>'of')::bigint END),
    cursor
) WHERE kind = 'chat_react' AND hidden_by = 0 AND room_seq = 0 AND deleted_by = 0;
