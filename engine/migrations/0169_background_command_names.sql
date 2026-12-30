-- What the app shows of a background command (docs/adr/0366).
--
-- name: what the bot says the command is for, on one line, without control
-- and direction characters. Unlike the command it is also in the event log.
-- NULL when the bot gave none and for older rows.
-- output_withheld: the output looked like a credential, so it was not stored.
-- `output` is '' for a command that wrote nothing and NULL when it was
-- withheld, never learned, or deleted a day after the end, which also clears
-- this mark.
-- reason 'user': the user stopped the command in the app.
ALTER TABLE croffle.background_commands
    ADD COLUMN name text CHECK (char_length(name) BETWEEN 1 AND 60),
    ADD COLUMN output_withheld boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT background_commands_withheld
        CHECK (NOT output_withheld OR output IS NULL),
    DROP CONSTRAINT background_commands_reason_check,
    ADD CONSTRAINT background_commands_reason_check
        CHECK (reason IN ('request', 'user', 'access', 'time_limit'));
