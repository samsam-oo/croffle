-- Per-bot documents (engine/src/documents.rs): knowledge, journal entries,
-- and each bot's SOUL and MEMORY are all rows of croffle.documents. Content
-- is Markdown; title, summary, tags, aliases, status, and metadata are
-- separate fields, never parsed out of the content. The engine checks every
-- field (sizes, secrets, roles, versions) before writing; the checks here
-- only keep rows well-formed and every reference within one bot.

-- Trigram matching for keyword search with typos and Korean substrings.
-- A trusted extension, so the database owner may create it.
CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA public;

-- Bots inserted while this migration runs (an older engine during a rolling
-- update) wait for it, then get their context from the trigger below. The
-- mode is the one engine/src/chat.rs takes to create bots.
LOCK TABLE croffle.bots IN SHARE ROW EXCLUSIVE MODE;

CREATE TABLE croffle.documents (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    bot_id bigint NOT NULL REFERENCES croffle.bots (id),
    title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 180),
    summary text NOT NULL DEFAULT '',
    tags text[] NOT NULL DEFAULT '{}',
    aliases text[] NOT NULL DEFAULT '{}',
    status text NOT NULL DEFAULT 'active'
        CHECK (status IN ('active', 'proposed', 'accepted', 'superseded', 'archived')),
    -- Custom fields, such as {"kind": "journal"}.
    metadata jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(metadata) = 'object'),
    content text NOT NULL DEFAULT '' CHECK (octet_length(content) <= 65536),
    -- Expected by every write (compare-and-set), raised by one per write.
    version bigint NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    -- Target of the (bot_id, document) foreign keys below, which keep every
    -- reference between documents within one bot.
    UNIQUE (bot_id, id)
);

-- The two documents that give each bot its identity and memory, fixed when
-- the bot is created. Their role comes from these IDs, never from titles.
CREATE TABLE croffle.bot_contexts (
    bot_id bigint PRIMARY KEY,
    soul_document_id bigint NOT NULL,
    memory_document_id bigint NOT NULL,
    CHECK (soul_document_id <> memory_document_id),
    FOREIGN KEY (bot_id, soul_document_id) REFERENCES croffle.documents (bot_id, id),
    FOREIGN KEY (bot_id, memory_document_id) REFERENCES croffle.documents (bot_id, id)
);

-- Outbound links of a document, by ID; backlinks are the reverse lookup.
CREATE TABLE croffle.document_links (
    bot_id bigint NOT NULL,
    source_id bigint NOT NULL,
    target_id bigint NOT NULL,
    PRIMARY KEY (source_id, target_id),
    CHECK (source_id <> target_id),
    FOREIGN KEY (bot_id, source_id) REFERENCES croffle.documents (bot_id, id) ON DELETE CASCADE,
    FOREIGN KEY (bot_id, target_id) REFERENCES croffle.documents (bot_id, id) ON DELETE CASCADE
);

CREATE INDEX document_links_target ON croffle.document_links (target_id);

-- Earlier versions: the snapshot of a document's fields and links at
-- `version`, stored by the write that replaced it, with the device (and AI
-- turn, if any) of that write.
CREATE TABLE croffle.document_versions (
    document_id bigint NOT NULL REFERENCES croffle.documents (id) ON DELETE CASCADE,
    version bigint NOT NULL CHECK (version >= 1),
    snapshot jsonb NOT NULL CHECK (jsonb_typeof(snapshot) = 'object'),
    actor_id bigint NOT NULL REFERENCES croffle.devices (id),
    ai_turn bigint REFERENCES croffle.events (cursor),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (document_id, version)
);

-- Events a document was derived from. The engine keeps each event within
-- the document's bot.
CREATE TABLE croffle.document_sources (
    document_id bigint NOT NULL REFERENCES croffle.documents (id) ON DELETE CASCADE,
    event_cursor bigint NOT NULL REFERENCES croffle.events (cursor),
    PRIMARY KEY (document_id, event_cursor)
);

-- Content split into passages for semantic search; replaced whenever the
-- content changes. Embeddings are added by the next migration.
CREATE TABLE croffle.document_chunks (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    document_id bigint NOT NULL REFERENCES croffle.documents (id) ON DELETE CASCADE,
    position integer NOT NULL CHECK (position >= 0),
    content text NOT NULL,
    UNIQUE (document_id, position)
);

-- Typo-tolerant matching within passages.
CREATE INDEX document_chunks_trgm ON croffle.document_chunks USING gin (content gin_trgm_ops);

-- Every searchable field of a document as one text. Keyword search must
-- call it with exactly these columns for the indexes below to apply.
-- array_to_string is only stable in general, but immutable for text[].
CREATE FUNCTION croffle.document_text(
    title text, summary text, aliases text[], tags text[], content text
) RETURNS text
LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN title || E'\n' || summary || E'\n' || array_to_string(aliases, E'\n')
    || E'\n' || array_to_string(tags, E'\n') || E'\n' || content;

-- Substring, phrase (LIKE/ILIKE), and typo-tolerant (%, <%) matching.
CREATE INDEX documents_text_trgm ON croffle.documents
    USING gin (croffle.document_text(title, summary, aliases, tags, content) gin_trgm_ops);

-- Whole-token matching, language-neutral.
CREATE INDEX documents_text_tokens ON croffle.documents
    USING gin (to_tsvector('simple', croffle.document_text(title, summary, aliases, tags, content)));

-- Recent documents of a bot and date ranges.
CREATE INDEX documents_recent ON croffle.documents (bot_id, updated_at DESC, id DESC);

-- Containment filters: tags @> ..., metadata @> ...
CREATE INDEX documents_tags ON croffle.documents USING gin (tags);
CREATE INDEX documents_metadata ON croffle.documents USING gin (metadata jsonb_path_ops);

-- Every new bot gets its SOUL and MEMORY in the transaction that creates
-- it, empty so that chat is unchanged until they are written.
CREATE FUNCTION croffle.bots_create_context() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    soul bigint;
    memory bigint;
BEGIN
    INSERT INTO croffle.documents (bot_id, title) VALUES (NEW.id, 'SOUL')
    RETURNING id INTO soul;
    INSERT INTO croffle.documents (bot_id, title) VALUES (NEW.id, 'MEMORY')
    RETURNING id INTO memory;
    INSERT INTO croffle.bot_contexts (bot_id, soul_document_id, memory_document_id)
    VALUES (NEW.id, soul, memory);
    RETURN NULL;
END;
$$;

CREATE TRIGGER bots_create_context
AFTER INSERT ON croffle.bots
FOR EACH ROW EXECUTE FUNCTION croffle.bots_create_context();

-- The same for every existing bot.
WITH soul AS (
    INSERT INTO croffle.documents (bot_id, title)
    SELECT id, 'SOUL' FROM croffle.bots ORDER BY id
    RETURNING bot_id, id
), memory AS (
    INSERT INTO croffle.documents (bot_id, title)
    SELECT id, 'MEMORY' FROM croffle.bots ORDER BY id
    RETURNING bot_id, id
)
INSERT INTO croffle.bot_contexts (bot_id, soul_document_id, memory_document_id)
SELECT soul.bot_id, soul.id, memory.id
FROM soul JOIN memory USING (bot_id);
