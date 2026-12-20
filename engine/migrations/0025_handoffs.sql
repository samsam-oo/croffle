-- Waking reminders and bot-to-bot work.
--
-- Reminders (engine/src/chat/schedule.rs): a reminder approved before this
-- migration was approved as a plain note, with no AI turn, so it keeps that
-- delivery (wake = false) until `/schedule upgrade` approves it again. Every
-- reminder created from now on wakes its chat: at its due time the same
-- chat takes an AI turn that checks back and carries on. Scheduled prompts
-- always run an AI turn, whatever `wake` says.
ALTER TABLE croffle.schedules ADD COLUMN wake boolean NOT NULL DEFAULT false;
-- The AI turn (cursor of its `ai_started` event) whose request created the
-- schedule, so a waking reminder can quote that request as reference: the
-- turn that asked for a new schedule, or for an upgraded one the turn of
-- its original approval. NULL when unknown.
ALTER TABLE croffle.schedules
    ADD COLUMN original_turn bigint REFERENCES croffle.events (cursor);

-- Bot work (engine/src/chat/handoff.rs, the AI's `/bots` tool). A handoff
-- is one approved `send` or `delegate` of an AI turn in its source chat: an
-- explicit brief for each of one to four other bots. The engine starts
-- each job as an AI turn of its target bot's primary chat, with the
-- sponsor (the approving device) as actor, and links the job to that
-- turn in the same transaction. A job ends with its turn: the first
-- `assistant`, `ai_failed`, or `ai_cancelled` event of the target chat
-- after its `ai_started`. Once every job of a `delegate` has ended, the
-- source chat takes one report turn, linked in the same transaction that
-- closes the handoff, so it is reported at most once. A `send` reports
-- nothing back.
--
-- Revoking the sponsor deletes its handoffs with their jobs; a cancelled
-- handoff starts no further job and no report.
CREATE TABLE croffle.handoffs (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    mode text NOT NULL CHECK (mode IN ('send', 'delegate')),
    -- The chat, bot, and AI turn (cursor of `ai_started`) that asked.
    session_id bigint NOT NULL REFERENCES croffle.sessions (id),
    bot_id bigint NOT NULL REFERENCES croffle.bots (id),
    source_turn bigint NOT NULL REFERENCES croffle.events (cursor),
    -- The device that approved the handoff, the actor of its turns.
    device_id bigint NOT NULL REFERENCES croffle.devices (id) ON DELETE CASCADE,
    approval_id bigint NOT NULL UNIQUE REFERENCES croffle.approvals (id),
    -- 'open' until every job ended (send) or the report turn started
    -- (delegate), then 'done'; 'cancelled' once cancelled.
    state text NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'done', 'cancelled')),
    -- The report turn of a delegate, set as it starts.
    report_turn bigint REFERENCES croffle.events (cursor),
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK (report_turn IS NULL OR (mode = 'delegate' AND state = 'done'))
);

CREATE TABLE croffle.handoff_jobs (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    handoff_id bigint NOT NULL REFERENCES croffle.handoffs (id) ON DELETE CASCADE,
    -- Order within the handoff, from 1.
    position smallint NOT NULL CHECK (position BETWEEN 1 AND 4),
    -- The target bot and its chat.
    bot_id bigint NOT NULL REFERENCES croffle.bots (id),
    session_id bigint NOT NULL REFERENCES croffle.sessions (id),
    brief text NOT NULL CHECK (octet_length(brief) BETWEEN 1 AND 2048),
    state text NOT NULL DEFAULT 'pending'
        CHECK (state IN ('pending', 'running', 'done', 'failed', 'cancelled')),
    -- The target turn (cursor of its `ai_started`), set as it starts.
    turn bigint REFERENCES croffle.events (cursor),
    -- The event that ended the turn, and its fault code when it failed.
    ended bigint REFERENCES croffle.events (cursor),
    fault text CHECK (fault IS NULL OR fault ~ '^[a-z]{1,32}$'),
    ended_at timestamptz,
    UNIQUE (handoff_id, position),
    UNIQUE (handoff_id, bot_id),
    CHECK ((state = 'pending') = (turn IS NULL) OR state = 'cancelled'),
    CHECK ((state IN ('pending', 'running')) = (ended_at IS NULL)),
    CHECK ((ended IS NOT NULL) = (state IN ('done', 'failed') OR (state = 'cancelled' AND turn IS NOT NULL)))
);

-- Only unfinished work is read on every pass.
CREATE INDEX handoffs_open ON croffle.handoffs (id) WHERE state = 'open';
CREATE INDEX handoffs_session ON croffle.handoffs (session_id, id);
-- Serves the cascade when a device is revoked.
CREATE INDEX handoffs_device ON croffle.handoffs (device_id);
CREATE INDEX handoff_jobs_pending ON croffle.handoff_jobs (handoff_id) WHERE state = 'pending';
CREATE INDEX handoff_jobs_running ON croffle.handoff_jobs (id) WHERE state = 'running';
