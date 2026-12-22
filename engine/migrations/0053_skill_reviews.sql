-- Skill learning (engine/src/documents/idle/learning.rs), off unless
-- CROFFLE_SKILL_REVIEW=1: after enough successful tool steps in a direct
-- chat, a separate one-shot model run may draft a disabled skill. The event
-- log is the durable queue; croffle.skill_reviews holds each chat's position.
-- Metadata only: no chat text, no tool text.
--
-- The one row of croffle.skill_learning exists while skill learning is on:
-- the newest event of the whole log when an engine first started with it on.
-- Every chat, also one made later, starts there, so that nothing said
-- before is ever sent and no turn after it is missed. An engine started
-- with skill learning off empties both tables.
CREATE TABLE croffle.skill_learning (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    since bigint NOT NULL CHECK (since >= 0)
);

CREATE TABLE croffle.skill_reviews (
    session_id bigint PRIMARY KEY REFERENCES croffle.sessions (id),
    -- Last `assistant` event whose turn was reviewed or dropped.
    cursor bigint NOT NULL CHECK (cursor >= 0),
    -- Last `assistant` event whose turn was counted, and the successful tool
    -- steps counted between `cursor` and it.
    seen bigint NOT NULL,
    steps bigint NOT NULL DEFAULT 0 CHECK (steps >= 0),
    -- Attempts at the pending batch that were or may have been charged, the
    -- running one included, so that restarts cannot repeat it without end.
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    retry_at timestamptz,
    -- Engine instance reviewing the chat, until the claim expires; tokens
    -- come from croffle.idle_claims.
    claim bigint,
    claim_expires timestamptz,
    reviewed_at timestamptz,
    CHECK (seen >= cursor),
    CHECK ((claim IS NULL) = (claim_expires IS NULL))
);
