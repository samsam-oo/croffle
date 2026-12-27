-- Only the host assigns an audience epoch. Posts for an older audience
-- cannot become newly authorized because the roster later changes again.
ALTER TABLE croffle.local_rooms ADD COLUMN federation_epoch text
    CHECK (federation_epoch ~ '^[0-9a-f]{32}$');

-- One cursor per participating engine, not per person. Every engine checks
-- its own friendships and grants before the host releases any history.
CREATE TABLE croffle.room_peers (
    room text NOT NULL REFERENCES croffle.local_rooms (id),
    domain text NOT NULL,
    ready boolean NOT NULL DEFAULT false,
    history integer NOT NULL,
    queued integer NOT NULL DEFAULT 0,
    PRIMARY KEY (room, domain)
);

-- The recipient stages only public metadata and bounded history pages.
-- No membership, workspace delivery or bot work until final validation.
CREATE TABLE croffle.room_offers (
    room text PRIMARY KEY,
    origin text NOT NULL,
    epoch text NOT NULL,
    proposal jsonb NOT NULL,
    messages jsonb NOT NULL DEFAULT '[]',
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX room_offers_origin ON croffle.room_offers (origin);

-- Exact authorizations from the local workspace or another author's own
-- engine. Neither the ordering host nor a different peer can invent one.
CREATE TABLE croffle.room_approvals (
    room text NOT NULL,
    epoch text NOT NULL,
    author text NOT NULL,
    item text NOT NULL,
    digest text NOT NULL,
    policy bigint,
    owned jsonb,
    PRIMARY KEY (room, epoch, author, item)
);

-- Account suspension, unfriend and grant changes can close a room inside
-- a directory trigger, without going through the chat endpoints.
CREATE TABLE croffle.room_closures (
    room text PRIMARY KEY REFERENCES croffle.local_rooms (id)
);
CREATE FUNCTION croffle.queue_room_close() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO croffle.room_closures (room) VALUES (NEW.id);
    RETURN NULL;
END
$$;
CREATE TRIGGER queue_room_close AFTER UPDATE OF timeline ON croffle.local_rooms
FOR EACH ROW WHEN (NEW.federation_epoch IS NOT NULL AND OLD.status = 'active'
                   AND NEW.status = 'closed')
EXECUTE FUNCTION croffle.queue_room_close();
