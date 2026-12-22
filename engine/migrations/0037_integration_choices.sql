-- Which connected account an AI turn may use for an app when its bot has
-- more than one (engine/src/integrations/choices.rs). A row is one question
-- to the user, for one app of one running turn (`turn` is the cursor of its
-- `ai_started` event), and holds for that turn only. The user may change the
-- answer while the turn runs. A question asked again gets a new row and ID,
-- so an answer to the old one never counts for the new one. Closed rows stay
-- as the record of who decided last.
--
-- Account IDs are those of the integration registry, not foreign keys: a
-- removed account's ID stays in history and is never reused. Metadata only,
-- no credential.
CREATE TABLE croffle.integration_choices (
    id text PRIMARY KEY CHECK (id ~ '^[0-9a-f]{32}$'),
    session_id bigint NOT NULL REFERENCES croffle.sessions (id),
    bot_id bigint NOT NULL REFERENCES croffle.bots (id),
    turn bigint NOT NULL REFERENCES croffle.events (cursor),
    -- The turn's device.
    requested_by bigint NOT NULL REFERENCES croffle.actors (id),
    app text NOT NULL,
    -- The account the bot tried to use.
    suggested text NOT NULL,
    -- Whether several accounts may be selected: only when the held call is
    -- known to be read-only.
    multiple boolean NOT NULL,
    -- NULL until answered, `{}` when denied, else each selected account's ID
    -- with its generation at the time.
    selected jsonb CHECK (jsonb_typeof(selected) = 'object'),
    decided_by bigint REFERENCES croffle.actors (id),
    decided_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    -- Set once the turn ended or the question was replaced.
    closed_at timestamptz,
    CHECK ((selected IS NULL) = (decided_by IS NULL)),
    CHECK ((decided_by IS NULL) = (decided_at IS NULL))
);

-- At most one open question per turn and app.
CREATE UNIQUE INDEX integration_choices_open
    ON croffle.integration_choices (turn, app) WHERE closed_at IS NULL;
