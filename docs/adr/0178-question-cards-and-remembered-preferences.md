# 0178 — Question cards and remembered preferences

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): cards and remembered answers in every turn.
- Date: 2026-12-26
- Deciders: project owner
- Amends [0116](0116-the-ai-asks-the-user-with-ask.md) items 1, 8, 9 and 10 in part.
- Amended in part by [0433](0433-tables-tool-steps-questions-and-pictures-in-chats.md) (proposed): a question
  that arrives leaves the text before it in view.

## Context

The user reported that bots sometimes ask in prose instead of opening a card.
They asked to remove the checkbox, let the bot remember answers only when
needed and make completed cards easier to read. The protocol below is a draft.

## Decision

- Asking mode guides **whether** to ask. When a bot asks the user in an
  eligible app turn, instruct it to use `/ask`, even for one casual question
  or when the user explicitly asks to be interviewed. Do not add questions.
- Devices send answers or cancel. Only the asking bot, still in the same
  private direct app turn, can select answered question IDs from the result
  with [`/ask` `remember`](../documents.md#remembered-answers). The engine
  uses the original answers, not model-written text. Keep the existing limits,
  private scope and forget control. No new card or event.
- Show questions and answers distinctly in completed cards, including old
  summaries. Keep the `ask_resolved` format.

## Alternatives considered

Keeping the checkbox leaves the decision to the user; saving every answer
would carry one-off choices into unrelated chats. Neither matches the request.

## Consequences

The model can still ask in prose or misjudge whether a preference is lasting
and non-sensitive. There is no per-answer confirmation. Forgetting preferences
does not erase [answer summaries](../security.md#questions-to-the-user).

## Open questions

Listing or deleting individual answers remains open in [CONTEXT.md](../../CONTEXT.md).
