-- Photo answers belong to their ask_resolved event, not another chat message.
-- Preserve every image kind allowed by 0200.
ALTER TABLE croffle.event_records
    DROP CONSTRAINT events_image_kind,
    ADD CONSTRAINT events_image_kind CHECK (
        CASE kind
            WHEN 'user' THEN true
            WHEN 'post' THEN true
            WHEN 'import_user' THEN true
            WHEN 'import_assistant' THEN true
            WHEN 'assistant_images' THEN image_count > 0
            WHEN 'ask_resolved' THEN true
            ELSE image_count = 0
        END
    );

-- Bound to the answering device, card and full original submission by SHA-256.
-- This survives answer cleanup without retaining consumed upload IDs.
ALTER TABLE croffle.asking
    ADD COLUMN photo_replay_digest bytea CHECK (
        photo_replay_digest IS NULL OR (
            octet_length(photo_replay_digest) = 32
            AND status = 'answered' AND turn IS NOT NULL AND answer_cursor IS NOT NULL
        )
    );
