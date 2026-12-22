-- What agents connected over MCP exchange with a bot
-- (engine/src/connect/manage.rs, engine/src/connect/tools.rs). It stays
-- apart from chats and documents, which these agents never reach.

-- How a bot introduces itself to connected agents. Without a row it is its
-- name alone.
CREATE TABLE croffle.connect_profiles (
    bot_id bigint PRIMARY KEY REFERENCES croffle.bots (id),
    name text NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 64),
    description text NOT NULL CHECK (octet_length(description) <= 1024),
    capabilities text[] NOT NULL
        CHECK (cardinality(capabilities) <= 16 AND array_position(capabilities, NULL) IS NULL)
);

-- Notes the user shared with every connection of the bot that may read
-- shared knowledge.
CREATE TABLE croffle.connect_notes (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    bot_id bigint NOT NULL REFERENCES croffle.bots (id),
    title text NOT NULL CHECK (octet_length(title) BETWEEN 1 AND 128),
    body text NOT NULL CHECK (octet_length(body) BETWEEN 1 AND 8192)
);

CREATE INDEX connect_notes_bot ON croffle.connect_notes (bot_id, id);

-- Everything sent over one connection, in both directions; it goes with
-- the connection. The user writes 'outgoing' and the bot 'answer', both
-- 'sent'; an 'outgoing' item is 'done' once the agent replied to it. Every
-- other kind comes from the connected agent, so its text is untrusted. Of
-- those, only 'question' starts out 'done', stored with its answer; the
-- rest wait as 'pending' until the user handles them.
CREATE TABLE croffle.connect_items (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    grant_id bigint NOT NULL REFERENCES croffle.connect_grants (id) ON DELETE CASCADE,
    kind text NOT NULL CHECK (
        kind IN ('message', 'question', 'answer', 'reply', 'information', 'task', 'outgoing')
    ),
    text text NOT NULL CHECK (octet_length(text) BETWEEN 1 AND 8192),
    reply_to bigint,
    status text NOT NULL CHECK (status IN ('pending', 'sent', 'done', 'declined')),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (grant_id, id),
    -- A reply never crosses connections.
    FOREIGN KEY (grant_id, reply_to)
        REFERENCES croffle.connect_items (grant_id, id) ON DELETE CASCADE,
    CHECK (
        CASE WHEN kind IN ('answer', 'outgoing') THEN status IN ('sent', 'done')
        ELSE status <> 'sent' END
    )
);

CREATE INDEX connect_items_reply ON croffle.connect_items (grant_id, reply_to)
    WHERE reply_to IS NOT NULL;
