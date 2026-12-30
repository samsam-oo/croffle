# 0196 — Ask several of a friend's bots

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): bots asked by a friend have their owner's croffle tools.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: allow calling several bots, not just one.
- Extends [0193](0193-ask-a-friends-bot-one-to-one.md) using the local
  addressing rules in [0190](0190-several-people-and-bots-in-one-chat.md).

## Context

Someone may want several answers and a common history without inviting
another person. Choosing bots in New chat includes their owner. Opening
separate one-to-one chats keeps follow-ups apart.

## Decision

1. Keep **Ask** beside each bot. Add **Ask multiple bots** as yourself
   for two to eight bots one local friend already shares with you.
   This opens no new access. Reopen a live conversation only for the
   same requester, owner and current set of bots, regardless of order.
2. Show that plain messages ask all selected bots. Leading mentions
   choose respondents; `@all` asks all. Post the questions together or
   none. Never post to a person or delegate through another bot. In a
   one-to-one chat mentions remain literal. In a room with people plain
   messages still ask nobody.
3. Keep [private Ask protections](../security.md#private-ask-with-one-or-several-bots).
   Display the question once but handle each bot's reply, offer and
   confirmation separately. Only confirmed questions go to the owner
   for review. Do not show the conversation or unrelated bot choices.

## Alternatives considered

- Reuse a room with the same people and bots: the owner could read it.
- Send copies to separate chats: the requester would have to switch
  conversations to compare answers or ask a common follow-up.

## Consequences

Each addressed bot can spend the owner's AI quota. The requester sees
one timeline, but each bot gets only questions addressed to it and their
replies as recent history. A later question to all bots does not expose
earlier exchanges with just one. Privacy is between app accounts, not
from the server or AI provider. Losing required access ends the conversation rather than
silently changing the selection. See [review targets](../quality.md#shared-room-checks).

## Open questions

None yet.
