-- ADR 0381: the existing bot_id remains the document owner. Existing false
-- booleans stay owner-only, true stays all (including future bots). Chosen
-- recipients use shared=false plus a non-NULL closed set, possibly empty:
-- an older engine sees at most the owner, never all bots.
ALTER TABLE croffle.documents ADD COLUMN skill_bot_ids bigint[];
ALTER TABLE croffle.documents ADD CONSTRAINT documents_skill_bot_ids CHECK (
    skill_bot_ids IS NULL OR (NOT shared AND bot_id IS NOT NULL
        AND metadata @> '{"kind":"skill"}'::jsonb
        AND (array_ndims(skill_bot_ids) = 1 OR skill_bot_ids = '{}'::bigint[])
        AND cardinality(skill_bot_ids) <= 256)
);
DROP INDEX croffle.documents_shared_title;
CREATE UNIQUE INDEX documents_shared_title ON croffle.documents (lower(title))
    WHERE (shared OR skill_bot_ids IS NOT NULL) AND status <> 'archived';

-- One predicate for reads, mutations, prompt indexes and Skill Learning.
-- Invoker rights: workspace isolation and future RLS remain in force.
CREATE FUNCTION croffle.document_reachable(d croffle.documents, bot bigint)
RETURNS boolean LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN d.bot_id = bot OR d.shared OR bot = ANY(d.skill_bot_ids);

-- Arrays avoid a second owner/grant table. Validate against the active roster,
-- not bot_records. The CHECK rejects an old engine's promote of a chosen skill:
-- it cannot silently replace the grants with all-bots access.
CREATE FUNCTION croffle.validate_skill_bots() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    found_bots integer;
BEGIN
    IF NEW.skill_bot_ids IS NOT NULL THEN
        PERFORM id FROM croffle.bots WHERE id = ANY(NEW.skill_bot_ids) ORDER BY id FOR SHARE;
        GET DIAGNOSTICS found_bots = ROW_COUNT;
        IF found_bots <> cardinality(NEW.skill_bot_ids) THEN
            RAISE EXCEPTION 'skill recipients must be distinct existing workspace bots' USING ERRCODE = '23514';
        END IF;
        SELECT COALESCE(array_agg(id ORDER BY id), '{}'::bigint[]) INTO NEW.skill_bot_ids
        FROM unnest(NEW.skill_bot_ids) id;
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER documents_skill_bots
BEFORE INSERT OR UPDATE OF shared, skill_bot_ids ON croffle.documents
FOR EACH ROW EXECUTE FUNCTION croffle.validate_skill_bots();

-- An old engine would approve/enable a selected row as if it belonged to one
-- bot. New bind() explicitly acknowledges scope in its transaction; old
-- writers cannot activate such a version for a larger audience accidentally.
CREATE FUNCTION croffle.skill_activation_scope() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM croffle.documents d WHERE d.id = NEW.document_id
               AND d.skill_bot_ids IS NOT NULL)
       AND current_setting('croffle.skill_scope_aware', true) IS DISTINCT FROM 'on'
    THEN
        RAISE EXCEPTION 'selected skills require scope-aware activation' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER skill_activation_scope
BEFORE INSERT OR UPDATE ON croffle.skill_activations
FOR EACH ROW EXECUTE FUNCTION croffle.skill_activation_scope();
