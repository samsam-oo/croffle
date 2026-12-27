-- A requester who has left can no longer approve an offer or receive a
-- decision. Remove those open actions after indexing the final delivery;
-- old questions and already published answers stay in the transcript.
CREATE FUNCTION croffle.local_finish_requests() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    former text[];
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.timeline->'members' = NEW.timeline->'members' THEN
        RETURN NULL;
    END IF;
    SELECT array_agg(person->>'id') INTO former
    FROM jsonb_array_elements(NEW.timeline->'members') person WHERE person ? 'left_after';
    IF former IS NOT NULL THEN
        DELETE FROM croffle.people_requests
        WHERE room = NEW.id AND question->>'author' = ANY(former);
        DELETE FROM croffle.inbox_posts
        WHERE room = NEW.id AND kind IN ('offer', 'request')
          AND NEW.timeline->'messages'->pos->>'author' = ANY(former);
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER local_finish_requests AFTER INSERT OR UPDATE OF timeline ON croffle.people_rooms
    FOR EACH ROW WHEN (NEW.local_version IS NOT NULL) EXECUTE FUNCTION croffle.local_finish_requests();
