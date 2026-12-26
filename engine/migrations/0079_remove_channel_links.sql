-- Channel accounts are no longer linked to the user: who is speaking is for
-- the AI to judge. The memory scope `owner`, which meant the linked account,
-- goes with the links.
--
-- Rules with that scope, of a connection or of one room, now name the
-- account in `memory_users` under the scope `selected`. Without a linked
-- account the list is empty, as `owner` admitted nobody then. Users left in
-- it from before had no effect under `owner` and are dropped, so nothing
-- private opens to anyone new. Every other setting stays.
--
-- The new revision makes a settings page opened before this load the
-- connection again instead of saving the old scope back.
WITH scoped AS (
    SELECT connection.id,
           connection.config,
           jsonb_build_object(
               'memory_scope', 'selected',
               'memory_users',
               CASE
                   WHEN link.user_id IS NULL THEN '[]'::jsonb
                   ELSE jsonb_build_array(link.user_id)
               END
           ) AS selected
    FROM croffle.channel_connections AS connection
    LEFT JOIN croffle.channel_links AS link ON link.connection_id = connection.id
), updated AS (
    SELECT id,
           config
           || CASE
                  WHEN config -> 'rules' ->> 'memory_scope' = 'owner' THEN
                      jsonb_build_object('rules', (config -> 'rules') || selected)
                  ELSE '{}'::jsonb
              END
           || CASE
                  WHEN jsonb_typeof(config -> 'overrides') = 'object' THEN
                      jsonb_build_object('overrides', COALESCE((
                          SELECT jsonb_object_agg(
                              entries.room,
                              CASE
                                  WHEN entries.rules ->> 'memory_scope' = 'owner'
                                      THEN entries.rules || selected
                                  ELSE entries.rules
                              END
                          )
                          FROM jsonb_each(config -> 'overrides') AS entries (room, rules)
                      ), '{}'::jsonb))
                  ELSE '{}'::jsonb
              END AS config
    FROM scoped
)
UPDATE croffle.channel_connections AS connection
SET config = updated.config,
    revision = connection.revision + 1,
    updated_at = now()
FROM updated
WHERE connection.id = updated.id
  AND connection.config IS DISTINCT FROM updated.config;

DROP TABLE croffle.channel_link_challenges;
DROP TABLE croffle.channel_links;
