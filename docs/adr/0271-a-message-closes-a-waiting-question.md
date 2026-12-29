# 0271 — A message closes a waiting question

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (summarized from Korean): if I ignore the
  answer and send a chat message, just treat it as a cancellation.

  Everything else below is drafted for this change and not approved
  individually.
- Amends in part: [0116](0116-the-ai-asks-the-user-with-ask.md) (proposed),
  only item 6, where a message sent meanwhile left the card open. The rest of
  0116 stands.

## Context

A card of `/ask` holds up its turn until someone answers, for up to 15
minutes by default. A message sent meanwhile left it open. If that message
could not steer the reply ([0065](0065-steering-a-running-reply.md)), for
example from another device or for another group member, it waited behind the
card too. The user had to press "Don't answer" first.

## Decision

1. A message that a paired device sends to a chat closes the open cards of
   that chat as `cancelled`, as "Don't answer" does. The message is never
   taken as the answer.
2. This holds for any device of the account, for every open card of the chat,
   also that of another group member, and for typed node commands such as
   `/run`. In each case the message would otherwise wait for the card.
3. A message that is refused, such as one that looks like a credential,
   closes nothing.
4. The message steers the reply or waits for its own turn, as in 0065 and
   [0037](0037-send-during-a-reply-and-paged-history.md). If it can steer, the
   card closes only once the running turn took or refused the message, after
   5 seconds at the latest. Otherwise the card closes in the transaction that
   takes the message, before its `user` event. A turn that ended on the closed
   card with the message still on its way would leave it unanswered.
5. A message in another chat, and one from a connected app, closes nothing.
   Closing a question stays with a person, like answering it.
6. Approvals and secure forms don't change. They keep waiting.

## Alternatives considered

- **Taking the message as the answer.** Not chosen, for the reasons in 0116.
- **Cancelling from the web client before it sends.** Not chosen: it takes two
  requests, and other clients would still leave the card open.
- **Closing only the card of the bot that the message addresses.** Not chosen:
  the message would still wait behind the other bot's turn.

## Consequences

- A message gets through without closing the card first.
- Answers filled in but not sent are lost, on every device. That includes a
  message meant only as an addition to the card.
- A message that can't steer reaches the bot only after its call ended. The
  bot is told that a message may follow, but finishes its reply first. The
  message then gets its own turn.
- If the CLI doesn't take a steering message within the 5 seconds, the card
  closes anyway. A turn that then ends at once can still leave the message
  unanswered, with an error (0065 item 5).
- No new status, event, route or migration. The log can't tell this from
  "Don't answer".
- Not run with a real AI CLI.

## Open questions

- Whether a message should also cancel a waiting secure form.
