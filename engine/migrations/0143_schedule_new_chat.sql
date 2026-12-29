-- A scheduled prompt may run in a chat of its own (docs/adr/0329). With
-- `new_chat` every due occurrence opens a chat with the bots of the
-- schedule's chat and runs there (engine/src/chat/schedule.rs); without it,
-- as for every schedule so far, it runs in the schedule's own chat
-- (`session_id`). A reminder always checks back on its own chat.
ALTER TABLE croffle.schedules
    ADD COLUMN new_chat boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT schedules_new_chat_check CHECK (NOT new_chat OR kind = 'prompt');

-- The repeating schedule that opened this chat, so that it can be listed and
-- cancelled there too. NULL for every other chat and once the schedule is
-- gone, which a one-time one is as soon as it runs.
ALTER TABLE croffle.session_records
    ADD COLUMN schedule_id bigint REFERENCES croffle.schedules (id) ON DELETE SET NULL;
CREATE INDEX sessions_schedule ON croffle.session_records (schedule_id)
    WHERE schedule_id IS NOT NULL;

CREATE OR REPLACE VIEW croffle.sessions AS
SELECT id, bot_id, lease, lease_expires, created_at, ai_turn, cancel_requested,
       is_primary, members, title, folder_id, pinned, archived, auto_title,
       parallel_turns, placed_by_hand, channel_only, notes, notes_version, connected_app,
       schedule_id
FROM croffle.session_records WHERE deleted_at IS NULL;
