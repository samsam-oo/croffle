-- When each event was stored, as Unix milliseconds (`croffle.v1.Event`
-- `created_at_ms`). Events stored before this migration have no known time
-- and keep 0, which clients read as unknown; nothing infers one for them.
-- Every later insert takes the database clock at the moment of the insert,
-- by any engine version: engine/src/events.rs never supplies the column, so
-- a caller cannot choose the time of an event.
--
-- The constant default fills existing rows without rewriting the table or
-- touching the append-only trigger; the second statement then switches the
-- default for new rows only. The check mirrors the wire range of
-- `created_at_ms`, 0 to 8.64e15 (the largest time a JavaScript Date holds).
ALTER TABLE croffle.events
    ADD COLUMN created_at_ms bigint NOT NULL DEFAULT 0
        CHECK (created_at_ms BETWEEN 0 AND 8640000000000000);

ALTER TABLE croffle.events
    ALTER COLUMN created_at_ms
        SET DEFAULT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint;
