-- Conversations of managed channel connections
-- (engine/src/channels/conversation.rs).
--
-- Each thread, each sender in a channel or direct message, and each webhook
-- event is one conversation, shown to the owner in a chat of its own as
-- `channel` events. `key` names its place within the connection. Beyond a
-- bound, a new conversation takes over the chat of the longest unused one.
CREATE TABLE croffle.channel_conversations (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    connection_id text NOT NULL
        REFERENCES croffle.channel_connections (id) ON DELETE CASCADE,
    -- The connection's owner, which never changes.
    bot_id bigint NOT NULL REFERENCES croffle.bots (id),
    key text NOT NULL CHECK (octet_length(key) BETWEEN 1 AND 512),
    session_id bigint NOT NULL UNIQUE REFERENCES croffle.sessions (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    used_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (connection_id, bot_id, key)
);

CREATE INDEX channel_conversations_unused ON croffle.channel_conversations (bot_id, used_at);

-- The recent messages an isolated turn may quote, apart from the event log
-- because they expire: a conversation's own, the connection's posts outside
-- any conversation, and, only while the connection's rules retain them,
-- messages nobody answered. Credential-shaped text is withheld before it
-- gets here.
CREATE TABLE croffle.channel_history (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    connection_id text NOT NULL
        REFERENCES croffle.channel_connections (id) ON DELETE CASCADE,
    conversation_id bigint
        REFERENCES croffle.channel_conversations (id) ON DELETE CASCADE,
    room text NOT NULL CHECK (octet_length(room) BETWEEN 1 AND 128),
    thread text CHECK (octet_length(thread) BETWEEN 1 AND 128),
    message_id text NOT NULL CHECK (octet_length(message_id) BETWEEN 1 AND 128),
    -- The platform user, or the name of the croffle bot `bot_id` that posted.
    author text NOT NULL CHECK (octet_length(author) BETWEEN 1 AND 256),
    bot_id bigint REFERENCES croffle.bots (id),
    text text NOT NULL CHECK (octet_length(text) <= 2000),
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    UNIQUE (connection_id, room, message_id)
);

CREATE INDEX channel_history_room ON croffle.channel_history (connection_id, room, id);
CREATE INDEX channel_history_conversation ON croffle.channel_history (conversation_id)
    WHERE conversation_id IS NOT NULL;
CREATE INDEX channel_history_expiry ON croffle.channel_history (expires_at);
