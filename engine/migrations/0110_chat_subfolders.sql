-- Existing folders stay at the root. The engine checks cycles and subtree
-- depth under the same tree lock as moves, reordering and Organize.
ALTER TABLE croffle.chat_folders
    ADD COLUMN parent_id bigint REFERENCES croffle.chat_folders (id),
    ADD CONSTRAINT chat_folders_not_self CHECK (parent_id <> id);

CREATE INDEX chat_folders_parent ON croffle.chat_folders (parent_id);

-- Archiving hides descendants without changing their own archive flags.
CREATE VIEW croffle.archived_chat_folders AS
WITH RECURSIVE hidden(id) AS (
    SELECT id FROM croffle.chat_folders WHERE archived
    UNION
    SELECT f.id FROM croffle.chat_folders f JOIN hidden h ON f.parent_id = h.id
)
SELECT id FROM hidden;
