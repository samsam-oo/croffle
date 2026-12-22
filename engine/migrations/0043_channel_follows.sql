-- Which managed channel connection holds the conversation of a thread, or
-- of a room itself, so that it may go on answering there without being
-- mentioned again (engine/src/channels/policy.rs). One holder per place: a
-- mention of another connected bot replaces it. A row never allows anything;
-- the connection's rooms, users, and rules are checked before it.
CREATE TABLE croffle.channel_follows (
    provider text NOT NULL,
    room text NOT NULL,
    -- Empty for the room itself.
    thread text NOT NULL,
    connection_id text NOT NULL
        REFERENCES croffle.channel_connections (id) ON DELETE CASCADE,
    -- Platform user ID of who started it.
    initiator text NOT NULL,
    -- Whether the connection's bot was mentioned here, and the platform's
    -- ID of the message that counts, which orders messages: a Discord
    -- snowflake or a Slack timestamp.
    mentioned boolean NOT NULL,
    message numeric NOT NULL,
    -- The last automatic answer; NULL while a mention is still unanswered.
    answered_at timestamptz,
    -- NULL never expires. An expired row still tells late answers to older
    -- messages apart, and is deleted a day later.
    expires_at timestamptz,
    PRIMARY KEY (provider, room, thread)
);

CREATE INDEX channel_follows_expiry ON croffle.channel_follows (expires_at);

-- A connection that is turned off, or whose sponsor is no longer paired,
-- answers nobody, so it must not keep other bots from a conversation. It
-- does not get its conversations back later either.
CREATE FUNCTION croffle.release_disabled_channel_follows() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM croffle.channel_follows WHERE connection_id = NEW.id;
    RETURN NULL;
END
$$;

CREATE TRIGGER channel_connections_release_follows
    AFTER UPDATE ON croffle.channel_connections
    FOR EACH ROW WHEN ((NEW.config -> 'enabled') IS DISTINCT FROM 'true'::jsonb)
    EXECUTE FUNCTION croffle.release_disabled_channel_follows();

CREATE FUNCTION croffle.release_sponsored_channel_follows() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM croffle.channel_follows f
    USING croffle.channel_connections c
    WHERE c.id = f.connection_id AND c.sponsor = OLD.id;
    RETURN NULL;
END
$$;

CREATE TRIGGER devices_release_channel_follows
    AFTER DELETE ON croffle.devices
    FOR EACH ROW EXECUTE FUNCTION croffle.release_sponsored_channel_follows();
