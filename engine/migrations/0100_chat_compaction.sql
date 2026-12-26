-- Context belongs to one provider login in one direct chat. No backfill:
-- older assistant events don't tell us which login actually answered.
ALTER TABLE croffle.ai_sessions
    ADD COLUMN used_tokens bigint CHECK (used_tokens > 0),
    ADD COLUMN window_tokens bigint CHECK (window_tokens > 0),
    ADD COLUMN last_model text NOT NULL DEFAULT '',
    ADD COLUMN last_effort text,
    ADD COLUMN last_fast boolean NOT NULL DEFAULT false,
    ADD COLUMN last_turn bigint,
    ADD COLUMN compact_count integer NOT NULL DEFAULT 0 CHECK (compact_count >= 0),
    ADD COLUMN compact_kind text CHECK (compact_kind IN
        ('native', 'fork', 'summary', 'excerpts', 'recovery')),
    ADD COLUMN compact_at timestamptz,
    ADD COLUMN compact_turn bigint,
    ADD COLUMN before_tokens bigint CHECK (before_tokens > 0),
    -- First actual reading afterwards, not a moving threshold.
    ADD COLUMN after_tokens bigint CHECK (after_tokens > 0),
    ADD COLUMN summary text NOT NULL DEFAULT '',
    ADD COLUMN through_turn bigint NOT NULL DEFAULT 0 CHECK (through_turn >= 0),
    -- A fold starts fresh; a fork resumes the new remote with the tail only.
    ADD COLUMN pending text CHECK (pending IN ('fold', 'fork'));

-- The ai_started cursor of each successfully answered private app message.
-- An account removal erases the association and its checkpoint together.
CREATE TABLE croffle.ai_context_turns (
    session_id bigint NOT NULL,
    account_id bigint NOT NULL,
    turn_id bigint PRIMARY KEY,
    FOREIGN KEY (session_id, account_id)
        REFERENCES croffle.ai_sessions (session_id, account_id) ON DELETE CASCADE
);
CREATE INDEX ai_context_history ON croffle.ai_context_turns (session_id, account_id, turn_id);

CREATE TABLE croffle.chat_context_settings (
    bot_id bigint PRIMARY KEY REFERENCES croffle.bots (id) ON DELETE CASCADE,
    auto_compact boolean NOT NULL DEFAULT true,
    keep_warm boolean NOT NULL DEFAULT true
);
