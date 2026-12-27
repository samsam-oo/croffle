# 0198 — Add people and bots to a chat

- Status: proposed
- Keeping room rules in item 1 superseded by
  [0226](0226-sharing-without-private-instructions.md) (proposed).
- Confirmation in item 1 superseded by [0217](0217-add-in-one-step.md)
  (proposed).
- Item 2 superseded in part by [0208](0208-bots-for-this-chat-only.md)
  (proposed): confirm history, not grants. Item 3 starts a separate
  shared chat in one step.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner decision: a member can add people and bots to an ongoing shared
  chat without unanimous approval. New members can read all earlier posts.
- Supersedes the fixed local audience in [0163](0163-local-accounts-and-friends.md)
  item 5, [0187](0187-bring-your-bot-to-new-chat.md) item 4 and
  [0190](0190-several-people-and-bots-in-one-chat.md) item 1. Extends
  [0193](0193-ask-a-friends-bot-one-to-one.md) and
  [0196](0196-ask-several-of-a-friends-bots.md) for private Ask.

## Context

Starting another room splits a discussion and leaves newcomers without
its context. But a friend sharing a bot does not make that friend a
reader of a private Ask conversation. Adding the person there would
expose messages they were never meant to receive.

## Decision

The following details implement the owner's direction on one engine:

1. Any current member of an active shared room can add people, bots or
   both in one step. Show the resulting audience and explain that new
   members get the full history before the person adding them confirms.
   Keep the room, posts, existing participants, bot identities and rules.
   Do not remove or replace anyone.
2. Apply the same friendship, access and size limits as in New chat.
   Let the person adding members explicitly grant missing access to their
   own bots, not anyone else's. Check the current roster again. Apply all
   additions and grants together or none.
3. In private Ask only the requester can add more bots already shared by
   the same friend. Keep the transcript private. A new bot does not get
   earlier exchanges with other bots. To include a person or a different
   owner's bot, confirm a separate shared chat with the current bots and
   their owner included. Copy no private messages.
4. Keep [independent rooms](0159-independent-accounts.md) fixed after
   start. Do not change private conversations with one's own bots.

## Alternatives considered

The owner chose sharing the existing history over starting a new room
and ruled out requiring every member to approve the addition. Starting a
separate chat remains appropriate when the original history is private.

## Consequences

A shared post can reach someone added later, even if it was addressed to
one bot. A new bot can use earlier room text in a reply. Standing rules
stay with the room as its audience grows. Closing a room cannot recall
copies. See [access and history](../security.md#adding-people-and-bots)
and [review targets](../quality.md#shared-room-checks).

**Implementation note (2026-12-27):** While a message is sending, you
can still open **+** and change which friends and bots you've selected.
You can invite them once the message finishes sending.

## Open questions

None yet.
