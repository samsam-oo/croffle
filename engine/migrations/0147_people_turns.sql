-- A question from a friend or a shared room is a turn of the bot with all of
-- its tools (engine/src/people/turn.rs). Its events, approvals and lease
-- belong to a hidden chat (`channel_only`), one per room and bot; this table
-- tells it from the chat of a channel conversation.
CREATE TABLE croffle.people_sessions (
    room text NOT NULL REFERENCES croffle.people_rooms (id) ON DELETE CASCADE,
    bot_id bigint NOT NULL REFERENCES croffle.bot_records (id),
    session_id bigint NOT NULL UNIQUE REFERENCES croffle.session_records (id) ON DELETE CASCADE,
    PRIMARY KEY (room, bot_id)
);

-- When such turns began, for the rolling limit of a room. A request goes once
-- it is answered, so it cannot be counted. Rows past the window are removed.
CREATE TABLE croffle.people_turns (
    room text NOT NULL REFERENCES croffle.people_rooms (id) ON DELETE CASCADE,
    started_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX people_turns_room ON croffle.people_turns (room, started_at);

-- A turn may wait for an approval for a long time. The worker that claimed a
-- question renews the claim; one that lapsed was interrupted, as is every
-- claim from before this migration.
ALTER TABLE croffle.people_requests
    ADD COLUMN alive_until timestamptz NOT NULL DEFAULT clock_timestamp();
