-- The accessories of a bot's drawn picture: up to three words. The catalog is
-- the web's; only the form is checked here, and the engine refuses repeats.
ALTER TABLE croffle.bot_records
    ADD COLUMN profile_wears text NOT NULL DEFAULT ''
        CHECK (profile_wears ~ '^([a-z][a-z-]{0,15}( [a-z][a-z-]{0,15}){0,2})?$');

CREATE OR REPLACE VIEW croffle.bots AS
SELECT id, name, is_default, created_by, created_at, profile_photo, profile_named,
       profile_wears
FROM croffle.bot_records WHERE deleted_at IS NULL;
