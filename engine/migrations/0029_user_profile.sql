-- The USER profile (engine/src/documents/store.rs): one document shared by
-- every bot in direct chats, holding durable facts the user stated about
-- themselves. It is the only row of croffle.documents without a bot; every
-- other document stays keyed by its bot. Its role comes from that, never
-- from its title. It starts empty: nothing is copied from any bot's MEMORY.
--
-- The row is content-only: the check below keeps its title, summary, tags,
-- aliases, status, and metadata fixed and its content within the context
-- bound. Links and their foreign keys carry a non-null bot, so no link can
-- start or end at it; skill activations likewise. The engine adds no
-- sources and no search passages to it.
--
-- ai_sessions.context (0017) now stamps
-- `[soul_id, soul_version, memory_id, memory_version, user_id, user_version]`
-- (engine/src/ai/context.rs); older four-element stamps differ from every
-- current revision, so those sessions receive the documents again.
ALTER TABLE croffle.documents
    ALTER COLUMN bot_id DROP NOT NULL,
    ADD CONSTRAINT documents_user CHECK (
        bot_id IS NOT NULL
        OR (
            title = 'USER'
            AND summary = ''
            AND tags = '{}'
            AND aliases = '{}'
            AND status = 'active'
            AND metadata = '{}'
            AND octet_length(content) <= 8192
        )
    );

-- At most one USER row.
CREATE UNIQUE INDEX documents_user_row ON croffle.documents ((true)) WHERE bot_id IS NULL;

INSERT INTO croffle.documents (bot_id, title) VALUES (NULL, 'USER');
