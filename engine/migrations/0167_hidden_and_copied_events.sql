-- Taking messages back and copying them (docs/adr/0364, docs/adr/0365).
--
-- The log stays append-only: no event is deleted or changed, and what is done
-- is itself an event (`chat_rewound`, `chat_restored`). Two marks beside each
-- event follow from those and hold nothing else:
--
-- hidden_by: the `chat_rewound` event that took it back, zero while it shows.
-- Undoing that sets it back to zero.
-- origin: the event it repeats, zero for an original: in a forked chat every
-- copied one, and the ending of a reply whose rest was taken back. It is the
-- first original, whose pictures and files it shows (croffle.chat_images,
-- croffle.chat_files), and never counts again as something new.
--
-- As for croffle.sessions (0123), the original name is an automatically
-- updatable view of what shows, so that every reader, also one written
-- later, leaves out what was taken back. Few places read the table: what
-- hides, restores and copies (engine/src/chat/rewind.rs, fork.rs), and what
-- must know how something ended even when it no longer shows. A foreign key,
-- index or trigger needs the table.
--
-- The constant defaults fill existing events without rewriting the table.
ALTER TABLE croffle.events RENAME TO event_records;
ALTER TABLE croffle.event_records
    ADD COLUMN hidden_by bigint NOT NULL DEFAULT 0 CHECK (hidden_by >= 0),
    ADD COLUMN origin bigint NOT NULL DEFAULT 0,
    ADD CONSTRAINT events_origin CHECK (origin = 0 OR (origin > 0 AND origin < cursor));
CREATE INDEX events_hidden ON croffle.event_records (hidden_by) WHERE hidden_by <> 0;

-- Everything but `hidden_by` stays refused, even when no row is touched.
DROP TRIGGER events_append_only ON croffle.event_records;
CREATE TRIGGER events_append_only
    BEFORE UPDATE OF cursor, actor_id, kind, bot_id, session_id, approval_id, text,
            created_at_ms, image_count, call_id, file_count, reply_to, origin
        OR DELETE OR TRUNCATE ON croffle.event_records
    FOR EACH STATEMENT EXECUTE FUNCTION croffle.refuse_event_mutation();

CREATE VIEW croffle.events AS
SELECT cursor, actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms,
       image_count, call_id, file_count, reply_to, origin
FROM croffle.event_records WHERE hidden_by = 0;
