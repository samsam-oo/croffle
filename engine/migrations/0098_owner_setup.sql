-- Only this migration can open owner setup. An empty table is permanent:
-- revocation and a transfer of ownership must never make setup possible again.
CREATE TABLE croffle.owner_setup (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    owner_id text NOT NULL REFERENCES croffle.users (id),
    hash bytea CHECK (octet_length(hash) = 32),
    expires_at timestamptz,
    CHECK ((hash IS NULL) = (expires_at IS NULL))
);

-- Cover every writer, including older engines redeeming outstanding links.
-- A first device or a change to the original account spends any setup link
-- in the same transaction. Nodes, including revoked nodes, do neither.
CREATE FUNCTION croffle.close_owner_setup() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM croffle.owner_setup;
    RETURN NULL;
END
$$;
CREATE TRIGGER device_closes_owner_setup
    AFTER INSERT ON croffle.devices
    FOR EACH ROW WHEN (NEW.kind = 'device') EXECUTE FUNCTION croffle.close_owner_setup();
CREATE TRIGGER primary_closes_owner_setup
    AFTER UPDATE ON croffle.users
    FOR EACH ROW WHEN (OLD.is_primary) EXECUTE FUNCTION croffle.close_owner_setup();

-- Additional workspaces have an unused copy of the directory. In the
-- original, require the untouched seed account and no device history.
-- Migration 0023 kept no kind for removed actors: unless every actor is
-- still identifiable as a node, preserve ordinary operator pairing.
INSERT INTO croffle.owner_setup (owner_id)
SELECT id FROM croffle.users
WHERE current_database() !~ '^croffle_user_[0-9a-f]{32}$'
  AND is_primary AND role = 'owner' AND revision = 0 AND invited_by IS NULL
  AND username = 'owner' AND name = 'Owner' AND avatar = '' AND status = ''
  AND NOT EXISTS (SELECT 1 FROM croffle.users WHERE NOT is_primary)
  AND NOT EXISTS (
      SELECT 1 FROM croffle.actors a
      LEFT JOIN croffle.devices d ON d.id = a.id
      WHERE d.kind IS DISTINCT FROM 'node'
  );
