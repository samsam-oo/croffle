-- Keep only a fingerprint for a device's decision, not another copy of
-- the suggestion. Dismissals survive future reviews and learning toggles.
CREATE FUNCTION croffle.dream_idea_key(idea text) RETURNS bytea
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT sha256(convert_to(lower(btrim(regexp_replace(idea, '[[:space:]]+', ' ', 'g'))), 'UTF8'))
$$;

CREATE TABLE croffle.dream_idea_choices (
    bot_id bigint NOT NULL REFERENCES croffle.bots (id) ON DELETE CASCADE,
    idea_key bytea NOT NULL,
    -- NULL means dismissed for good.
    hidden_until timestamptz,
    PRIMARY KEY (bot_id, idea_key)
);

-- GET and the paired device's atomic check-and-consume must agree about
-- which suggestions are actionable. Keep the first spelling and order.
CREATE VIEW croffle.current_dream_ideas AS
SELECT r.bot_id, array_agg(i.idea ORDER BY i.position) AS ideas,
       floor(extract(epoch FROM r.ideas_until) * 1000)::bigint AS expires_at_ms
FROM croffle.dream_reviews r
CROSS JOIN LATERAL (
    SELECT DISTINCT ON (croffle.dream_idea_key(u.idea)) u.idea, u.position
    FROM unnest(r.ideas) WITH ORDINALITY AS u(idea, position)
    WHERE NOT EXISTS (
        SELECT 1 FROM croffle.dream_idea_choices c
        WHERE c.bot_id = r.bot_id AND c.idea_key = croffle.dream_idea_key(u.idea)
          AND (c.hidden_until IS NULL OR c.hidden_until > statement_timestamp())
    )
    ORDER BY croffle.dream_idea_key(u.idea), u.position
) i
WHERE date_trunc('milliseconds', r.ideas_until) > statement_timestamp()
GROUP BY r.bot_id;
