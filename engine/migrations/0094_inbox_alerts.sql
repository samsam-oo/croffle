-- Preferences belong to the pairing, even for a local-only Mac or HTTP
-- browser. Neither a preference nor a foreground view opts a device in.
ALTER TABLE croffle.devices
    ADD COLUMN alert_configured boolean NOT NULL DEFAULT false,
    ADD COLUMN alert_important boolean NOT NULL DEFAULT true,
    ADD COLUMN alert_replies boolean NOT NULL DEFAULT false,
    ADD COLUMN alert_scheduled boolean NOT NULL DEFAULT false,
    ADD COLUMN alert_chats jsonb NOT NULL DEFAULT '{}';

-- Keep existing opt-ins. The client knows whether it had a local-only
-- opt-in; its one-time initialization never overrides a saved choice.
UPDATE croffle.devices d
SET alert_configured = true, alert_replies = true, alert_scheduled = true
WHERE EXISTS (SELECT FROM croffle.notifications n WHERE n.device_id = d.id);

-- A mobile shell has no local alert path for an acknowledged event.
ALTER TABLE croffle.notifications
    ADD COLUMN push_only boolean NOT NULL DEFAULT false;

-- Short-lived leases per document, not a last-writer-wins flag shared by
-- all browser tabs. A crash can discard them without losing preferences.
CREATE UNLOGGED TABLE croffle.alert_views (
    device_id bigint NOT NULL REFERENCES croffle.devices (id) ON DELETE CASCADE,
    tab text NOT NULL,
    view text NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (device_id, tab)
);
