# 0203 — New chat starts fresh

- Status: proposed
- Item 1 superseded in part by [0208](0208-bots-for-this-chat-only.md)
  (proposed): start a shared chat without reviewing grants.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: start a new conversation even with the same group.
  Offer the most recent matching chat separately, never automatically.
- Supersedes two-person reuse **in New chat only** in
  [0163](0163-local-accounts-and-friends.md) item 5 and
  [0190](0190-several-people-and-bots-in-one-chat.md) item 1. Extends
  [0074](0074-flat-chats-folders-and-a-helper-model.md) item 4.

## Context

Choosing who to talk to doesn't say whether to continue an earlier topic.
Reopening a shared room can put a new conversation in an old history.
But finding that history by title alone can be hard.

## Decision

1. Keep creation as the main action. With one or more of your own bots,
   **Write message** returns to the private draft. Sending the first
   message creates a new chat. With friends on this engine, **Start new
   chat** creates a separate room before the first post, even for two
   people without bots. Where access is missing, keep **Review sharing**
   and require **Share and start chat** to grant it and create the room.
2. Immediately above the main action, offer one **Open existing chat**
   row with the title of the most recent exact match. For your own bots,
   choose the visible private chat with the latest activity, the same
   lead and the same set of bots. For shared chats, choose the most
   recently created active ordinary local room you belong to with exactly
   the selected people and each person's bots, in any order. Exclude
   private Ask and rooms between engines. Break ties in both cases by
   higher ID. Opening is navigation only. Don't carry a draft into
   the conversation, send anything or grant access.
3. Keep the [local lookup](../security.md#local-room-access) read-only.
   Ignore stale results. A slow or failed lookup must not delay creation
   or change what its button does. Request a fresh shared room explicitly;
   keep the previous behavior for older clients, **Message** in Friends,
   private **Ask** and bot proposals.

## Alternatives considered

- Automatically open a match: the same selection would sometimes start
  a chat and sometimes continue one, depending on earlier conversations.
- Always create without offering a match: someone looking to continue
  would have to leave the picker and search Chats.

## Consequences

Several active rooms can have the same audience but independent history.
Only the most recent match is offered; other conversations remain in Chats.
A match is not consent to share a bot or to
[add anyone to an earlier conversation](0198-add-people-and-bots-to-a-chat.md).

## Open questions

None yet.
