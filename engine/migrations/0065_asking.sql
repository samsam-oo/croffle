-- Questions an AI asks the user in the middle of its turn with `/ask`
-- (engine/src/ai/tools/asking.rs). A row is one question card of one running
-- turn (`turn` is the cursor of its `ai_started` event). The first valid
-- answer of any paired device closes it, as do the deadline and the end of
-- the turn; a closed card never opens again.
CREATE TABLE croffle.asking (
    request_id text PRIMARY KEY CHECK (request_id ~ '^[0-9a-f]{32}$'),
    session_id bigint NOT NULL REFERENCES croffle.sessions (id),
    bot_id bigint NOT NULL REFERENCES croffle.bots (id),
    turn bigint NOT NULL REFERENCES croffle.events (cursor),
    -- The turn's device.
    requested_by bigint NOT NULL REFERENCES croffle.actors (id),
    -- The prompt's title, repeated in the event that closes the card.
    title text NOT NULL,
    -- The validated prompt, as compact JSON text.
    prompt text NOT NULL CHECK (octet_length(prompt) BETWEEN 2 AND 262144),
    status text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'answered', 'cancelled', 'expired', 'interrupted')),
    -- The answers as compact JSON text, only until the turn ends: they may
    -- hold a file. The event log keeps a short summary.
    answers text CHECK (octet_length(answers) BETWEEN 2 AND 32768),
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    closed_at timestamptz,
    CHECK (answers IS NULL OR status = 'answered'),
    CHECK ((status = 'pending') = (closed_at IS NULL)),
    CHECK (expires_at > created_at)
);

-- A turn has at most one open card.
CREATE UNIQUE INDEX asking_open ON croffle.asking (turn) WHERE status = 'pending';
CREATE INDEX asking_session ON croffle.asking (session_id) WHERE status = 'pending';
