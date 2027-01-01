-- Recovery metadata is internal, never projected through the event views.
-- Existing forced workspace RLS and runtime grants apply to these columns.
ALTER TABLE croffle.event_records
    ADD COLUMN restart_state text NOT NULL DEFAULT ''
        CHECK (restart_state IN ('', 'queued', 'running', 'pending', 'notice', 'done')),
    ADD COLUMN restart_attempt smallint NOT NULL DEFAULT 0
        CHECK (restart_attempt BETWEEN 0 AND 1),
    ADD COLUMN restart_turn bigint,
    ADD COLUMN restart_calls bytea NOT NULL DEFAULT '',
    ADD COLUMN restart_blocked boolean NOT NULL DEFAULT false,
    ADD COLUMN restart_steering boolean NOT NULL DEFAULT false;
CREATE INDEX events_restart_pending ON croffle.event_records (workspace_id, session_id, cursor)
    WHERE restart_state IN ('queued', 'pending', 'notice');
CREATE INDEX events_restart_running ON croffle.event_records (workspace_id, restart_turn)
    WHERE restart_state = 'running';
