-- An imported picture belongs to the final event of its message, never a
-- text fragment. Keep the existing image count bound and all live rules.
ALTER TABLE croffle.events
    DROP CONSTRAINT events_image_kind,
    ADD CONSTRAINT events_image_kind CHECK (
        CASE kind
            WHEN 'user' THEN true
            WHEN 'import_user' THEN true
            WHEN 'import_assistant' THEN true
            WHEN 'assistant_images' THEN image_count > 0
            ELSE image_count = 0
        END
    );
