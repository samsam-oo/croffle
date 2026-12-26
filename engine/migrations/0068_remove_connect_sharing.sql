-- Connected apps no longer get a profile or notes written for them
-- (engine/src/connect/manage.rs): they see the bot's own name and search
-- what the bot knows. Stored profiles go. Every published note becomes an
-- ordinary document of its bot, so nothing the user published is lost.

-- No note can be written between the copy and the drop. Earlier engines are
-- stopped before the upgrade; the lock only makes sure of it.
LOCK TABLE croffle.connect_profiles, croffle.connect_notes IN ACCESS EXCLUSIVE MODE;

-- Title and body stay exactly as they are, repeated ones included. A note
-- titled SOUL or MEMORY gets no role: only croffle.bot_contexts gives one.
--
-- Passages without an embedding are the indexing queue. 300 characters are
-- at most 1200 bytes, the limit in engine/src/documents/embeddings.rs; the
-- next edit of a document splits it as usual.
WITH moved AS (
    INSERT INTO croffle.documents (bot_id, title, content)
    SELECT bot_id, title, body FROM croffle.connect_notes ORDER BY id
    RETURNING id, content
)
INSERT INTO croffle.document_chunks (document_id, position, content)
SELECT moved.id, piece.position, btrim(piece.content, E' \t\r\n')
FROM moved
CROSS JOIN LATERAL (
    SELECT n AS position, substr(moved.content, n * 300 + 1, 300) AS content
    FROM generate_series(0, (char_length(moved.content) - 1) / 300) AS n
) AS piece
WHERE piece.content ~ '\S'
ORDER BY moved.id, piece.position;

-- Last, because dropping their foreign keys locks croffle.bots, reads
-- included, until this migration commits.
DROP TABLE croffle.connect_notes;
DROP TABLE croffle.connect_profiles;
