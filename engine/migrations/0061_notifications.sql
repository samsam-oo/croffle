-- Devices that get a phone notification when a reply finished
-- (engine/src/notifications.rs). The gateway's send token is a sealed file
-- on the engine's disk, never stored here. Revoking a device ends its
-- notifications with it.
CREATE TABLE croffle.notifications (
    device_id bigint PRIMARY KEY REFERENCES croffle.devices (id) ON DELETE CASCADE,
    -- Origin of the only gateway the token may be sent to.
    gateway text NOT NULL CHECK (octet_length(gateway) BETWEEN 1 AND 512),
    -- Name of the sealed file: 32 random bytes as lowercase hex, new with
    -- every token.
    generation text NOT NULL UNIQUE CHECK (generation ~ '^[0-9a-f]{64}$')
);
