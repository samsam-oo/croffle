-- Periodic cleanup of MEMORY and the notes filed from it
-- (engine/src/documents/idle/consolidate.rs), without any model run: when
-- each bot is due next. Every bot is due at once after this migration and
-- after its row is created.
ALTER TABLE croffle.idle_reviews
    ADD COLUMN sweep_at timestamptz NOT NULL DEFAULT now();
