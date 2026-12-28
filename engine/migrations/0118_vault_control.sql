-- Each account has its own database. Retain the epoch across unlocks so
-- work that was authorized before a lock cannot become valid again.
CREATE TABLE croffle.vault_control (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    locked boolean NOT NULL DEFAULT false,
    epoch bigint NOT NULL DEFAULT 0 CHECK (epoch >= 0)
);
INSERT INTO croffle.vault_control DEFAULT VALUES;

CREATE TABLE croffle.vault_protected_browsers (
    bot bigint PRIMARY KEY REFERENCES croffle.bots (id)
);
-- Old viewer takeovers were not tracked, and even failed or pruned form
-- submissions may have left cookies. No existing profile is known clean.
INSERT INTO croffle.vault_protected_browsers (bot) SELECT id FROM croffle.bots;

-- Keep the time and type of dispatch stable even if the worker disappears
-- before it can report a final outcome. Never alert on pre-upgrade history.
ALTER TABLE croffle.vault_activity
    ADD COLUMN dispatched_at_ms bigint,
    ADD COLUMN automatic boolean NOT NULL DEFAULT false,
    DROP CONSTRAINT vault_activity_outcome_check,
    ADD CHECK (outcome IN ('dispatched', 'submitted', 'failed', 'cancelled', 'expired', 'denied'));
