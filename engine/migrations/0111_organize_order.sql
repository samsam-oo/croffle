-- The last Organize may have changed only the order. Its undo keeps the
-- affected items' parents and old and new slots alongside any filing.
-- Existing records changed no order and can still undo their filing.
ALTER TABLE croffle.chat_organized
    ADD COLUMN placements jsonb NOT NULL DEFAULT '[]',
    DROP CONSTRAINT chat_organized_check,
    ADD CONSTRAINT chat_organized_check CHECK (
        cardinality(chats) = cardinality(folders)
        AND (cardinality(chats) > 0 OR jsonb_array_length(placements) > 0)
    );
