# 0186 — Explicit bot creation

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: do not create a default bot automatically.
- Supersedes [0016](0016-m2-core-pairing-events-chat-approvals.md) item 2
  only where it creates a default bot and session. Amends the destination
  of environment-linked messages in [0019](0019-m5-channels-hosted-push-and-telemetry.md),
  [0023](0023-agent-channel-tools.md) and [0047](0047-chat-explorer-and-group-chats.md).

## Context

Opening an account's bot list, chat tree or live connection could create a
bot named `croffle` and its primary chat. People can use [Friends](../../README.md#friends-on-this-engine)
without a bot. Older installations may already have conversations with
that bot, and rooms linked through environment variables used its chat.

## Decision

The following implementation details are proposed, not owner-approved:

1. Start fresh owner and member workspaces without bots or private chats.
   Signup, pairing, `GET /api/bots`, `GET /api/chat/tree` and opening or
   reconnecting `/ws` create neither. A fresh bot list is `[]`; the
   fresh tree has empty `folders`, `chats` and `order` lists.
2. Keep explicit creation: `POST /api/bots` with a name and optional
   [AI choice](0092-default-model-in-settings-and-for-a-new-bot.md)
   creates the bot and its primary chat and returns `201` with `session_id`.
   Do not mark the first bot as a default. Keep existing bots, including
   those marked `is_default`, their sessions and history intact.
3. For Slack, Discord and Telegram rooms linked by environment variables,
   wait for a bot in the original workspace. Use the primary chat of an
   existing default bot if present, otherwise the primary chat of the
   oldest bot there. Do not infer a default from a name. [Connections in
   Settings](../channels.md) keep their explicit bot assignments.

## Alternatives considered

- Creating the bot only when a linked room needs it would still create a
  bot without a request.
- Removing earlier default bots would discard existing conversations.

## Consequences

The app and API clients must handle an empty workspace. People can
message friends immediately or choose **Create a bot** to start a private
draft. An operator using environment-linked rooms on a fresh installation
must create a bot before intake can begin. No data migration is needed.

## Open questions

None yet.
