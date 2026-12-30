# 0190 — Several people and bots in one chat

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): a bot asked in a room has its owner's croffle tools.
- Private instructions in item 5 superseded by
  [0226](0226-sharing-without-private-instructions.md) (proposed).
- Item 4 superseded in part by [0223](0223-asking-through-your-bot.md)
  (proposed): no separate permission to receive bot questions.
- Item 2 superseded in part by [0208](0208-bots-for-this-chat-only.md)
  (proposed): room-only access instead of new per-friend grants.
- Superseded in part by [0203](0203-new-chat-starts-fresh.md) (proposed):
  two-person reuse in item 1 no longer applies to New chat.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: let several people and several bots participate in the
  same group conversation, as in an existing group of bots.
- Supersedes the one-bot-per-person limit for local rooms in
  [0163](0163-local-accounts-and-friends.md) item 5 and
  [0187](0187-bring-your-bot-to-new-chat.md) items 1, 3 and 4. Extends
  [0167](0167-friends-and-asking-a-shared-bot.md) item 2 and
  [0188](0188-choose-who-answers-in-a-room.md) item 2.

## Context

A person may want two of their bots and a friend's bot to answer in the
same conversation. Separate chats split the audience and the answers.
A [private group](0064-several-group-members-answering-at-once.md) already
has leading mentions, but its lead answers ordinary posts and its bots
have tools. In a room with other people, choosing who may see a message,
who should answer and who can speak for you are different decisions.

## Decision

The following limits and interaction details are proposed:

1. On one engine, give two to eight mutual friends, including the starter,
   one fixed roster and timeline. Include zero to eight bots in total, in
   any distribution among those people. Identify a bot by its owner and
   that owner's bot ID, never by name or number alone. Reopen a live
   two-person chat for the same people and bots regardless of pick order.
2. Choose people and bots together in New chat. Bring no private draft,
   history, attachment, model choice or permissions along. Every other
   person must have access to each bot. Review missing grants separately
   per bot you own. Grant only the confirmed people access, not their
   bots, and open the room together or do neither. Keep existing grants.
3. A plain message asks nobody. A person can ask one or more bots,
   including their own, with leading mentions or ask every bot with
   `@all`. Everyone sees the question and answers. Post all the questions
   or none. Show the question once, but keep replies, offers, requester
   confirmations and owner decisions separate for each addressed bot.
4. Delegation is a separate, one-time choice: one of your bots can turn
   a private brief into a public question for one other person's bot that
   accepts it. No automatic follow-up between bots. Keep the separate
   exact-question approval for a proposal from a private direct chat.
5. Use only the acting bot's private context, per-friend instructions and
   instructions for this room. Even when the requester owns that bot, it
   answers for the whole audience. A standing instruction from an owner
   decision affects that bot in that room only.

## Alternatives considered

- Copy private group behavior wholesale: an ordinary post could start a
  paid model turn or give another account access to tools.
- Ask each bot in turn with separate sends: one stale address or a full
  room could leave only part of the intended question posted.

## Consequences

A question to several bots uses room capacity for each and may send room
text to several providers. Instructions do not guarantee secrecy. Removing
required access to even one bot ends the room without erasing its history.
See [local room access](../security.md#local-room-access) and
[verification limits](../quality.md#shared-room-checks).

Keep existing rooms and single-bot requests. Private bot chats and the
[exchange between independent engines](0159-independent-accounts.md)
do not change. An independent room still allows at most one bot per
person and one other person's bot as the target of a question.

## Open questions

None yet.
