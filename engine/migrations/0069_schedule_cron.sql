-- A schedule may repeat by a cron expression (recurrence 'cron').
--
-- cron holds the approved expression exactly: five fields, minute hour
-- day-of-month month day-of-week, read in the row's zone. Only
-- engine/src/schedule_cron.rs parses it, so croffle.schedule_next does not
-- know this recurrence and raises on it; the engine computes each next
-- due_at itself. Such a row always wakes the AI and, by the checks of
-- migration 24, has neither every_seconds nor local_time. Existing
-- schedules do not change.
ALTER TABLE croffle.schedules
    ADD COLUMN cron text
        CONSTRAINT schedules_cron_check CHECK (octet_length(cron) BETWEEN 1 AND 128),
    DROP CONSTRAINT schedules_recurrence_check,
    ADD CONSTRAINT schedules_recurrence_check
        CHECK (recurrence IN ('once', 'daily', 'weekdays', 'weekly', 'interval', 'cron')),
    ADD CONSTRAINT schedules_cron_rule_check
        CHECK ((recurrence = 'cron') = (cron IS NOT NULL)),
    ADD CONSTRAINT schedules_cron_wake_check
        CHECK (recurrence <> 'cron' OR wake);
