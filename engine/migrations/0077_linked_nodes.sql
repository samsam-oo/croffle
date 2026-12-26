-- The node of a device's own computer, linked to that device. A device has
-- at most one; every other node has none. The link gives no rights: the
-- node keeps its own key and grant, and starts pending like any other. It
-- goes when its device is revoked, by any writer. engine/src/auth.rs links
-- only a new node, and only to a row of kind 'device'.
ALTER TABLE croffle.devices
    ADD COLUMN linked_device_id bigint UNIQUE
        REFERENCES croffle.devices (id) ON DELETE CASCADE,
    ADD CONSTRAINT devices_linked_node_only
        CHECK (linked_device_id IS NULL OR kind = 'node');

-- The one token with which a device's linked node can still pair, until
-- expires_at. A device has none while it has a linked node, and a new one
-- replaces it, so an old token never pairs a second node. Kept apart from
-- croffle.pairing_tokens so that an engine from before this migration
-- refuses such a token instead of pairing a node without its link.
CREATE TABLE croffle.linked_node_invites (
    device_id bigint PRIMARY KEY REFERENCES croffle.devices (id) ON DELETE CASCADE,
    hash bytea NOT NULL UNIQUE CHECK (octet_length(hash) = 32),
    expires_at timestamptz NOT NULL
);
