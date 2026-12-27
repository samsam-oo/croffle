# 0220 — Chat details

- Status: proposed
- Retaining private rules and Friends instructions superseded by
  [0226](0226-sharing-without-private-instructions.md) (proposed).
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: open a separate page from the group title and remove
  **Sharing instructions** from the room.
- Supersedes only the participant sheet in [0204](0204-mobile-conversation-details.md)
  item 1 and the room instruction editor under membership and sharing in
  [0188](0188-choose-who-answers-in-a-room.md) item 2.

## Context

Checking who can read a conversation shouldn't require navigating sharing
settings or squeezing the member list in above the messages.

## Decision

1. On phones and wide screens, select the title to open **Chat details**
   in place of the thread. Show the full title and a member list. Include
   active and closed shared chats on one or more engines, direct chats with
   details and private groups of bots. Mark the lead in private groups.
2. **Back to chat** returns to the same message position and draft. Keep
   the original message link and return path to Inbox intact.
3. Remove **Sharing instructions** from the room. To ask a bot for something
   in the conversation, mention it in a message. Everyone in the room can
   read that message. It doesn't edit private rules.

## Alternatives considered

Keeping the list inside the thread would leave less space for messages
and make a long list harder to scan.

## Consequences

The room no longer offers a way to edit its private instructions. Existing
rules still apply. [Friends](../../README.md#chat-and-share-bots-with-friends)
permissions, private instructions there and Inbox approvals are unchanged.

## Open questions

None yet.
