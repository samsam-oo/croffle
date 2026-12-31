-- Pictures and files in friend and group chats (engine/src/people/files.rs).
SELECT set_config('croffle.workspace', 'primary', true);

ALTER TABLE croffle.event_records
    DROP CONSTRAINT events_image_kind,
    ADD CONSTRAINT events_image_kind CHECK (
        CASE kind
            WHEN 'user' THEN true
            WHEN 'post' THEN true
            WHEN 'import_user' THEN true
            WHEN 'import_assistant' THEN true
            WHEN 'assistant_images' THEN image_count > 0
            ELSE image_count = 0
        END
    ),
    DROP CONSTRAINT events_file_kind,
    ADD CONSTRAINT events_file_kind CHECK (
        CASE WHEN kind IN ('user', 'post') THEN image_count + file_count <= 6
            ELSE file_count = 0
        END
    );
CREATE INDEX events_post_files ON croffle.event_records (workspace_id, session_id, cursor)
    WHERE kind = 'post' AND image_count + file_count > 0;

-- Each participant has the pictures and files of a post beside their own event,
-- as those of any other message. A row with a `room` is this engine's own copy,
-- in the primary workspace, for whoever has none yet:
--
-- type: 'room', a picture as well. name: the ID of the file in its post, which
-- has everything else about it.
-- data: the original, then the text taken from it, `size` bytes with the
-- SHA-256 `digest` once it is whole.
-- source: the server to get it from, null once it is whole. `data` is the part
-- that arrived. The next request is due at `retry_at`; infinity is only when
-- somebody asks for it. `attempts` counts those without success.
ALTER TABLE croffle.chat_files
    ADD COLUMN room text CHECK (room ~ '^[0-9a-f]{32}$'),
    ADD COLUMN size integer CHECK (size BETWEEN 1 AND 11534336),
    ADD COLUMN digest text CHECK (digest ~ '^[0-9a-f]{64}$'),
    ADD COLUMN source text COLLATE "C",
    ADD COLUMN retry_at timestamptz,
    ADD COLUMN attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    DROP CONSTRAINT chat_files_type_check,
    ADD CONSTRAINT chat_files_type_check
        CHECK (type IN ('text', 'csv', 'xlsx', 'pdf', 'room') AND (type = 'room') = (room IS NOT NULL)),
    DROP CONSTRAINT chat_files_data_check,
    ADD CONSTRAINT chat_files_data_check
        CHECK (room IS NOT NULL OR octet_length(data) BETWEEN 1 AND 10485760),
    DROP CONSTRAINT chat_files_text_bytes_check,
    ADD CONSTRAINT chat_files_text_bytes_check
        CHECK (room IS NOT NULL OR text_bytes BETWEEN 1 AND 1048576),
    DROP CONSTRAINT chat_files_text,
    ADD CONSTRAINT chat_files_text CHECK (
        CASE WHEN type IN ('text', 'csv', 'room')
            THEN extracted IS NULL AND NOT truncated
            ELSE extracted IS NOT NULL
        END
    ),
    DROP CONSTRAINT chat_files_state,
    ADD CONSTRAINT chat_files_state CHECK (
        CASE
            WHEN room IS NOT NULL THEN
                num_nonnulls(upload_id, device_id, expires_at, event_cursor, position) = 0
                AND num_nonnulls(size, digest) = 2
                AND num_nonnulls(source, retry_at) IN (0, 2)
                AND CASE WHEN source IS NULL THEN octet_length(data) = size
                        ELSE octet_length(data) <= size END
            WHEN num_nonnulls(size, digest, source, retry_at) > 0 OR attempts > 0 THEN false
            WHEN event_cursor IS NULL
                THEN num_nonnulls(upload_id, device_id, expires_at) = 3 AND position IS NULL
            ELSE num_nonnulls(upload_id, device_id, expires_at) = 0 AND position IS NOT NULL
        END
    );
CREATE UNIQUE INDEX chat_files_room ON croffle.chat_files (workspace_id, room, name)
    WHERE room IS NOT NULL;
CREATE INDEX chat_files_wanted ON croffle.chat_files (workspace_id, source, retry_at)
    WHERE source IS NOT NULL;
