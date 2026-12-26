-- Reading retained messages is implicit only for the answering bot, not a
-- grant. Preserve all other grants in their original array order.
UPDATE croffle.channel_connections AS connection
SET config = jsonb_set(
    connection.config,
    '{grants}',
    COALESCE(
        (
            SELECT jsonb_agg(entry - 'read' ORDER BY item.ordinality)
            FROM jsonb_array_elements(connection.config->'grants')
                WITH ORDINALITY AS item(entry, ordinality)
            WHERE NOT (
                entry->'read' = 'true'::jsonb
                AND entry->'send' IS DISTINCT FROM 'true'::jsonb
                AND entry->'react' IS DISTINCT FROM 'true'::jsonb
                AND entry->'history' IS DISTINCT FROM 'true'::jsonb
            )
        ),
        '[]'::jsonb
    ),
    false
)
WHERE jsonb_typeof(connection.config->'grants') = 'array'
  AND EXISTS (
      SELECT 1
      FROM jsonb_array_elements(connection.config->'grants') AS item(entry)
      WHERE entry ? 'read'
  );
