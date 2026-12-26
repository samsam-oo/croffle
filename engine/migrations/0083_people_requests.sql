-- Private to the answering engine. Claim a question before running the model;
-- the exact response, and later the owner's decision, double as a durable
-- outbox. Only those two messages may be posted to the room. No timeline or
-- foreign engine can insert a proposal or record an owner decision here.
CREATE TABLE croffle.people_requests (
    room text NOT NULL REFERENCES croffle.people_rooms (id) ON DELETE CASCADE,
    question jsonb NOT NULL,
    question_id text GENERATED ALWAYS AS (question->>'id') STORED,
    revision bigint NOT NULL,
    started_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    response jsonb,
    draft text NOT NULL DEFAULT '' CHECK (octet_length(draft) <= 4096),
    rule text NOT NULL DEFAULT '' CHECK (octet_length(rule) <= 4096),
    -- Only a confirmation by the original requester opens the private inbox.
    confirmation text,
    decision jsonb,
    PRIMARY KEY (room, question_id),
    UNIQUE (room, confirmation),
    CHECK (question->>'kind' = 'message'),
    CHECK (response->>'reply_to' = question_id),
    CHECK (confirmation IS NULL OR (response IS NOT NULL AND response->>'kind' = 'offer')),
    CHECK (decision IS NULL OR (confirmation IS NOT NULL AND decision->>'reply_to' = confirmation))
);
