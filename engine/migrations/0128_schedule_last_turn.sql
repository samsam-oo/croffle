-- The latest AI turn (cursor of its `ai_started` event) this schedule
-- started, written in the transaction that starts it. While that turn runs
-- it may cancel this one schedule, once its work is over
-- (engine/src/ai/tools/schedule.rs). NULL until a turn started, and for the
-- turns of occurrences before this migration.
ALTER TABLE croffle.schedules
    ADD COLUMN last_turn bigint REFERENCES croffle.events (cursor);
