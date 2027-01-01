-- Preserve exact source parents when Organize re-files already-filed chats.
-- Empty previous arrays belong to legacy records, whose chats came from root.
-- Automatic changes retain separate undo records instead of replacing manual undo.
ALTER TABLE croffle.chat_organized
    ADD COLUMN previous bigint[] NOT NULL DEFAULT '{}',
    ADD COLUMN automatic boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT chat_organized_previous_check CHECK (
        cardinality(previous) = 0 OR cardinality(previous) = cardinality(chats)
    );
