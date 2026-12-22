-- Messages and webhook deliveries accepted by the managed connections
-- (engine/src/channels/runtime.rs). A row is written before the provider is
-- told that its message arrived, and holds the message only until a worker
-- claims it: the claim clears `message` before anything is answered, so an
-- interrupted message is lost rather than answered twice. What stays is what
-- recognizes the same message again.
--
-- Writers of one connection serialize on an advisory lock.
CREATE TABLE croffle.channel_inbox (
    -- Processing order.
    position bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    connection_id text NOT NULL
        REFERENCES croffle.channel_connections (id) ON DELETE CASCADE,
    -- The provider's room, or 'hook' for a webhook delivery.
    room text NOT NULL CHECK (octet_length(room) BETWEEN 1 AND 128),
    message_id text NOT NULL CHECK (message_id ~ '^[A-Za-z0-9._:-]{1,128}$'),
    -- SHA-256 of a webhook payload, NULL for chat messages. The signature of
    -- a delivery does not cover its ID, so a replay may carry another one.
    digest bytea CHECK (octet_length(digest) = 32),
    -- The waiting message; NULL once claimed or dropped.
    message jsonb,
    accepted_at timestamptz NOT NULL DEFAULT now(),
    -- When it counted against the connection's rate; NULL if it did not.
    counted_at timestamptz,
    UNIQUE (connection_id, room, message_id),
    UNIQUE (connection_id, digest)
);

CREATE INDEX channel_inbox_waiting
    ON croffle.channel_inbox (connection_id, position) WHERE message IS NOT NULL;
CREATE INDEX channel_inbox_counted
    ON croffle.channel_inbox (connection_id, counted_at) WHERE counted_at IS NOT NULL;
-- Finds the chat messages too old to be delivered again.
CREATE INDEX channel_inbox_accepted
    ON croffle.channel_inbox (accepted_at) WHERE digest IS NULL;
