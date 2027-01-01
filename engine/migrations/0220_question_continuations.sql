-- A remembered answer from before this migration has no reliable source chat.
ALTER TABLE croffle.asking_preferences
    ADD COLUMN session_id bigint,
    ADD FOREIGN KEY (workspace_id, session_id) REFERENCES croffle.session_records (workspace_id, id);

-- No expiry on a bot card means the answer can arrive after the turn.
-- Claim delivery in the same transaction as the new ai_started (or before
-- returning the answer to the original call). A claimed turn is never retried.
ALTER TABLE croffle.asking
    ADD COLUMN answer_cursor bigint,
    ADD COLUMN resume_turn bigint,
    ADD COLUMN prior_calls bytea NOT NULL DEFAULT '' CHECK (octet_length(prior_calls) % 32 = 0),
    ADD FOREIGN KEY (workspace_id, answer_cursor) REFERENCES croffle.event_records (workspace_id, cursor),
    ADD FOREIGN KEY (workspace_id, resume_turn) REFERENCES croffle.event_records (workspace_id, cursor),
    ADD CONSTRAINT asking_delivery CHECK (
        (answer_cursor IS NULL AND resume_turn IS NULL)
        OR (turn IS NOT NULL AND status = 'answered' AND answer_cursor IS NOT NULL)),
    DROP CONSTRAINT asking_cause,
    ADD CONSTRAINT asking_cause CHECK (CASE WHEN room IS NULL
        THEN num_nonnulls(turn, bot_id) = 2
            AND num_nonnulls(question, offer, confirmation, delivery) = 0
            AND (expires_at IS NOT NULL OR status <> 'expired')
        ELSE num_nonnulls(question, offer) = 2 AND num_nonnulls(turn, bot_id, expires_at, answers) = 0
            AND status <> 'expired'
            AND (confirmation IS NULL) = (delivery IS NULL)
            AND (delivery IS NULL OR status <> 'pending')
    END);
CREATE INDEX asking_ready ON croffle.asking (workspace_id, closed_at)
    WHERE answers IS NOT NULL AND expires_at IS NULL AND resume_turn IS NULL;
