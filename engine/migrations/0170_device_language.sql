-- The language of the app on each device (docs/adr/0350,
-- engine/src/notifications/language.rs). The app keeps the choice and reports
-- it here, for what the engine writes itself: alerts and the Inbox. English
-- until a device has reported one.
--
-- The constant default fills existing devices without rewriting the table.
ALTER TABLE croffle.devices
    ADD COLUMN language text NOT NULL DEFAULT 'en' CHECK (language IN ('en', 'ko'));
