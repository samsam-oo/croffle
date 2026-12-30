-- The turns with the app's tools that a managed connection started lately for
-- another bot or a webhook, not for a person (engine/src/chat/channel.rs).
--
-- Such a turn can post and call webhooks, and what it reaches may answer with
-- the next message or delivery. That loop leaves the engine, so no chain of
-- turns (0145) shows it; a rolling limit per connection ends it. Rows go once
-- they no longer count.
CREATE TABLE croffle.channel_automatic_turns (
    turn bigint PRIMARY KEY REFERENCES croffle.events (cursor) ON DELETE CASCADE,
    connection_id text NOT NULL
        REFERENCES croffle.channel_connections (id) ON DELETE CASCADE,
    started_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX channel_automatic_turns_recent
    ON croffle.channel_automatic_turns (connection_id, started_at);
