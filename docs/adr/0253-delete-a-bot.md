# 0253 — Delete a bot

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (deletion requested; scope and retention proposed)
- Extends [0186](0186-explicit-bot-creation.md) and
  [0047](0047-chat-explorer-and-group-chats.md).

## Context

Archiving hides a chat but leaves its bot available. A workspace already
supports having no bots. Private group chats have a fixed roster, while
[rooms with friends](0208-bots-for-this-chat-only.md) have history shared
with other people.

## Decision

1. Confirm deletion by name in the bot's General settings. Require an active
   paired device in that workspace. Refuse while affected work, approvals or
   learning claims are pending, or a channel still uses this answering bot.
2. Retire the bot and every private chat containing it, even an archived
   chat or a group it did not lead. Do not replace the last bot. Preserve
   other bots, unrelated chats, USER and other workspaces.
3. Cancel affected schedules and open handoffs. Revoke connected app access
   and Friends shares. Close affected active rooms as for revocation, keeping
   their history. Never erase conversations from other people's accounts.
4. Keep historical records behind active bot and session views. No restore
   operation. Refresh paired clients through bot profile and chat tree events.

## Alternatives considered

Removing only the bot from a private group would change who can answer in
an existing conversation. Cascading physical deletion could destroy shared
history and references needed for audit.

## Consequences

This is not data erasure. Already delivered data and actions cannot be
recalled. Upgrade every engine instance before deleting bots. Remote room
closure may lag. When sharing and workspace data live in separate databases,
sharing can end even if the final workspace change fails. See the
[device API and limits](../security.md#deleting-a-bot).

## Open questions

None yet.
