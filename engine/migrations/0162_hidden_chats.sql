-- Hidden chats (docs/adr/0360, engine/src/chat/hidden.rs): a chat that goes on
-- out of the chat list, without unread counts and alerts for its replies.
-- What needs the user still reaches them. It is no secret: Settings and search
-- show it. A chat has one place: archiving shows it no longer as hidden, and
-- hiding takes it out of the archive.
--
-- `peer_bot` marks the direct chat in which its bot does the hidden work that
-- another bot gives it (engine/src/chat/handoff.rs): one for each two bots, so
-- repeated work does not use up the places for chats. It outlives that bot.
ALTER TABLE croffle.session_records
    ADD COLUMN hidden boolean NOT NULL DEFAULT false,
    ADD COLUMN peer_bot bigint REFERENCES croffle.bot_records (id),
    ADD CONSTRAINT sessions_one_place CHECK (NOT (archived AND hidden));

CREATE UNIQUE INDEX sessions_peer ON croffle.session_records (bot_id, peer_bot)
    WHERE peer_bot IS NOT NULL AND deleted_at IS NULL;

CREATE OR REPLACE VIEW croffle.sessions AS
SELECT id, bot_id, lease, lease_expires, created_at, ai_turn, cancel_requested,
       is_primary, members, title, folder_id, pinned, archived, auto_title,
       parallel_turns, placed_by_hand, channel_only, notes, notes_version, connected_app,
       schedule_id, hidden, peer_bot
FROM croffle.session_records WHERE deleted_at IS NULL;
