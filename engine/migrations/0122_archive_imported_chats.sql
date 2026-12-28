-- Import creates a fresh session and writes its nonempty transcript in
-- the same transaction. The first event is therefore an imported message
-- or its first fragment, even if the chat was later continued. Read just
-- that event via events_session_cursor. A later Restore must stick.
UPDATE croffle.sessions s SET archived = true
WHERE NOT s.archived AND NOT s.is_primary
    AND cardinality(s.members) = 0 AND NOT s.channel_only AND NOT s.connected_app
    AND (
        SELECT e.kind FROM croffle.events e
        WHERE e.session_id = s.id
        ORDER BY e.cursor LIMIT 1
    ) IN ('import_user', 'import_assistant', 'import_user_part', 'import_assistant_part');
