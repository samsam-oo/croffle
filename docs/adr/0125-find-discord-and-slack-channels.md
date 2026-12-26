# 0125 — Find Discord and Slack channels before reading messages

- Status: proposed
- Date: 2026-12-23
- Deciders: project owner
- Reported by the user: asked in the app to find a question and the bot's
  answer, the bot could not say which channels existed and asked for a
  channel ID or a message link. The design below is not owner-approved.
- Amends [0076](0076-channel-connections-owned-by-one-bot.md) item 7
  (`channels`) and [0115](0115-read-older-discord-and-slack-messages.md)
  items 5 and 6 (finding a channel and a thread from the app).
- Amended by [0128](0128-answering-bot-reads-stored-channel-messages.md)
  (proposed), item 5: history-only bots still receive hints for retained
  croffle bot posts, but `recent` itself is available only to the answering
  bot, without a `read` grant.

## Context

With **All channels** on, `channels` listed only channels with rules of
their own. That list could be empty even with a working connection. The
answering bot can search stored messages without a grant
([0128](0128-answering-bot-reads-stored-channel-messages.md)). Both platform
history and [stored search](0123-paged-search-for-stored-channel-messages.md)
need a channel ID. And the answer to a question can be in a thread, not
among the next messages in the channel.

## Decision

1. In the app, use `channels` of `/discord` or `/slack` before asking the
   user for an ID. Keep the configured channels and **All channels** policy
   for any grant. These describe what croffle allows, not where the platform
   bot still has access.
2. With answering-bot status or platform `history`, also return up to 20
   distinct allowed channel IDs per connection from the latest eligible
   activity still kept. Without answering-bot status, count only croffle bot
   posts. No messages, people, direct conversations, or thread IDs come from
   these hints.
3. With **Read history**, ask the platform for up to 30 channels per page,
   only for one connection at a time. If several qualify, ask the agent to
   pick one by `connection_id`. Check Discord's channel permissions and use
   Slack's [bot memberships](https://docs.slack.dev/reference/methods/users.conversations).
   Apply the connection's access rules and merge by connection and channel.
   Channel and Discord server names are untrusted data.
4. Continue with `next_cursor` even after an empty page. If the platform
   cannot list channels, mark the result incomplete and keep the allowed
   local choices with a fault code. An invalid cursor or a changed or
   revoked connection fails the request instead.
5. Read likely channels under the existing grants. A visible parent message
   from platform history can name a thread to read separately. No private
   Discord thread or direct message is available this way. Isolated answers
   to outside messages gain neither discovery nor a choice of thread.

## Alternatives considered

- **Only channels seen locally.** Misses a quiet channel and one whose
  messages predate the connection.
- **Search all channels at once.** Reads unrelated conversations and can
  exhaust platform rate limits before the relevant channel is reached.

## Consequences

- The user can ask by topic, time, or channel name. The list can be
  incomplete, and a name need not be unique. The AI vendor can learn names
  and where a bot was active, even before any messages are read.
- Slack needs `channels:read` for public channel names and `groups:read`
  for private ones. Reinstall the app after adding scopes. These do not
  replace the history scopes. See [setup and limits](../channels.md#slack).
- No new grant, migration, UI, or change to rooms linked through the
  environment. Not verified against real Discord or Slack.

## Open questions

- Whether this ADR is accepted. See
  [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
