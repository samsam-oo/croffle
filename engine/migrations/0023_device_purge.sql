-- Revoking a device or node deletes its row, key digest and identifying
-- details included; revoked rows are no longer listed or kept. History
-- that names a device (events, bots, approvals, settings, grants,
-- document versions, skill activations) keeps its numeric ID, which now
-- points to croffle.actors instead of croffle.devices.
--
-- croffle.actors holds only the IDs of every device or node ever paired,
-- never anything else about them. IDs come from the devices identity, so
-- they are never reused. A device row registers its ID here as it is
-- inserted, by any writer; a revocation leaves the actor behind, which
-- keeps history valid and lets a repeated revocation tell a removed ID
-- from one that never existed.
CREATE TABLE croffle.actors (
    id bigint PRIMARY KEY
);

INSERT INTO croffle.actors (id)
SELECT id FROM croffle.devices;

CREATE FUNCTION croffle.register_actor() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO croffle.actors (id) VALUES (NEW.id);
    RETURN NEW;
END
$$;

CREATE TRIGGER devices_register_actor
    BEFORE INSERT ON croffle.devices
    FOR EACH ROW EXECUTE FUNCTION croffle.register_actor();

-- Every reference to croffle.devices so far is replaced below.
DO $$
DECLARE
    fk record;
BEGIN
    FOR fk IN
        SELECT conrelid::regclass AS tbl, conname
        FROM pg_constraint
        WHERE contype = 'f' AND confrelid = 'croffle.devices'::regclass
    LOOP
        EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', fk.tbl, fk.conname);
    END LOOP;
END
$$;

ALTER TABLE croffle.devices
    ADD CONSTRAINT devices_id_actor FOREIGN KEY (id) REFERENCES croffle.actors (id);
ALTER TABLE croffle.events
    ADD CONSTRAINT events_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES croffle.actors (id);
ALTER TABLE croffle.bots
    ADD CONSTRAINT bots_created_by_fkey FOREIGN KEY (created_by) REFERENCES croffle.actors (id);
ALTER TABLE croffle.approvals
    ADD CONSTRAINT approvals_requested_by_fkey
        FOREIGN KEY (requested_by) REFERENCES croffle.actors (id),
    ADD CONSTRAINT approvals_decided_by_fkey
        FOREIGN KEY (decided_by) REFERENCES croffle.actors (id);
ALTER TABLE croffle.settings
    ADD CONSTRAINT settings_updated_by_fkey
        FOREIGN KEY (updated_by) REFERENCES croffle.actors (id);
ALTER TABLE croffle.document_versions
    ADD CONSTRAINT document_versions_actor_id_fkey
        FOREIGN KEY (actor_id) REFERENCES croffle.actors (id);
ALTER TABLE croffle.skill_activations
    ADD CONSTRAINT skill_activations_approved_by_fkey
        FOREIGN KEY (approved_by) REFERENCES croffle.actors (id);
-- A grant belongs to its node and goes with it; who granted it is history.
ALTER TABLE croffle.node_grants
    ADD CONSTRAINT node_grants_node_id_fkey
        FOREIGN KEY (node_id) REFERENCES croffle.devices (id) ON DELETE CASCADE,
    ADD CONSTRAINT node_grants_granted_by_fkey
        FOREIGN KEY (granted_by) REFERENCES croffle.actors (id);

-- revoked_at stays only for engines from before this migration, which
-- revoke by setting it and authorize with `revoked_at IS NULL`. Setting it
-- deletes the row in the same statement, so no row keeps it.
CREATE FUNCTION croffle.purge_revoked_device() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM croffle.devices WHERE id = NEW.id;
    RETURN NULL;
END
$$;

CREATE TRIGGER devices_purge_revoked
    AFTER INSERT OR UPDATE ON croffle.devices
    FOR EACH ROW WHEN (NEW.revoked_at IS NOT NULL)
    EXECUTE FUNCTION croffle.purge_revoked_device();

DELETE FROM croffle.devices WHERE revoked_at IS NOT NULL;
