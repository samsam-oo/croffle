-- A node reports its full host name, domain included (`MAX_HOSTNAME` in
-- node_wire.rs), which can be longer than the 64 bytes migration 34 allowed.
ALTER TABLE croffle.devices
    DROP CONSTRAINT devices_hostname_node_only,
    ADD CONSTRAINT devices_hostname_node_only
        CHECK (hostname IS NULL OR (kind = 'node' AND octet_length(hostname) BETWEEN 1 AND 255));
