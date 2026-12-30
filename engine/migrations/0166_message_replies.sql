-- The message a user's message answers (docs/adr/0362): the cursor that names
-- it in the app, which is also its link, or zero. It is a `user`, import or
-- gallery event itself, or for a reply of a bot the event its part starts
-- at. Nothing of its text is stored here: the quote is read from the log each
-- time, so it goes with its message.
--
-- The constant default fills existing events without rewriting the table or
-- touching the append-only trigger.
ALTER TABLE croffle.events
    ADD COLUMN reply_to bigint NOT NULL DEFAULT 0,
    ADD CONSTRAINT events_reply_to CHECK (
        reply_to = 0 OR (kind = 'user' AND reply_to > 0 AND reply_to < cursor)
    );

-- When each post of a friends' room arrived on this engine (docs/adr/0363),
-- in Unix milliseconds, one per entry of timeline->'messages' and in its
-- order. Zero is unknown. The timeline is what engines exchange and has no
-- clock, so this stays beside it, like inbox_posts in 0093.
--
-- The post a post answers (docs/adr/0362), by their IDs. Only a room wholly
-- on this engine gets any, because the exchange has no place for them.
ALTER TABLE croffle.local_rooms
    ADD COLUMN sent_at bigint[] NOT NULL DEFAULT '{}',
    ADD COLUMN quotes jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(quotes) = 'object');
ALTER TABLE croffle.people_rooms
    ADD COLUMN sent_at bigint[] NOT NULL DEFAULT '{}',
    ADD COLUMN quotes jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(quotes) = 'object'),
    -- Whether a post may name another now, as of the last delivery.
    ADD COLUMN replies boolean NOT NULL DEFAULT false;

UPDATE croffle.local_rooms
SET sent_at = array_fill(0::bigint, ARRAY[jsonb_array_length(timeline->'messages')]);
UPDATE croffle.people_rooms
SET sent_at = array_fill(0::bigint, ARRAY[jsonb_array_length(timeline->'messages')]);

ALTER TABLE croffle.local_rooms
    ADD CHECK (cardinality(sent_at) = jsonb_array_length(timeline->'messages'));
ALTER TABLE croffle.people_rooms
    ADD CHECK (cardinality(sent_at) = jsonb_array_length(timeline->'messages'));

-- A new row with posts is history from another engine. Anything after that
-- is appended live. No writer of a timeline supplies or repeats the times.
CREATE FUNCTION croffle.room_times() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    prior bigint[] := '{}';
    arrived bigint := 0;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        prior := OLD.sent_at;
        arrived := floor(extract(epoch FROM clock_timestamp()) * 1000);
    END IF;
    NEW.sent_at := prior || array_fill(arrived, ARRAY[
        jsonb_array_length(NEW.timeline->'messages') - cardinality(prior)]);
    RETURN NEW;
END
$$;
CREATE TRIGGER room_times BEFORE INSERT OR UPDATE OF timeline ON croffle.local_rooms
    FOR EACH ROW EXECUTE FUNCTION croffle.room_times();
-- A workspace's copy of a local room takes the times of its original.
CREATE TRIGGER room_times BEFORE INSERT OR UPDATE OF timeline ON croffle.people_rooms
    FOR EACH ROW WHEN (NEW.local_version IS NULL) EXECUTE FUNCTION croffle.room_times();

-- Every active member must be able to receive the quote. Posting asks this
-- under the room lock, which any change of the audience takes too.
CREATE FUNCTION croffle.room_quotable(room_id text) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT EXISTS (
        SELECT FROM croffle.local_rooms r
        WHERE r.id = room_id AND r.status = 'active' AND r.origin IS NULL AND NOT EXISTS (
            SELECT FROM croffle.local_members m JOIN croffle.remote_people p ON p.id = m.user_id
            WHERE m.room = r.id AND NOT m.departed));
$$;

-- Copies made before this cannot say so yet. Deliver those rooms once more.
UPDATE croffle.local_members SET version = version + 1
WHERE NOT departed AND croffle.room_quotable(room);
