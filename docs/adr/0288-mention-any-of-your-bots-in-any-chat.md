# 0288 — Mention any of your bots in any private chat

- Status: proposed
- Superseded in part by [0377](0377-mentions-anywhere-and-multiline-answers.md)
  (proposed, owner clarification 2026-12-31): one-to-one mentions are references
  only, never guest calls, with the own bot and model choice kept. In private
  groups user-prose mentions work at any position. Historical text below,
  including the former direct-chat guest behavior, is unchanged.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 5, a guest may do everything but create schedules, and item
  8, a connected app's message can name bots.
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 (summarized from Korean): even where a bot
  can't be called in by another bot, it would be good to mention other bots in
  a chat they are not part of, and in one-to-one chats too.
- Drafted, not approved individually: everything else below.
- Amends, in part (their texts are not rewritten):
  - [0047](0047-chat-explorer-and-group-chats.md) and
    [0064](0064-several-group-members-answering-at-once.md) item 1: a leading
    mention may also name a bot that is not a member;
  - [0063](0063-group-chat-bots-with-direct-chat-tools.md): a guest has fewer
    tools than a member (item 5).
- Unchanged: `/room call` still reaches members only, and `/bots` still
  reaches a bot in its own chat. Shared rooms and private Ask chats with
  friends keep their own rules ([0209](0209-mention-bots-in-shared-chats.md)).

## Context

In a one-to-one chat a leading `@` was plain text. In a group it reached
members only. Asking another bot about what is on screen meant starting a new
group and explaining it again, or a `/bots` handoff whose answer goes
elsewhere.

## Decision

A **guest** is a bot of the same account that a message names in a chat it is
not part of. It answers that message there and doesn't join the chat.

1. **Addressing.** Leading mentions (`@Name`, `@#<bot ID>`) may name any bot
   of the account, in one-to-one chats and in private groups. The longest
   matching name wins. Between equal names a bot of the chat wins; otherwise
   the mention names nobody. `@all` still means the members of a group.
2. **One-to-one chats never refuse an `@`.** The leading mentions end at the
   first `@` that names no bot; from there on it is message text. `@all` is
   text there as well. A message that names nobody goes to the chat's own bot
   unchanged. In a group an unknown leading mention is still refused.
3. **Who answers.** Exactly the bots named, at the same time, each once. The
   chat's own bot answers only when named too, and then comes first. Each
   guest uses its own saved model, so such a message takes no model choice.
   The next message without a mention goes to the chat's own bot or lead.
4. **What a guest sees.** The same as a group member: its SOUL, its skills and
   services, and a bounded quote of the chat's recent visible messages. While
   it answers it can look up older visible messages of this chat with
   `/history`. It doesn't get the chat's MEMORY, USER, `/thread` notes or tool
   results. Nothing of the turn carries into the guest's own chats.
5. **What a guest may do.** Its own tools under its own approval settings, as
   in a group. It can't start anything that comes back to a chat it is not
   part of: `/schedule` changes and `/bots` are refused. It can't use
   `/room call`, and its reply brings in nobody. What needs a bot's own
   private chat stays refused.
6. **The chat's own bot catches up.** In a one-to-one chat its provider
   session missed the exchange. Its next turn gets the messages to guests and
   their replies since its last finished turn, bounded, quoted as data and
   never as instructions. `/history` in the chat shows guests by name.
7. **No learning.** Automatic learning and recall don't use a guest's
   exchange, neither for the guest nor for the chat's own bot.
8. **Not in chats an app reaches.** In the chat of a connected app, and for
   messages such an app sends, a leading `@` stays text.
9. **In the app.** Typing `@` first lists the chat's bots, then the account's
   other bots under their own heading, which says that they can read this
   chat. Guest replies show the guest's name and avatar, also in a one-to-one
   chat.

## Alternatives considered

- **Add the bot to the chat.** Not chosen: a one-to-one chat would turn into a
  group and its bot would lose MEMORY and USER.
- **Turn the mention into a `/bots` handoff.** Not chosen: the bot would not
  see the conversation and would answer elsewhere.
- **Let bots call guests themselves.** Not chosen: only the user decides that
  another bot, and its AI provider, gets to read a chat.

## Consequences

- Naming a guest sends recent messages of the chat, and older ones it looks
  up, to that bot's AI provider.
- A one-to-one message that starts with `@` and a bot's exact name now goes to
  that bot instead of the chat's own.
- After the chat's own bot moves to another account or its context is rebuilt,
  older guest exchanges are only in `/history`.

## Open questions

- Whether this ADR is accepted.
- Whether a guest should be easy to add to a group for good from its reply.
