-- An installation can change its public domain. A peer numbers deliveries per
-- destination name, so its first ones to a new name would look like replays of
-- those to the old. Keep each name's cursor for when it comes back.
ALTER TABLE croffle.federation_received ADD COLUMN own text;
UPDATE croffle.federation_received SET own = (SELECT domain FROM croffle.federation_settings);
ALTER TABLE croffle.federation_received
    ALTER COLUMN own SET NOT NULL,
    DROP CONSTRAINT federation_received_pkey,
    ADD PRIMARY KEY (own, domain);

-- An ID belongs to one domain for as long as anyone here has a request, a
-- friendship or an open chat with it. After that a peer that moved can be
-- added again. No access is left to pass on, and blocks name the ID.
CREATE FUNCTION croffle.remote_bound(person text) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT FROM croffle.friends WHERE person IN (left_id, right_id))
        OR EXISTS (SELECT FROM croffle.local_members m JOIN croffle.local_rooms r ON r.id = m.room
                   WHERE m.user_id = person AND NOT m.departed AND r.status = 'active');
$$;

CREATE OR REPLACE FUNCTION croffle.revise_remote() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.id <> OLD.id OR (NEW.domain <> OLD.domain AND croffle.remote_bound(OLD.id)) THEN
        RAISE EXCEPTION 'remote identity is in use';
    END IF;
    NEW.revision := OLD.revision + 1;
    RETURN NEW;
END
$$;
