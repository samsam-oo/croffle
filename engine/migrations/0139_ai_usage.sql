-- What every run of an AI CLI used (engine/src/ai/ledger.rs, docs/adr/0314):
-- one row per account attempt that was handed its prompt or reported usage.
-- Counts are sums over the run's calls and NULL where the CLI reported
-- none. Only counts and names of settings, never text, commands, or
-- credentials.
CREATE TABLE croffle.ai_usage (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    started_at timestamptz NOT NULL,
    ended_at timestamptz NOT NULL,
    kind text NOT NULL CHECK (kind IN (
        'chat', 'group', 'guest', 'connected', 'scheduled', 'automatic', 'channel',
        'people', 'capture', 'learning', 'dream', 'helper', 'compaction')),
    -- 'cancelled' for a run stopped from outside before it ended, by a
    -- person, newer work, or a limit on more than this run.
    outcome text NOT NULL CHECK (outcome IN ('ok', 'failed', 'cancelled')),
    -- NULL for the engine's own helper. A deleted bot or chat keeps its row
    -- in these tables, and so its usage.
    bot_id bigint REFERENCES croffle.bot_records (id),
    -- NULL where a run belongs to no chat.
    session_id bigint REFERENCES croffle.session_records (id),
    -- Cursor of `ai_started`; NULL for a run that is no turn of a chat.
    turn_id bigint REFERENCES croffle.events (cursor),
    -- NULL once the account is removed.
    account_id bigint REFERENCES croffle.ai_accounts (id) ON DELETE SET NULL,
    provider text NOT NULL CHECK (provider IN ('codex', 'claude')),
    -- As chosen, or for the CLI's default as the CLI named it, if it did.
    model text NOT NULL,
    -- NULL for the CLI's default.
    effort text,
    calls bigint CHECK (calls > 0),
    -- Input that was neither read from nor written to the cache.
    input_tokens bigint CHECK (input_tokens >= 0),
    cache_write_tokens bigint CHECK (cache_write_tokens >= 0),
    cache_read_tokens bigint CHECK (cache_read_tokens >= 0),
    -- Includes reasoning_tokens.
    output_tokens bigint CHECK (output_tokens >= 0),
    reasoning_tokens bigint CHECK (reasoning_tokens >= 0),
    -- The context after the last call, and the model's window.
    context_tokens bigint CHECK (context_tokens > 0),
    window_tokens bigint CHECK (window_tokens > 0),
    tool_calls bigint NOT NULL CHECK (tool_calls >= 0)
);

CREATE INDEX ai_usage_started ON croffle.ai_usage (started_at);
-- Serves the removal of an account.
CREATE INDEX ai_usage_account ON croffle.ai_usage (account_id);
