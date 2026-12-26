# 0128 — The answering bot reads stored channel messages

- Status: proposed
- Date: 2026-12-23
- Deciders: project owner
- Owner direction, 2026-12-23 (summarized from Korean): only the current
  answering bot can automatically read/search locally retained messages for
  managed Discord and Slack connections, without a grant; no other bot gets
  this right, including bots allowed to send, react, or read platform history.
- Drafted for this change and not approved by the owner: the response field,
  removal of the stored and wire grant, and migration details.
- Amends [0076](0076-channel-connections-owned-by-one-bot.md) only for
  managed Discord and Slack `recent` access and the bot grant.
- Supersedes, in part:
  - [0115](0115-read-older-discord-and-slack-messages.md) item 5, only the
    `read` grant requirement for managed `recent`;
  - [0122](0122-older-messages-readable-in-new-connections.md), only the
    answering-bot `read` grant described there;
  - [0123](0123-paged-search-for-stored-channel-messages.md) item 1 and its
    permission statements, only the `read` grant requirement for managed
    `recent`.
- Amends [0125](0125-find-discord-and-slack-channels.md) item 2 only for
  which stored-message activity hints are available without `read`.
- These ADRs remain historical records; their texts are not rewritten beyond
  supersession notes.

## Context

Managed `recent` reads messages already retained by croffle, not messages
fetched from the platform. It has paging and search ([0123](0123-paged-search-for-stored-channel-messages.md)). Its `read` grant is separate
from `history`, which permits platform history lookups ([0115](0115-read-older-discord-and-slack-messages.md)). The owner wants the
current answering bot to use stored messages without configuring another
grant, while preventing any other bot from doing so.

## Decision

1. **The current answering bot may use managed `recent` without a grant.**
   For managed Slack and Discord connections, `recent` is available to the
   connection's current answering bot, and to no other bot. The engine's
   channel-connection response exposes an `answering` boolean for each AI
   bot: it is true only for that bot when it is the current answering bot of
   a managed Slack or Discord connection, false otherwise. Agent
   authorization for `recent` uses this status. This replaces `read` in
   stored and wire grants; it does not add the capability to Send, React, or
   platform `history` grants.
2. **The rule applies to existing and new connections.** There is no UI
   switch or opt-in grant for the answering bot. Migration `0073` removes
   `read` from stored grants; the wire grant no longer carries it. Other
   grant scopes and connection settings are unchanged.
3. **Ownership follows the current connection owner.** When the configured
   answering bot changes, the implicit right follows it. It does not transfer
   earlier stored messages to the new bot: the existing deletion behavior
   when changing the answering bot remains in force. Other bots, even those
   with Send, React, or platform `history`, cannot call `recent`.
4. **The existing `recent` contract stays.** It pages and searches eligible
   locally retained messages, marks results untrusted, and remains subject to
   channel access and restrictions, retention, and trimming. It does not
   fetch platform history. The legacy `/recent` helper, webhooks, and memory
   settings do not change.
5. **History-only channel discovery remains narrow.** A bot with platform
   `history` but no answering-bot status may receive activity hints only for
   retained croffle bot posts, as before; it does not gain `recent` access.

## Alternatives considered

- **Keep `read` and grant it only to the answering bot.** Not chosen: the
  owner asked for this access without a grant, and changing ownership must
  move the implicit right rather than leave a stored permission behind.
- **Allow every bot with any channel permission to read stored messages.**
  Not chosen: the owner explicitly limited access to the current answering
  bot, independently of Send, React, or platform-history access.
- **Change platform `history` or legacy `/recent`.** Not chosen: these are
  separate data sources and contracts.

## Consequences

- The answering bot can search and page over messages croffle still retains
  without a permission change. Other bots cannot use managed `recent` even
  when they can send, react, or read platform history.
- Removing the grant requires migration `0073`; API and tool authorization
  must use the current answering-bot status instead.
- More retained channel text can reach the answering bot's AI vendor on
  request. Existing retention, restrictions, trimming, and untrusted-data
  handling still apply. No platform fetch is introduced.
- No implementation or real-platform verification is claimed here.

## Open questions

- Whether this ADR is accepted. See
  [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
