-- The last Organize of the chats (engine/src/chat/tree/organize.rs), kept
-- so it can be undone. At most one row: each Organize replaces it and an
-- undo deletes it. IDs are never reused, so the undo of a replaced one
-- finds nothing. Whether an undo is still allowed (its age, and nothing
-- it filed or made having been changed by hand) is the engine's check.
CREATE TABLE croffle.chat_organized (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    -- The chats it filed, and at the same position the folder of each.
    chats bigint[] NOT NULL,
    folders bigint[] NOT NULL,
    -- The folders it made for them, and at the same position their titles.
    made bigint[] NOT NULL,
    titles text[] NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK (cardinality(chats) >= 2 AND cardinality(chats) = cardinality(folders)),
    CHECK (cardinality(made) = cardinality(titles))
);
