-- A coding session has its own identity. Its first chat receives wake-ups;
-- other links do not copy a transcript or grant another bot control.
CREATE TABLE croffle.acp_sessions (
    workspace_id text NOT NULL DEFAULT croffle.workspace(),
    id bigint GENERATED ALWAYS AS IDENTITY,
    bot_id bigint NOT NULL,
    chat_id bigint NOT NULL,
    turn bigint NOT NULL,
    device_id bigint NOT NULL,
    node_id bigint NOT NULL,
    worker_key text NOT NULL,
    title text NOT NULL,
    folder text NOT NULL,
    task text NOT NULL,
    manual boolean NOT NULL,
    state text NOT NULL CHECK (state IN ('starting','running','bot_question','question','approval','stopping','done','failed','stopped')),
    pending jsonb,
    dispatch jsonb,
    queued text[] NOT NULL DEFAULT '{}',
    bot_answers integer NOT NULL DEFAULT 0 CHECK (bot_answers BETWEEN 0 AND 3),
    progress_count integer NOT NULL DEFAULT 0,
    wake boolean NOT NULL DEFAULT false,
    wake_turn bigint,
    result text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz,
    PRIMARY KEY (workspace_id,id),
    UNIQUE (workspace_id,worker_key)
);
CREATE INDEX acp_wake ON croffle.acp_sessions (workspace_id,updated_at) WHERE wake;
CREATE INDEX acp_active ON croffle.acp_sessions (workspace_id,node_id) WHERE ended_at IS NULL;

CREATE TABLE croffle.acp_links (
    workspace_id text NOT NULL DEFAULT croffle.workspace(),
    session_id bigint NOT NULL,
    chat_id bigint NOT NULL,
    PRIMARY KEY (workspace_id,session_id,chat_id),
    FOREIGN KEY (workspace_id,session_id) REFERENCES croffle.acp_sessions ON DELETE CASCADE
);
CREATE INDEX acp_by_chat ON croffle.acp_links (workspace_id,chat_id,session_id);

CREATE TABLE croffle.acp_steps (
    workspace_id text NOT NULL DEFAULT croffle.workspace(),
    id bigint GENERATED ALWAYS AS IDENTITY,
    session_id bigint NOT NULL,
    kind text NOT NULL,
    summary text NOT NULL,
    body text NOT NULL,
    file text,
    added integer,
    removed integer,
    size bigint NOT NULL,
    cut boolean NOT NULL,
    reason text,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id,id),
    FOREIGN KEY (workspace_id,session_id) REFERENCES croffle.acp_sessions ON DELETE CASCADE
);
CREATE INDEX acp_timeline ON croffle.acp_steps (workspace_id,session_id,id);

DO $$
DECLARE t regclass;
BEGIN
    FOREACH t IN ARRAY ARRAY['croffle.acp_sessions'::regclass, 'croffle.acp_links'::regclass, 'croffle.acp_steps'::regclass] LOOP
        EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', t);
        EXECUTE format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', t);
        EXECUTE format('CREATE POLICY workspace_isolation ON %s USING (workspace_id = croffle.workspace()) WITH CHECK (workspace_id = croffle.workspace())', t);
        EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON %s TO croffle_runtime', t);
    END LOOP;
END $$;
GRANT USAGE, SELECT ON SEQUENCE croffle.acp_sessions_id_seq, croffle.acp_steps_id_seq TO croffle_runtime;
