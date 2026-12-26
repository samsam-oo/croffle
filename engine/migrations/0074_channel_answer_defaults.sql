-- Existing Discord and Slack connections now answer with the full context,
-- memory, history, and app-tool defaults. This is a one-time migration: unlike
-- defaults applied to newly saved connections, it intentionally overrides
-- every stored rule and room override, including disabled connections. The
-- revision invalidates settings work prepared against the old configuration.
-- Other connection settings (including grants, triggers, and bot behavior) are
-- left unchanged; webhooks and other providers are not affected.
WITH defaults AS (
    SELECT '{"memory": true, "user_profile": true, "memory_scope": "all", "memory_in_rooms": true, "app_tools": true, "context": 40, "retention": 2592000, "read_bots": true, "read_webhooks": true, "read_edits": true, "live_updates": true, "platform_history": true}'::jsonb AS rules
), updated AS (
    SELECT connection.id,
           jsonb_set(
               jsonb_set(
                   connection.config,
                   '{rules}',
                   COALESCE(connection.config->'rules', '{}'::jsonb) || defaults.rules,
                   true
               ),
               '{overrides}',
               CASE
                   WHEN jsonb_typeof(connection.config->'overrides') = 'object' THEN
                       COALESCE((
                           SELECT jsonb_object_agg(room, override || defaults.rules)
                           FROM jsonb_each(connection.config->'overrides') AS entries(room, override)
                       ), '{}'::jsonb)
                   ELSE COALESCE(connection.config->'overrides', '{}'::jsonb)
               END,
               false
           ) AS config
    FROM croffle.channel_connections AS connection
    CROSS JOIN defaults
    WHERE connection.provider IN ('discord', 'slack')
)
UPDATE croffle.channel_connections AS connection
SET config = updated.config,
    revision = connection.revision + 1,
    updated_at = now()
FROM updated
WHERE connection.id = updated.id
  AND connection.config IS DISTINCT FROM updated.config;
