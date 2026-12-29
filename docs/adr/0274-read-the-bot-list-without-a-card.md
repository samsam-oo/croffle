# 0274 — Read the bot list without a card

- Status: proposed
- 2026-12-29: open question answered by
  [0323](0323-lookups-without-a-card-on-auto.md) (proposed): with every
  category on Auto, the other lookups run at once too, in the app. Below that
  mode they ask as described here. The text below is unchanged.
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 (summarized from Korean): with "Manage croffle"
  on, reading the bot list should just work instead of asking.
- Drafted, not approved individually: that it also holds with every approval
  on Manual, and that other lookups stay as they are.
- Amends [0104](0104-the-ai-manages-croffle-itself.md) item 3 and
  [0118](0118-permission-to-manage-croffle-per-bot.md) item 1, only for
  `bots`.

## Context

A bot that changes croffle first looks up bot IDs, its own included, with
`/manage {"op":"bots"}`. That lookup waited for a card even with "Manage
croffle" on and every approval on Auto. The same bot can already list the
other bots with `/bots` without asking.

## Decision

`/manage` `bots` runs at once for a bot with "Manage croffle". No approval
category changes that, "MCP setup" included. It answers what the app's own bot
list shows: each bot's ID, name, and main chat ID.

Everything else about the permission holds. Without it the request is
`forbidden`, and it counts only in an answer to the user's own message in the
app, not in Discord or Slack, connected apps, schedules, or work from another
bot. The log keeps `/manage bots` and `ok` or a fault code.

## Alternatives considered

- **Cover it with "MCP setup" on Auto.** Not chosen: the list has nothing to
  do with MCP, and the owner named "Manage croffle" as the condition.
- **Skip the card for every lookup.** Not chosen without the owner's word:
  others show device names, channel members, or messages of other chats.

## Consequences

- Fewer cards before a change. The change itself still asks as before.
- Bot names and IDs reach the AI provider without a card. Turning "Manage
  croffle" off stops that for `/manage`.

## Open questions

- Whether other lookups, such as `nodes`, `devices`, `chats`, `ai`, or
  `channels`, should run at once too.
