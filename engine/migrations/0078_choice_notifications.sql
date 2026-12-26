-- The `settings_changed` event that announced a question about a connected
-- account, so that engine/src/notifications.rs can tell it from the events
-- of answers and closed questions, which look the same, and name its chat.
-- NULL for questions asked before.
ALTER TABLE croffle.integration_choices
    ADD COLUMN asked bigint UNIQUE REFERENCES croffle.events (cursor);
