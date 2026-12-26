-- A preview choice belongs to the pairing, not to either push registration:
-- a running Mac or HTTP tab may have no registration at all. The random
-- binding identifies stale clicks after pairing again or changing engines.
-- It is public; the Apple preview key stays in the sealed token file.
ALTER TABLE croffle.devices
    ADD COLUMN notification_previews boolean NOT NULL DEFAULT true,
    ADD COLUMN notification_binding text NOT NULL UNIQUE
        DEFAULT replace(gen_random_uuid()::text, '-', '')
        CHECK (notification_binding ~ '^[0-9a-f]{32}$');
