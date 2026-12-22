-- The typing indicator is on by default now, on Slack too
-- (engine/src/channels/policy.rs). Configurations are stored in full, so a
-- stored `false` is almost always the earlier default and not a choice;
-- on Slack it was the only value allowed. This turns it on once for every
-- Discord and Slack connection and every room with rules of its own. Turning
-- it off afterwards stays. Webhooks show no indicator and are left alone.
--
-- The new revision makes a settings page opened before this load the
-- connection again instead of saving the old value back.
UPDATE croffle.channel_connections
SET revision = revision + 1,
    updated_at = now(),
    config = jsonb_set(
        jsonb_set(config, '{rules,typing}', 'true'::jsonb, false),
        '{overrides}',
        coalesce(
            (
                SELECT jsonb_object_agg(
                    o.room, jsonb_set(o.rules, '{typing}', 'true'::jsonb, false)
                )
                FROM jsonb_each(config -> 'overrides') AS o (room, rules)
            ),
            '{}'::jsonb
        ),
        false
    )
WHERE provider IN ('discord', 'slack')
    AND (
        config @> '{"rules": {"typing": false}}'::jsonb
        OR jsonb_path_exists(config, '$.overrides.* ? (@.typing == false)')
    );
