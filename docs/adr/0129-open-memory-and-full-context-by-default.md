# 0129 — Open memory and full context by default for new Discord and Slack connections

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): app tools also for other bots and webhooks that get an answer.
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): which app actions an answer to a person has.
- Date: 2026-12-23
- Deciders: project owner
- Supersedes in part: [0097](0097-open-defaults-and-live-context-in-channels.md), its memory scope, no-tool answer boundary, and unchanged-existing-connections rule; [0089](0089-change-the-answering-bot-and-opt-in-memory-in-channels.md), its memory/profile scope defaults and unchanged-existing-connection rule. Other parts remain unchanged.
- Amended in part by: [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md) (proposed), only that `/manage` is unavailable: two MCP requests are possible for a bot with "Manage croffle".
- Superseded in part by: [0144](0144-discord-learning-without-account-linking.md) (proposed, owner-directed), only that a connection can be restricted to a confirmed owner: account linking is gone, and that choice became a list of people; and that changing the answering bot resets memory and profile. The text below is unchanged.

## Context

The defaults in [0097](0097-open-defaults-and-live-context-in-channels.md) and [0122](0122-older-messages-readable-in-new-connections.md) leave new connections' notes limited to a confirmed owner and omit some context. The owner wants new Discord and Slack connections open by default so users can close down access themselves. This is distinct from opening channel access: note visibility, context and action capabilities need clear disclosure. Migration 0074 applies the owner-directed one-time change to existing settings.

## Decision

New Discord and Slack connections use exactly these 12 base defaults:

```json
{"memory":true,"user_profile":true,"memory_scope":"all","memory_in_rooms":true,"context":40,"retention":2592000,"read_bots":true,"read_webhooks":true,"read_edits":true,"live_updates":true,"platform_history":true,"app_tools":true}
```

The context maximum is `MAX_CONTEXT`; retention is 30 days in seconds. No linked account is required for these defaults. A creation request that explicitly selects a restricted owner or selected-person memory scope without `memory_in_rooms` remains DM-only. User-provided false or zero values are preserved.

Migration `0074` applies these open values once to all existing managed Discord and Slack connection base rules and overrides; this is an automatic migration with no Apply button. It does not change connection enabled state, inbound access, grants, or answer triggers. Users can close settings after the migration, and those later opt-outs persist. Webhooks receive `app_tools:false`; missing legacy `app_tools` values deserialize as false.

For all allowed human users, including in DMs, channels, and threads, `app_tools:true` permits the answering bot to use its normal app tools, bounded by the bot's and node's grants and the bot's approval settings. Gated actions show a normal approval card in the paired app, without exposing the channel transcript. Channel turns use a fresh provider session and do not replay tools after the first non-lookup tool call; app-only `/ask` and `/manage` stay unavailable, and memory/profile opt-outs cannot be bypassed. Platform bots and webhooks get no app tools, and no additional access, scopes, grants, or permissions. Existing settings are replaced only for the 12 migrated fields; other saved settings, owner-switch reset behavior, edits and patch paths remain unchanged; sparse engine defaults stay closed.

## Alternatives considered

- Keep memory and profile limited to a confirmed owner and leave context options off: rejected because the owner asked for open defaults.
- Keep existing connections closed and require a deliberate opt-in: rejected because the owner directed a one-time migration of the 12 fields on all managed connection base rules and overrides.

## Consequences

Anyone allowed to get an answer may ask for information in the answering bot's MEMORY or shared USER profile, and channel answers are visible to everyone who can read that channel. Models may reveal details despite instructions. Full app tools let those humans ask the bot to act within its ordinary grants and approvals; prompt injection and misuse can cause costly or harmful actions. Reading bots, webhooks, edits, live updates, and up to 40 messages of platform history sends more third-party content to the AI vendor; storing channel content for up to 30 days increases exposure. Retention limits storage, not copies already sent to a vendor or answers already posted. Users should review notes, channel membership, grants, and approvals and narrow settings where appropriate. This remains a proposed design and has not been verified against real Discord or Slack.

## Open questions

None recorded.
