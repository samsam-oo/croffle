-- Channel conversations are never reused, so nothing tracks when one was
-- last used.
DROP INDEX croffle.channel_conversations_unused;
ALTER TABLE croffle.channel_conversations DROP COLUMN used_at;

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
