-- The registration boundary lets an idle workspace skip projecting the
-- Inbox without sending old activity when somebody first opts in.
ALTER TABLE croffle.notifications
    ADD COLUMN enabled_at_ms bigint NOT NULL DEFAULT
        floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint;
