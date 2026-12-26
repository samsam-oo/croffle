-- No second copy of a note. An exact line fingerprint marks what automatic
-- learning wrote, not just a bullet somebody copied a real citation onto.
-- Only Dream patterns have scores. Never guess ownership of older notes.
CREATE TABLE croffle.dream_strength (
    bot_id bigint NOT NULL,
    document_id bigint NOT NULL,
    note_hash bytea NOT NULL CHECK (octet_length(note_hash) = 32),
    confidence double precision CHECK (confidence BETWEEN 0.7 AND 1),
    importance double precision CHECK (importance BETWEEN 0 AND 1),
    reinforcements integer NOT NULL DEFAULT 0 CHECK (reinforcements >= 0),
    last_confirmed_at timestamptz NOT NULL DEFAULT now(),
    last_recalled_at timestamptz,
    PRIMARY KEY (bot_id, document_id, note_hash),
    FOREIGN KEY (bot_id, document_id) REFERENCES croffle.documents (bot_id, id) ON DELETE CASCADE,
    CHECK ((confidence IS NULL) = (importance IS NULL))
);

CREATE FUNCTION croffle.dream_faded(s croffle.dream_strength) RETURNS boolean
LANGUAGE sql STABLE PARALLEL SAFE
RETURN s.confidence IS NOT NULL AND s.confidence < 0.85 AND s.importance < 0.5
    AND s.reinforcements = 0 AND s.last_recalled_at IS NULL
    AND s.last_confirmed_at <= now() - interval '90 days';

-- Forget ownership on *any* edit that removes or duplicates the line. A
-- later manual paste of the old text must not resurrect its age or scores.
CREATE FUNCTION croffle.forget_changed_notes() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM croffle.dream_strength
               WHERE bot_id = NEW.bot_id AND document_id = NEW.id) THEN
        DELETE FROM croffle.dream_strength
        WHERE bot_id = NEW.bot_id AND document_id = NEW.id AND note_hash NOT IN (
            SELECT sha256(convert_to(rtrim(line, E'\r'), 'UTF8'))
            FROM string_to_table(NEW.content, E'\n') AS lines(line)
            GROUP BY 1 HAVING count(*) = 1
        );
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER forget_changed_notes AFTER UPDATE OF content ON croffle.documents
FOR EACH ROW WHEN (OLD.content IS DISTINCT FROM NEW.content)
EXECUTE FUNCTION croffle.forget_changed_notes();
