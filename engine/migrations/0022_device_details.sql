-- Identifying details for the device list. Pairing sets the address and
-- client; every authenticated device or node connection replaces them and
-- the connection time. Rows paired before this migration keep NULLs until
-- they connect. Only the latest values are kept, never a history.
--
-- last_ip: the full client address the network policy admitted (one host,
--   not the limiter's IPv6 /64).
-- client: a coarse fixed description such as 'Chrome on macOS', for
--   devices only; never the raw User-Agent.
-- last_connected_at: the last authenticated /ws (device) or /node (node)
--   connection; pairing alone does not set it.
ALTER TABLE croffle.devices
    ADD COLUMN last_ip inet,
    ADD COLUMN client text,
    ADD COLUMN last_connected_at timestamptz,
    ADD CONSTRAINT devices_last_ip_host
        CHECK (masklen(last_ip) = CASE family(last_ip) WHEN 4 THEN 32 ELSE 128 END),
    ADD CONSTRAINT devices_client_device_only
        CHECK (client IS NULL OR (kind = 'device' AND octet_length(client) BETWEEN 1 AND 64));
