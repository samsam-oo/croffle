-- Resumed and nested bot work (engine/src/chat/handoff.rs).
--
-- Restart: a job or report whose turn the restart of an engine cut
-- (`ai_failed` with `interrupted`) starts once more. `cut_turn` keeps the
-- cut turn, whose events stay in the log, and its presence spends that one
-- extra start.
--
-- Nesting: the turn that carries out a `delegate` job may delegate again. Its
-- handoff names that job as `parent_job` and the first handoff of the tree
-- as `root_id`; a root has neither. A job whose turn ended while it has
-- open handoffs of its own is `waiting`, with `ended` naming the end of that
-- turn. The turn that reports on them becomes the job's `turn`, and its
-- reply the job's result. Every handoff of a tree has the root's sponsor
-- (`device_id`). The row of the root is the lock of its whole tree.
ALTER TABLE croffle.handoffs
    ADD COLUMN root_id bigint REFERENCES croffle.handoffs (id) ON DELETE CASCADE,
    ADD COLUMN parent_job bigint REFERENCES croffle.handoff_jobs (id) ON DELETE CASCADE,
    -- Level in the tree, 1 for its root.
    ADD COLUMN depth smallint NOT NULL DEFAULT 1 CHECK (depth BETWEEN 1 AND 4),
    -- The report turn that a restart cut.
    ADD COLUMN cut_turn bigint REFERENCES croffle.events (cursor),
    ADD CONSTRAINT handoffs_tree CHECK (
        (root_id IS NULL) = (depth = 1) AND (parent_job IS NULL) = (depth = 1)
        AND (depth = 1 OR mode = 'delegate')),
    ADD CONSTRAINT handoffs_cut CHECK (cut_turn IS NULL OR mode = 'delegate');

ALTER TABLE croffle.handoff_jobs
    -- The job's turn that a restart cut.
    ADD COLUMN cut_turn bigint REFERENCES croffle.events (cursor),
    DROP CONSTRAINT handoff_jobs_state_check,
    DROP CONSTRAINT handoff_jobs_check1,
    DROP CONSTRAINT handoff_jobs_check2,
    ADD CONSTRAINT handoff_jobs_state_check
        CHECK (state IN ('pending', 'running', 'waiting', 'done', 'failed', 'cancelled')),
    ADD CONSTRAINT handoff_jobs_open
        CHECK ((state IN ('pending', 'running', 'waiting')) = (ended_at IS NULL)),
    ADD CONSTRAINT handoff_jobs_ended
        CHECK ((ended IS NOT NULL) = (state IN ('waiting', 'done', 'failed')
            OR (state = 'cancelled' AND turn IS NOT NULL)));

CREATE INDEX handoffs_root ON croffle.handoffs (root_id) WHERE root_id IS NOT NULL;
CREATE INDEX handoffs_parent ON croffle.handoffs (parent_job) WHERE parent_job IS NOT NULL;
CREATE INDEX handoff_jobs_waiting ON croffle.handoff_jobs (id) WHERE state = 'waiting';

-- The end of a job and the end of its `send` are recorded together from now
-- on; close a `send` that an older engine left between the two.
UPDATE croffle.handoffs h SET state = 'done'
WHERE h.state = 'open' AND h.mode = 'send' AND NOT EXISTS (
    SELECT 1 FROM croffle.handoff_jobs j
    WHERE j.handoff_id = h.id AND j.state IN ('pending', 'running'));

-- Whether `turn` reports on work that a job of another bot handed on: such
-- a turn carries out that job and does not report to a person, although
-- its cause is a `report` event like that of a root's report.
CREATE INDEX handoffs_nested_report ON croffle.handoffs (report_turn)
    WHERE parent_job IS NOT NULL AND report_turn IS NOT NULL;
CREATE INDEX handoffs_nested_cut ON croffle.handoffs (cut_turn)
    WHERE parent_job IS NOT NULL AND cut_turn IS NOT NULL;
CREATE FUNCTION croffle.nested_report(turn bigint) RETURNS boolean
LANGUAGE sql STABLE PARALLEL SAFE
AS $$
    SELECT EXISTS (SELECT 1 FROM croffle.handoffs h
                   WHERE h.report_turn = $1 AND h.parent_job IS NOT NULL)
        OR EXISTS (SELECT 1 FROM croffle.handoffs h
                   WHERE h.cut_turn = $1 AND h.parent_job IS NOT NULL)
$$;
