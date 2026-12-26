-- Pictures people attach to a chat message and pictures an AI shows in its
-- reply (engine/src/images.rs). An event holds only how many it has; the
-- file bytes stay here and are read one at a time by paired devices.
--
-- The constant default fills existing events without rewriting the table or
-- touching the append-only trigger.
ALTER TABLE croffle.events
    ADD COLUMN image_count integer NOT NULL DEFAULT 0
        CHECK (image_count BETWEEN 0 AND 6),
    ADD CONSTRAINT events_image_kind CHECK (
        CASE kind
            WHEN 'user' THEN true
            WHEN 'assistant_images' THEN image_count > 0
            ELSE image_count = 0
        END
    );

-- One row per picture. An upload waits under its random `upload_id` for the
-- device that sent it, until `expires_at`. Sending the message moves the
-- same row to its event, without copying the bytes, and forgets the upload
-- and the device: an ID works once, and revoking a device deletes only what
-- it never sent. Expired uploads are deleted with the next upload.
CREATE TABLE croffle.chat_images (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    upload_id text UNIQUE CHECK (upload_id ~ '^[0-9a-f]{32}$'),
    device_id bigint REFERENCES croffle.devices (id) ON DELETE CASCADE,
    expires_at timestamptz,
    event_cursor bigint REFERENCES croffle.events (cursor),
    -- 0-based place among the pictures of the event.
    position smallint CHECK (position BETWEEN 0 AND 5),
    mime text NOT NULL CHECK (mime IN ('image/jpeg', 'image/png')),
    data bytea NOT NULL CHECK (octet_length(data) BETWEEN 1 AND 4194304),
    UNIQUE (event_cursor, position),
    CONSTRAINT chat_images_state CHECK (
        CASE WHEN event_cursor IS NULL
            THEN num_nonnulls(upload_id, device_id, expires_at) = 3 AND position IS NULL
            ELSE num_nonnulls(upload_id, device_id, expires_at) = 0 AND position IS NOT NULL
        END
    )
);

-- Both formats are compressed already.
ALTER TABLE croffle.chat_images ALTER COLUMN data SET STORAGE EXTERNAL;

CREATE INDEX chat_images_device ON croffle.chat_images (device_id)
    WHERE device_id IS NOT NULL;
CREATE INDEX chat_images_expiry ON croffle.chat_images (expires_at)
    WHERE expires_at IS NOT NULL;
