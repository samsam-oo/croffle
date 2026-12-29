-- The look of a bot's drawn picture: up to six words, now also for its
-- personality. As in 0137, only the form is checked here.
ALTER TABLE croffle.bot_records
    DROP CONSTRAINT bot_records_profile_look_check,
    ADD CONSTRAINT bot_records_profile_look_check
        CHECK (profile_look ~ '^([a-z][a-z-]{0,15}( [a-z][a-z-]{0,15}){0,5})?$');
