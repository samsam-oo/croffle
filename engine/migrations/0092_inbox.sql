-- One workspace per account. The feed is a view of existing sources; store
-- only acknowledgments of specific occurrences, never another copy of text.
CREATE TABLE croffle.inbox_reads (
    id text PRIMARY KEY CHECK (id ~ '^[a-z0-9:_-]{1,128}$'),
    read_at timestamptz NOT NULL DEFAULT now(),
    resolved boolean NOT NULL CHECK (NOT resolved OR starts_with(id, 'failure:'))
);
CREATE INDEX inbox_reads_retention ON croffle.inbox_reads (read_at);

-- Commit one revision with each changed batch. A max(timestamp) or sequence
-- alone would miss a concurrent writer that commits out of order.
CREATE TABLE croffle.inbox_version (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    revision bigint NOT NULL DEFAULT 0
);
INSERT INTO croffle.inbox_version DEFAULT VALUES;

-- Recent activity by event time, then the corresponding turn and whether
-- the same bot has since succeeded. No index on streaming text or tool calls.
CREATE INDEX inbox_recent ON croffle.events (kind, created_at_ms DESC, cursor DESC)
    WHERE kind IN ('assistant', 'reminder', 'ask_requested', 'approval_requested', 'ai_failed');
CREATE INDEX inbox_turn ON croffle.events (session_id, bot_id, cursor DESC)
    WHERE kind = 'ai_started';
CREATE INDEX inbox_retry ON croffle.events (session_id, bot_id, cursor DESC)
    WHERE kind = 'assistant';
CREATE INDEX inbox_failure ON croffle.events (session_id, cursor DESC)
    WHERE kind = 'ai_failed';
CREATE INDEX inbox_failure_changes ON croffle.events (cursor DESC)
    WHERE kind IN ('assistant', 'ai_failed');
CREATE INDEX inbox_denial ON croffle.events (approval_id) WHERE kind = 'approval_denied';
CREATE INDEX inbox_answered_choice ON croffle.integration_choices (created_at DESC)
    WHERE selected IS NOT NULL;
