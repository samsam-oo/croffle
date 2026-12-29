-- The look of a bot's drawn picture: up to five words, now also for its shape
-- and color. As in 0135, only the form is checked here.
ALTER TABLE croffle.bot_records RENAME COLUMN profile_wears TO profile_look;
ALTER TABLE croffle.bot_records
    DROP CONSTRAINT bot_records_profile_wears_check,
    ADD CONSTRAINT bot_records_profile_look_check
        CHECK (profile_look ~ '^([a-z][a-z-]{0,15}( [a-z][a-z-]{0,15}){0,4})?$');
ALTER VIEW croffle.bots RENAME COLUMN profile_wears TO profile_look;
