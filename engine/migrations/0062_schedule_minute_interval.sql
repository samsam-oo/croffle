-- An 'interval' schedule may repeat as often as every minute; migration 24
-- required at least 15. Existing schedules keep their period, and the
-- longest period stays 365 days.
ALTER TABLE croffle.schedules
    DROP CONSTRAINT schedules_every_seconds_check,
    ADD CONSTRAINT schedules_every_seconds_check
        CHECK (every_seconds BETWEEN 60 AND 31536000);
