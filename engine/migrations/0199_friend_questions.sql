-- Asking a friend's bot (engine/src/people/questions.rs): the question goes
-- to a private chat with that bot, and its answer comes back once, as a turn of
-- the chat that asked (engine/src/chat/handoff.rs). When the bot offers to ask
-- its owner, the engine itself asks the asker (engine/src/ai/tools/asking.rs).
SELECT set_config('croffle.workspace', 'primary', true);

-- A third mode for a question to a friend's bot, without jobs:
-- room and question: the chat with that bot and the ID of the post.
-- ready_at: when the wait was over. answer is the ID of the post that ended it,
-- none when the chat closed first.
ALTER TABLE croffle.handoffs
    ADD COLUMN room text CHECK (room ~ '^[0-9a-f]{32}$'),
    ADD COLUMN question text CHECK (question ~ '^[0-9a-f]{32}$'),
    ADD COLUMN answer text CHECK (answer ~ '^[0-9a-f]{32}$'),
    ADD COLUMN ready_at timestamptz,
    DROP CONSTRAINT handoffs_mode_check,
    ADD CONSTRAINT handoffs_mode_check CHECK (mode IN ('send', 'delegate', 'friend')),
    DROP CONSTRAINT handoffs_check,
    ADD CONSTRAINT handoffs_check
        CHECK (report_turn IS NULL OR (mode <> 'send' AND state = 'done')),
    DROP CONSTRAINT handoffs_cut,
    ADD CONSTRAINT handoffs_cut CHECK (cut_turn IS NULL OR mode <> 'send'),
    ADD CONSTRAINT handoffs_friend CHECK (
        (room IS NOT NULL) = (mode = 'friend')
        AND (question IS NOT NULL) = (mode = 'friend')
        AND (ready_at IS NULL OR mode = 'friend')
        AND (answer IS NULL OR ready_at IS NOT NULL)
    );
CREATE UNIQUE INDEX handoffs_question ON croffle.handoffs (workspace_id, room, question)
    WHERE mode = 'friend';
-- What a turn that passes on a friend's words started may change no memory.
CREATE INDEX handoffs_friend_result ON croffle.handoffs (report_turn)
    WHERE mode = 'friend' AND report_turn IS NOT NULL;
CREATE INDEX handoffs_friend_cut ON croffle.handoffs (cut_turn)
    WHERE mode = 'friend' AND cut_turn IS NOT NULL;

-- A card of the engine belongs to an offer in a room, made to a question,
-- instead of a turn. It has no bot and no deadline.
-- confirmation: the ID of the post that says the answer to the friend's
-- server, chosen before it is sent, so that every repeat is the same one.
-- delivery: how far that is: 'sending' until the room has it, then 'sent', and
-- 'decided' once the friend has answered.
ALTER TABLE croffle.asking
    ALTER COLUMN bot_id DROP NOT NULL,
    ALTER COLUMN turn DROP NOT NULL,
    ALTER COLUMN expires_at DROP NOT NULL,
    ADD COLUMN room text CHECK (room ~ '^[0-9a-f]{32}$'),
    ADD COLUMN question text CHECK (question ~ '^[0-9a-f]{32}$'),
    ADD COLUMN offer text CHECK (offer ~ '^[0-9a-f]{32}$'),
    ADD COLUMN confirmation text CHECK (confirmation ~ '^[0-9a-f]{32}$'),
    ADD COLUMN delivery text CHECK (delivery IN ('sending', 'sent', 'decided')),
    ADD CONSTRAINT asking_cause CHECK (CASE WHEN room IS NULL
        THEN num_nonnulls(turn, bot_id, expires_at) = 3
            AND num_nonnulls(question, offer, confirmation, delivery) = 0
        ELSE num_nonnulls(question, offer) = 2 AND num_nonnulls(turn, bot_id, expires_at, answers) = 0
            AND status <> 'expired'
            AND (confirmation IS NULL) = (delivery IS NULL)
            AND (delivery IS NULL OR status <> 'pending')
    END);
CREATE UNIQUE INDEX asking_offer ON croffle.asking (workspace_id, room, offer)
    WHERE room IS NOT NULL;
CREATE INDEX asking_undelivered ON croffle.asking (created_at) WHERE delivery = 'sending';
CREATE INDEX asking_offered ON croffle.asking (created_at)
    WHERE status = 'pending' AND room IS NOT NULL;

-- Up to which version the offers and answers of a room were looked at: -1 for
-- not yet, and 0 for a room from before this, whose open offers keep their two
-- buttons. The constant default marks those of every workspace.
ALTER TABLE croffle.people_rooms ADD COLUMN offers_seen integer NOT NULL DEFAULT 0;
ALTER TABLE croffle.people_rooms ALTER COLUMN offers_seen SET DEFAULT -1;

-- What the asker's list calls a private chat with a friend's bot, of which
-- there can be several: its first question, unless somebody gave it a name.
-- Only their own copy uses it.
CREATE FUNCTION croffle.asked_title(timeline jsonb) RETURNS text
LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN coalesce(
    CASE WHEN timeline @> '{"direct": true}'
            AND NOT timeline @> '{"messages": [{"kind": "note"}]}'
        THEN nullif(btrim(left(regexp_replace(
            timeline->'messages'->0->>'text', '\s+', ' ', 'g'), 80)), '') END,
    timeline->>'title');
GRANT EXECUTE ON FUNCTION croffle.asked_title(jsonb) TO croffle_runtime;
