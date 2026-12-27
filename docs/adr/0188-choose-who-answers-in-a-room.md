# 0188 — Choose who answers in a room

- Status: proposed
- Room instruction editor in item 2 superseded by
  [0220](0220-chat-details.md) (proposed).
- Respondent selection in item 2 superseded by
  [0209](0209-mention-bots-in-shared-chats.md) (proposed): use leading mentions.
- Item 1 superseded in part by [0208](0208-bots-for-this-chat-only.md)
  (proposed): no grant review when starting a chat.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Extends [0163](0163-local-accounts-and-friends.md) item 6,
  [0167](0167-friends-and-asking-a-shared-bot.md) item 2 and
  [0187](0187-bring-your-bot-to-new-chat.md) items 1 and 2.

## Context

Choosing who joins a chat, granting ongoing access to a bot and asking it
for an answer have different consequences. A single available bot is not
an instruction to use it. Asking through a bot also lets it publish words
the sender has not seen.

## Decision

1. In New chat, show recipient selection instead of the private composer
   while browsing. Keep the private draft out of the room. Review missing
   grants separately before granting access and opening a shared chat.
2. In local and independent rooms, open membership and sharing from the
   conversation title. Default to posting as yourself without requesting
   a bot reply. Choosing a bot changes who answers, never who can read.
   The choice lasts for one successful question, direct or delegated.
3. Require a separate choice to ask through your own bot, then review the
   private brief and audience before sending. This does not replace the
   exact wording approval for a question proposed in a private bot chat.

## Alternatives considered

- Select the only available bot: a message to friends could unexpectedly
  use private context and incur provider costs.
- Delegate whenever allowed: permission to receive bot questions does not
  mean the sender wants a bot to speak for them.

## Consequences

Asking a bot can take an extra selection. All participants can still read
and retain every post. The generated question can reveal private details
from the brief. [Room permissions](../security.md#shared-rooms), private
bot group routing and the API are unchanged.

## Open questions

None yet.
