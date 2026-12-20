-- Approved skills (engine/src/ai/tools/skill.rs). A skill is a bot document
-- whose metadata holds {"kind": "skill"}; anyone who may write the bot's
-- documents may draft one. It is active only while a row here binds the
-- exact version a device approved and the document still has that version:
-- every change of a document raises its version, so an edit by any path
-- deactivates the skill until a device approves the new version. Only the
-- engine writes this table, after the approval, in a transaction that
-- rechecks the version, the turn, and the devices.

CREATE TABLE croffle.skill_activations (
    bot_id bigint NOT NULL,
    document_id bigint NOT NULL,
    -- The approved version of the document.
    version bigint NOT NULL CHECK (version >= 1),
    -- The approval that showed this version's title, summary, and body.
    approval_id bigint NOT NULL UNIQUE REFERENCES croffle.approvals (id),
    approved_by bigint NOT NULL REFERENCES croffle.devices (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (bot_id, document_id),
    FOREIGN KEY (bot_id, document_id) REFERENCES croffle.documents (bot_id, id) ON DELETE CASCADE
);
