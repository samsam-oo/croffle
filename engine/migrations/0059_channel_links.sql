-- Which platform account is the user's own on a managed channel connection
-- (engine/src/channels/link.rs), proven by a direct message from that
-- account to the connection's bot. A link admits nobody; it only tells the
-- user apart from everyone else who writes there.
CREATE TABLE croffle.channel_links (
    connection_id text PRIMARY KEY
        REFERENCES croffle.channel_connections (id) ON DELETE CASCADE,
    -- Platform user ID.
    user_id text NOT NULL CHECK (octet_length(user_id) BETWEEN 1 AND 64)
);

-- The one proof a connection waits for, if any. It counts only while the
-- connection is unchanged and the device that asked for it is still paired.
CREATE TABLE croffle.channel_link_challenges (
    connection_id text PRIMARY KEY
        REFERENCES croffle.channel_connections (id) ON DELETE CASCADE,
    revision bigint NOT NULL CHECK (revision > 0),
    device_id bigint NOT NULL REFERENCES croffle.devices (id) ON DELETE CASCADE,
    -- The only account that may send the code.
    user_id text NOT NULL CHECK (octet_length(user_id) BETWEEN 1 AND 64),
    -- SHA-256 of the code, which itself is never stored.
    digest bytea NOT NULL CHECK (octet_length(digest) = 32),
    expires_at timestamptz NOT NULL
);
