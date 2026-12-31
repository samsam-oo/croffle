-- A post in a friend or group chat alerts unless that chat is muted, whatever
-- the device chose for replies. A phone alert that waits keeps saying so.
ALTER TABLE croffle.phone_alert_holds
    DROP CONSTRAINT phone_alert_holds_category_check,
    ADD CONSTRAINT phone_alert_holds_category_check
        CHECK (category IN ('important', 'replies', 'scheduled', 'posts'));
