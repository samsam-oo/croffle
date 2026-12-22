-- Names of nodes. The app shows `name`, else `hostname`, else the node's ID;
-- neither is unique, and neither identifies or authorizes anything.
--
-- name: chosen by the user in the app; only that changes or clears it.
-- hostname: the host name the node reported on its last authenticated /node
--   connection, without a domain; NULL until then or when it sent none.
--   Never touches `name`.
ALTER TABLE croffle.devices
    ADD COLUMN name text,
    ADD COLUMN hostname text,
    ADD CONSTRAINT devices_name_node_only
        CHECK (name IS NULL OR (kind = 'node' AND char_length(name) BETWEEN 1 AND 64)),
    ADD CONSTRAINT devices_hostname_node_only
        CHECK (hostname IS NULL OR (kind = 'node' AND octet_length(hostname) BETWEEN 1 AND 64));
