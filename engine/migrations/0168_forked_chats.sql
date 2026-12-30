-- Forked chats and chats with messages taken back (docs/adr/0364,
-- docs/adr/0365).
--
-- fork_of, fork_at: the chat it was copied from and the message there after
-- which it goes its own way; NULL and zero for any other chat.
-- fork_end: the last copied event in this chat. Devices read what is up to it
-- as history only; it is no news to them.
-- rewound: the latest `chat_rewound` event that is not undone, or zero. A
-- provider session (croffle.ai_sessions) whose `last_turn` is older knows
-- messages the chat no longer has and is never resumed.
ALTER TABLE croffle.session_records
    ADD COLUMN fork_of bigint REFERENCES croffle.session_records (id),
    ADD COLUMN fork_at bigint NOT NULL DEFAULT 0 CHECK (fork_at >= 0),
    ADD COLUMN fork_end bigint NOT NULL DEFAULT 0 CHECK (fork_end >= 0),
    ADD COLUMN rewound bigint NOT NULL DEFAULT 0 CHECK (rewound >= 0),
    ADD CONSTRAINT sessions_fork CHECK (
        (fork_of IS NULL) = (fork_at = 0) AND (fork_of IS NULL) = (fork_end = 0)
    );
CREATE INDEX sessions_fork_of ON croffle.session_records (fork_of) WHERE fork_of IS NOT NULL;

CREATE OR REPLACE VIEW croffle.sessions AS
SELECT id, bot_id, lease, lease_expires, created_at, ai_turn, cancel_requested,
       is_primary, members, title, folder_id, pinned, archived, auto_title,
       parallel_turns, placed_by_hand, channel_only, notes, notes_version, connected_app,
       schedule_id, hidden, peer_bot, fork_of, fork_at, fork_end, rewound
FROM croffle.session_records WHERE deleted_at IS NULL;
