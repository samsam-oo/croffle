-- An Apple send token and a Web Push subscription have independent opt-ins
-- and generations. Both remain sealed files, bound to the device and the
-- scope (Apple gateway origin or VAPID public key). Existing Apple files
-- and their associated data are unchanged.
ALTER TABLE croffle.notifications RENAME COLUMN gateway TO scope;
ALTER TABLE croffle.notifications
    ADD COLUMN web_push boolean NOT NULL DEFAULT false,
    DROP CONSTRAINT notifications_pkey,
    ADD PRIMARY KEY (device_id, web_push);
