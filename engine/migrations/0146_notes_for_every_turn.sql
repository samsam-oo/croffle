-- Any turn of a chat reads and writes the notes kept for it
-- (engine/src/ai/tools/thread.rs), whatever started it. So a command need not
-- say any more whether the turn that started it could see them.
ALTER TABLE croffle.background_commands DROP COLUMN sees_notes;

-- A channel conversation is a chat of one bot like any other and may have
-- notes too; only a group has none.
ALTER TABLE croffle.session_records
    DROP CONSTRAINT sessions_notes,
    ADD CONSTRAINT sessions_notes CHECK (
        octet_length(notes) <= 4096
        AND notes_version >= 0
        AND (notes_version > 0 OR notes = '')
        AND (notes_version = 0 OR cardinality(members) = 0)
    );
