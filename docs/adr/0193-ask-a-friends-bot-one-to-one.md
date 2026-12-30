# 0193 — Ask a friend's bot one-to-one

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): a bot asked by a friend has its owner's croffle tools.
- Standing instructions and previews in items 3–4 superseded by
  [0226](0226-sharing-without-private-instructions.md) (proposed).
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: let someone who chooses Ask talk to the bot one-to-one.
- Extends [0163](0163-local-accounts-and-friends.md),
  [0167](0167-friends-and-asking-a-shared-bot.md),
  [0188](0188-choose-who-answers-in-a-room.md),
  [0190](0190-several-people-and-bots-in-one-chat.md) and
  [0192](0192-share-bots-when-starting-a-chat.md).

## Context

Choosing a bot in a room selects who answers, not who can read. Someone
choosing **Ask** on a friend's profile may want to ask the bot alone.
The friend still owns the bot and can decide what it may disclose. A
request to review one question should not reveal the rest of the chat.

## Decision

1. On one engine, **Ask** as **Myself** opens a separate conversation
   with one bot the friend already shares with the requester. Reopen the
   active conversation for that requester, owner and bot. Never convert
   an existing room or grant new access. **Message** still contacts the
   person. Choosing a friend's bot in **New chat** or asking through
   one's own bot still includes the friend in a shared conversation.
2. Keep the [local room permissions and delivery](../security.md#one-to-one-with-a-friends-bot)
   but distinguish this audience explicitly. Every message from the
   requester asks that bot, without delegation or mention parsing. Only
   the requester sees the chat and can close it. Losing required access
   closes it without making the history available to the owner.
3. Keep the [two decisions](0159-independent-accounts.md) separate. An
   offer does not notify the owner. Only the requester's confirmation
   shares that question, who asked and the details needed for review.
   The owner can decline, answer personally or approve a bot reply once
   or with an instruction for that bot in this conversation. A pending
   request opens a review, never a transcript or a place to start posting.
4. Let the bot use recent messages for conversational replies. Discard
   suggested answers and rules from that run. Start the owner's review
   blank. A preview uses the confirmed question and the owner's input,
   not other messages from the conversation.

## Alternatives considered

- Hide the owner in the member list of a shared room: their account could
  still read, search or receive alerts about the exchange.
- Treat every room with one bot as one-to-one: that would change the
  audience and start AI turns on ordinary messages in existing rooms.

## Consequences

Sharing lets a friend use the bot and spend the owner's AI quota without
sending the owner chat activity. A confirmed question may lack context
and may disclose sensitive details itself. This is privacy between app
accounts, not end-to-end encryption. The server stores the conversation.
The owner's AI processes messages with private context and disclosure
instructions; the provider can see inputs and the model can reveal too
much. See [security limits](../security.md#asking-a-bot) and
[review targets](../quality.md#shared-room-checks).

## Open questions

None yet.
