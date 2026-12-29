-- Background commands of the AI's `/job` tool (engine/src/chat/job.rs). The
-- node runs the command; this row names it, so it survives an engine restart,
-- and says what became of it. The command and the end of its output are
-- stored here only, never in the event log. A row is deleted a week after
-- its command ended, its output a day after.
CREATE TABLE croffle.background_commands (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    -- The chat, bot, and AI turn (cursor of `ai_started`) that started it.
    session_id bigint NOT NULL REFERENCES croffle.session_records (id),
    bot_id bigint NOT NULL REFERENCES croffle.bot_records (id),
    turn bigint NOT NULL REFERENCES croffle.events (cursor),
    -- Whether that turn could see the notes kept for the chat. The turn
    -- started once the command ended sees them only then.
    sees_notes boolean NOT NULL,
    -- The device it runs for, actor of the turn once it ended. NULL once
    -- that device is revoked: the command is then stopped and starts nothing.
    device_id bigint REFERENCES croffle.devices (id) ON DELETE SET NULL,
    -- NULL once the node is removed: nobody can tell any more how it ended.
    node_id bigint REFERENCES croffle.devices (id) ON DELETE SET NULL,
    -- The name the engine gave it on the node, random and used once.
    node_job text NOT NULL UNIQUE CHECK (node_job ~ '^[0-9a-f]{32}$'),
    command text NOT NULL CHECK (octet_length(command) BETWEEN 1 AND 8192),
    -- 'starting' until the node said that it runs.
    state text NOT NULL DEFAULT 'starting'
        CHECK (state IN ('starting', 'running', 'succeeded', 'failed', 'stopped', 'lost')),
    -- While it runs, why it is being stopped; once stopped, why it was.
    reason text CHECK (reason IN ('request', 'access', 'time_limit')),
    -- Set for a command that ended by itself, where known.
    exit_status integer,
    signal integer,
    -- The end of its output, and whether older output is left out.
    output text,
    output_cut boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz,
    -- Its end was read by the bot, started a turn, or is of no interest.
    settled boolean NOT NULL DEFAULT false,
    -- The turn its end started (cursor of `ai_started`).
    wake_turn bigint UNIQUE REFERENCES croffle.events (cursor),
    CHECK ((state IN ('starting', 'running')) = (ended_at IS NULL)),
    CHECK (state <> 'stopped' OR reason IS NOT NULL),
    CHECK (state IN ('succeeded', 'failed') OR (exit_status IS NULL AND signal IS NULL)),
    CHECK (wake_turn IS NULL OR settled)
);

-- What every pass reads.
CREATE INDEX background_commands_live ON croffle.background_commands (bot_id)
    WHERE state IN ('starting', 'running');
CREATE INDEX background_commands_ended ON croffle.background_commands (ended_at)
    WHERE ended_at IS NOT NULL;
CREATE INDEX background_commands_session ON croffle.background_commands (session_id, id);
-- Serve the removal of a device or node.
CREATE INDEX background_commands_device ON croffle.background_commands (device_id);
CREATE INDEX background_commands_node ON croffle.background_commands (node_id);
