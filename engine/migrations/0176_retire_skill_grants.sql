-- ADR 0381: retiring a chosen recipient revokes just that grant. Shared
-- documents keep their owner identity and survive its retirement as before.
-- Keeping an empty chosen set is intentional: it must never mean 'all'.
CREATE FUNCTION croffle.retire_skill_grants() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE croffle.documents SET skill_bot_ids = array_remove(skill_bot_ids, NEW.id)
    WHERE skill_bot_ids @> ARRAY[NEW.id];
    RETURN NULL;
END
$$;
CREATE TRIGGER bot_retires_skill_grants
AFTER UPDATE OF deleted_at ON croffle.bot_records
FOR EACH ROW WHEN (OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL)
EXECUTE FUNCTION croffle.retire_skill_grants();
