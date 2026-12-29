-- Files people attach to a chat message (engine/src/files.rs): text, CSV,
-- .xlsx and PDF. An event holds only how many it has; names, bytes and text
-- stay here and are read by paired devices and the bots of the chat.
--
-- The constant default fills existing events without rewriting the table or
-- touching the append-only trigger.
ALTER TABLE croffle.events
    ADD COLUMN file_count integer NOT NULL DEFAULT 0
        CHECK (file_count BETWEEN 0 AND 6),
    ADD CONSTRAINT events_file_kind CHECK (
        CASE kind
            WHEN 'user' THEN image_count + file_count <= 6
            ELSE file_count = 0
        END
    );

-- One row per file, with the upload state of `chat_images` (0064): an upload
-- waits under its random `upload_id` for the device that sent it, until
-- `expires_at`, and sending the message moves the same row to its event.
CREATE TABLE croffle.chat_files (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    upload_id text UNIQUE CHECK (upload_id ~ '^[0-9a-f]{32}$'),
    device_id bigint REFERENCES croffle.devices (id) ON DELETE CASCADE,
    expires_at timestamptz,
    event_cursor bigint REFERENCES croffle.events (cursor),
    -- 0-based place among the files of the event.
    position smallint CHECK (position BETWEEN 0 AND 5),
    name text NOT NULL CHECK (
        char_length(name) BETWEEN 1 AND 128 AND name !~ '[[:cntrl:]/\\]'
    ),
    type text NOT NULL CHECK (type IN ('text', 'csv', 'xlsx', 'pdf')),
    -- The original file.
    data bytea NOT NULL CHECK (octet_length(data) BETWEEN 1 AND 10485760),
    -- The text the device took from an .xlsx or PDF; the original of the
    -- other types is their text, as UTF-8 without NUL.
    extracted text,
    truncated boolean NOT NULL DEFAULT false,
    text_bytes integer NOT NULL
        GENERATED ALWAYS AS (coalesce(octet_length(extracted), octet_length(data))) STORED
        CHECK (text_bytes BETWEEN 1 AND 1048576),
    UNIQUE (event_cursor, position),
    CONSTRAINT chat_files_text CHECK (
        CASE WHEN type IN ('text', 'csv')
            THEN extracted IS NULL AND NOT truncated
            ELSE extracted IS NOT NULL
        END
    ),
    CONSTRAINT chat_files_state CHECK (
        CASE WHEN event_cursor IS NULL
            THEN num_nonnulls(upload_id, device_id, expires_at) = 3 AND position IS NULL
            ELSE num_nonnulls(upload_id, device_id, expires_at) = 0 AND position IS NOT NULL
        END
    )
);

-- .xlsx and PDF are compressed already, and a part of the text of the other
-- types is read without the rest.
ALTER TABLE croffle.chat_files ALTER COLUMN data SET STORAGE EXTERNAL;

CREATE INDEX chat_files_device ON croffle.chat_files (device_id)
    WHERE device_id IS NOT NULL;
CREATE INDEX chat_files_expiry ON croffle.chat_files (expires_at)
    WHERE expires_at IS NOT NULL;
