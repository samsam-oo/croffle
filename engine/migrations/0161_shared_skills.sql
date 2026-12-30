-- Shared skills (docs/adr/0359, engine/src/ai/tools/skill.rs): a skill of
-- one bot that every bot of the account uses, bots made later included. It
-- stays the same row of croffle.documents, with its versions, sources and
-- activation; bot_id names the bot it came from. Deleting that bot keeps its
-- record (0123), so its shared skills go on working.
--
-- The constant default fills existing documents without rewriting the table.
ALTER TABLE croffle.documents
    ADD COLUMN shared boolean NOT NULL DEFAULT false,
    -- USER is shared in its own way (0029), and nothing but a skill may
    -- reach every bot.
    ADD CONSTRAINT documents_shared CHECK (
        NOT shared OR (bot_id IS NOT NULL AND metadata @> '{"kind": "skill"}')
    );

-- Bots tell shared skills apart by name. Two bots may each keep a skill of
-- one name, but only one of them can be everybody's.
CREATE UNIQUE INDEX documents_shared_title ON croffle.documents (lower(title))
    WHERE shared AND status <> 'archived';

-- NULL: a device enabled the skill in the app itself, which is its approval;
-- approved_by names that device.
ALTER TABLE croffle.skill_activations ALTER COLUMN approval_id DROP NOT NULL;

-- A shared skill can become the skill of another bot than it came from.
ALTER TABLE croffle.skill_activations
    DROP CONSTRAINT skill_activations_bot_id_document_id_fkey,
    ADD CONSTRAINT skill_activations_bot_id_document_id_fkey
        FOREIGN KEY (bot_id, document_id) REFERENCES croffle.documents (bot_id, id)
        ON UPDATE CASCADE ON DELETE CASCADE;
ALTER TABLE croffle.dream_strength
    DROP CONSTRAINT dream_strength_bot_id_document_id_fkey,
    ADD CONSTRAINT dream_strength_bot_id_document_id_fkey
        FOREIGN KEY (bot_id, document_id) REFERENCES croffle.documents (bot_id, id)
        ON UPDATE CASCADE ON DELETE CASCADE;
