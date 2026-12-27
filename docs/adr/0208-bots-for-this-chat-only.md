# 0208 — Bring bots for this chat only

- Status: proposed
- Keeping existing instructions in item 2 superseded by
  [0226](0226-sharing-without-private-instructions.md) (proposed).
- Item 2 superseded in part by [0223](0223-asking-through-your-bot.md)
  (proposed): room-only access includes delegation in that room.
- Confirmation in item 3 superseded by [0217](0217-add-in-one-step.md)
  (proposed).
- Date: 2026-12-27
- Deciders: project owner (implementation details proposed)
- Owner direction: pick friends and your bots, then start the chat in
  one step. Give access only in that chat. Keep lasting sharing in Friends.
- Supersedes the sharing review and grants in
  [0205](0205-review-sharing-without-instructions.md) items 2–3,
  [0204](0204-mobile-conversation-details.md) item 3 (New chat only),
  [0203](0203-new-chat-starts-fresh.md) item 1,
  [0198](0198-add-people-and-bots-to-a-chat.md) item 2,
  [0195](0195-share-bots-in-friends.md) item 3,
  [0192](0192-share-bots-when-starting-a-chat.md) item 1,
  [0190](0190-several-people-and-bots-in-one-chat.md) item 2,
  [0188](0188-choose-who-answers-in-a-room.md) item 1 and
  [0187](0187-bring-your-bot-to-new-chat.md) items 2–4. Amends the
  access requirement in [0163](0163-local-accounts-and-friends.md) item 5.

## Context

Inviting a bot to one conversation shouldn't let a friend ask it in
private or bring it elsewhere. A second confirmation made sense only
because starting a chat could grant that wider access.

## Decision

1. On one engine, **Start new chat** opens a fresh room with the selected
   friends and bots. No sharing review or instructions. Keep the optional
   **Open existing chat** and the private draft behavior.
2. People can ask the starter's selected bots in that room only. Verify
   ownership in the starter's workspace. For anyone else's bot, require
   standing access for every other person. Keep existing instructions and
   bot-to-bot permissions. Only **Friends** grants lasting access.
3. For additions in place, confirm the audience and full shared history.
   Keep existing access in this room. Only the member making the change
   can bring their bots to new recipients without standing access. To
   invite people from private Ask, start a separate room in one step;
   never copy private history.
4. Use [local chat creation](../security.md#what-other-people-learn) with
   `fresh: true` or [expansion](../security.md#adding-people-and-bots)
   with `history: true`. Reject `share` and `shares` on `chat` and `grants`
   on `expand`. No new authority for older requests, private Ask or rooms
   between engines.

## Alternatives considered

- Grant lasting access automatically: selecting a bot would have effects
  outside the conversation without the owner's consent.
- Require sharing in Friends first: forces a wider grant even when the
  owner wants the bot in only one room.

## Consequences

Room members can spend the owner's AI quota and see replies based on
private memory. People added later can read earlier replies. Room access
never appears as a shared bot in Friends or authorizes another room.
Closing ends access here; revocation still closes affected rooms.
Existing grants remain in force, including those made by older clients.

## Open questions

None yet.
