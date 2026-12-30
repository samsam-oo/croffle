# 0209 — Mention bots in shared chats

- Status: proposed
- Amended in part by [0377](0377-mentions-anywhere-and-multiline-answers.md)
  (proposed, owner-directed 2026-12-31): mentions work at any position where
  they already apply. Explicit recipients, access, literal modes, legacy
  single-recipient limits and delegation choices do not change. Historical
  text below is unchanged.
- Item 3 superseded in part by [0223](0223-asking-through-your-bot.md)
  (proposed): no separate recipient permission in chats with friends.
- Date: 2026-12-27
- Deciders: project owner
- Owner direction: replace **Ask a bot** with mentions for one message.
- Supersedes respondent selection in [0188](0188-choose-who-answers-in-a-room.md)
  item 2. Keeps the addressing and delegation limits of
  [0190](0190-several-people-and-bots-in-one-chat.md) items 3 and 4.

## Context

A separate bot selector can disagree with the names at the start of a
message. Someone replying to a bot can already see who answered and
shouldn't have to find that bot again in a list.

## Decision

1. In a room with people, show the message field and send button. Plain
   text asks no bot. Leading mentions ask bots as yourself for this send
   only. On one engine, mention one or more bots, including your own, or
   use `@all` for every bot. Between engines, mention only one other
   person's bot. There `@all` is literal text.
2. Where mentions apply, activating an eligible bot's reply avatar on
   mobile or desktop adds its mention at the start and focuses the field.
   Keep other mentions and text. Never send on activation. Support
   keyboard operation and don't treat IME confirmation as send.
3. Only pressing a single eligible mention in a room with people offers
   delegation. Explicitly choose to ask through your bot. The recipient
   must be another person's bot that accepts questions from it. Keep the
   private brief separate from the public draft, including on cancel.
   Confirm the brief and audience before the bot writes and posts a
   question. The sender and recipient choices don't carry over.
4. In [one-to-one Ask](0193-ask-a-friends-bot-one-to-one.md), just type;
   mentions stay literal. In [multi-bot Ask](0196-ask-several-of-a-friends-bots.md),
   plain text and `@all` still ask all selected bots. Leading mentions
   narrow the recipients. Neither private Ask mode offers delegation.

## Alternatives considered

- Keep both controls: the writer must check two places to know who answers.
- Delegate automatically when allowed: permission to receive questions
  from bots is not consent to let a bot speak for you.

## Consequences

Mentions select respondents, not readers. Everyone in a shared room sees
questions and replies. A generated question can reveal private details
from the brief. [Room permissions](../security.md#shared-rooms), delivery
between engines and private workspace chats do not change.

## Open questions

None yet.
