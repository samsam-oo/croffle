-- Give even a two-syllable Korean word a searchable trigram at the
-- start of a token. Keep one character per separator so the position
-- also locates the match in the original, unmodified message.
CREATE FUNCTION croffle.import_words(body text) RETURNS text
LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
RETURN ' ' || lower(regexp_replace(body, '[[:space:][:punct:]]', ' ', 'g'));

-- No copy of the transcripts and no indexing of ordinary live traffic.
CREATE INDEX events_import_trgm ON croffle.events
    USING gin (croffle.import_words(text) gin_trgm_ops)
    WHERE kind IN ('import_user', 'import_assistant', 'import_user_part', 'import_assistant_part');
