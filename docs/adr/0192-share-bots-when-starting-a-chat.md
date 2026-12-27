# 0192 — Share bots when starting a chat

- Status: proposed
- Editing instructions in item 2 superseded by
  [0226](0226-sharing-without-private-instructions.md) (proposed).
- Separate permission for questions from bots in items 1–2 superseded
  by [0223](0223-asking-through-your-bot.md) (proposed).
- Item 1 superseded by [0195](0195-share-bots-in-friends.md) and
  [0208](0208-bots-for-this-chat-only.md) (proposed): lasting access
  only in Friends.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: remove the advance sharing checklist. Friends can ask
  for special access in conversation if they need it.
- Supersedes the choice of new bots on a friend's profile in
  [0163](0163-local-accounts-and-friends.md) item 4 and
  [0167](0167-friends-and-asking-a-shared-bot.md) item 2.

## Context

A checklist asks the owner to consider every private bot and its rules
before anyone needs access. New chat already identifies the selected
bots and who needs access to each. The owner still needs a way to end or
change access after the conversation.

## Decision

1. For local friends, offer new access only in New chat. Keep the explicit
   review and **Share and start chat** from [0187](0187-bring-your-bot-to-new-chat.md)
   and [0190](0190-several-people-and-bots-in-one-chat.md). New access is
   for people, not their bots.
2. Keep **Ask** for bots the friend has shared. For bots the owner has
   already shared with that friend, offer a menu on each bot. Show private
   instructions only on request. Let the owner edit them, stop sharing or
   separately allow or limit questions from the friend's bots. Warn before
   closing affected rooms. Leave other grants and instructions alone.
3. A conversation about access is not consent. No new request workflow.

## Alternatives considered

- Keep the checklist for revocation: it still offers new access alongside
  unrelated permissions and private instructions.

## Consequences

To share a new bot, its owner must start a chat with it and the friend
in the app. Access lasts beyond that chat. Limiting or revoking access
can end rooms but cannot recall earlier posts. The [local API](../security.md#local-room-access),
stored grants and independent rooms do not change.

## Open questions

None yet.
