# 0032 — At-a-glance UI and a first-view review

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0025](0025-m7-ai-sign-in-from-chat.md) item 1 (the
  order and weight of the "Connect AI" card's choices) and the layout of
  the quick switch in item 5. The rest of 0025 stands; its text keeps
  the earlier card and switch as history.
- Note: on 2026-12-20 the project owner, looking at a "Connect AI" card
  with two prominent sign-in buttons next to several "Use <label>"
  buttons, said it was not clear at a glance what to do, and directed
  (summarized; owner-directed): every UI must be understandable at a
  glance (item 1); after building a UI, review whether it really is,
  and fix it if not (item 2); record this in an ADR. The review steps
  and the two examples are drafted.
- Superseded in part by:
  [0092](0092-default-model-in-settings-and-for-a-new-bot.md) (proposed):
  the card and the quick switch of items 4 and 5 are removed. The review
  stands; the text below keeps both examples as history.

## Context

The M7 card ([0025](0025-m7-ai-sign-in-from-chat.md)) put every way to
give a bot an AI in one row of buttons. With accounts already signed
in, the most likely step (choosing one) looked like one option among
many, and "Use Work" did not name its provider. The problem showed only
on the rendered card.

Lint, axe, unit tests, and the end-to-end demo
([docs/quality.md](../quality.md)) check that controls exist, are
accessible, and behave as specified. They do not tell whether someone
seeing a screen for the first time knows what to do, and
[0027](0027-conversation-first-workspace.md) removed help pages, so the
screen itself has to explain.

## Decision

1. **At a glance (owner-directed).** Every new or changed UI in croffle
   (any page, card, dialog, menu, or status, in each of its states, not
   only chat) is understandable from the screen alone, without help
   text elsewhere or someone explaining it.
2. **First-view review (owner-directed; steps drafted).** Before a UI
   change is reported done, its builder looks at the actual rendered
   screens of every touched state, including the alternatives and
   error states, without the spec or code, and answers from the screen
   alone: what this is and its state; the most likely next action (the
   most prominent control); what it does and to what; and the
   alternatives and way back. A missing or ambiguous answer is fixed in
   the screen (order, weight, grouping, labels, fewer choices; not more
   prose) and reviewed again. The report carries the evidence and names
   states that could not be rendered. The steps are in
   [docs/quality.md](../quality.md#first-view-review).
3. **A review, not a test (drafted).** The review is one person's or
   agent's judgment of the rendered screen. It is not user testing and
   is never reported as such, and no lint rule or copy-checking test
   stands in for it. Passing automated checks does not show that a
   screen is clear.
4. **Example: Connect AI (drafted; amends 0025 item 1).** The card
   keeps the heading "Connect AI" and leads with the one most likely
   task: sign an account of the bot's provider in again, else choose a
   signed-in account ("Use Work · Codex"), else sign in. Other choices
   follow quieter, and signing in a new account stays one tap but looks
   distinct from signing an existing one in again. The card never
   chooses for the user.
5. **Example: quick switch (drafted; amends the layout in 0025 item 5).**
   The "AI for <Bot>" dialog marks the answering account with a check
   and "Current" and offers "Use" on the others; adding an account sits
   behind a quiet "Add account" while any account is listed. What a
   choice saves is unchanged.

What replaced both examples is in
[docs/ai-engines.md](../ai-engines.md#signing-in-and-the-default-model).

## Alternatives considered

- Enforce clarity with a lint rule (for example a button limit per
  card): not chosen; it would pass unclear screens, fail clear ones,
  and look like evidence that it is not.
- Rely on the end-to-end demo and axe: not chosen; see Context.
- Explain the card with more text or a help link: not chosen; the owner
  asked for screens clear at a glance, and 0027 removed help pages.
- Usability tests with people for every change: not chosen as the
  default; slow and not available to agents. Left open below.
- Preselect an account on the card: not chosen; which account answers a
  bot stays the user's explicit choice.

## Consequences

- Every UI change takes one more step after its checks pass: render,
  look, answer, fix, and report the evidence.
- A passing review is not proof that users understand the screen.
- Earlier screens are reviewed when they next change, not
  retroactively.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether and when to test flows with people, and which first.
- Whether a second reviewer should be required.
