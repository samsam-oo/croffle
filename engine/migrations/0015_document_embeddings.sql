-- Semantic search (engine/src/documents/embeddings.rs): each passage of
-- croffle.document_chunks gets the embedding of the local model that the
-- engine names in embedding_model. Rows without one form the indexing queue.
--
-- Vectors are stored as real[] so that this migration, the queue, and
-- keyword search work on any PostgreSQL. Similarity is computed by pgvector
-- (a cast to vector and its cosine distance), which a superuser enables in
-- the database: deploy/compose.semantic.yaml does so on every start
-- (deploy/postgres/entrypoint.sh); elsewhere run
-- `CREATE EXTENSION vector` in this database once. Until then, semantic
-- search reports itself unavailable.

-- A superuser running the migrations (a disposable test cluster, for
-- example) enables pgvector here when it is installed. The engine's own role
-- is no superuser, and pgvector is not a trusted extension, so in a
-- deployment this does nothing.
DO $$
BEGIN
    IF EXISTS (SELECT FROM pg_available_extensions WHERE name = 'vector')
        AND (SELECT rolsuper FROM pg_roles WHERE rolname = current_user)
    THEN
        CREATE EXTENSION IF NOT EXISTS vector WITH SCHEMA public;
    END IF;
END;
$$;

ALTER TABLE croffle.document_chunks
    ADD COLUMN embedding real[],
    ADD COLUMN embedding_model text,
    ADD CONSTRAINT document_chunks_embedding CHECK (
        (embedding IS NULL AND embedding_model IS NULL)
        OR (
            embedding IS NOT NULL
            AND embedding_model IS NOT NULL
            AND array_ndims(embedding) = 1
            AND array_position(embedding, NULL) IS NULL
            AND cardinality(embedding) BETWEEN 1 AND 4096
            AND char_length(embedding_model) BETWEEN 1 AND 200
        )
    );

-- The indexing queue, oldest passage first.
CREATE INDEX document_chunks_unembedded ON croffle.document_chunks (id)
    WHERE embedding IS NULL;
