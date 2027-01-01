# 0408 — Dangerous buttons ask in place, and other web fixes

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner
- Owner directions, 2027-01-02 (summarized from Korean):
  - A dangerous button such as Stop first changes to "Confirm" and acts on the
    next press.
  - Skills lose the choice of their scope; the default is always the bot that a
    skill belongs to.
  - What a notification opens is highlighted once and then no longer, instead of
    staying focused.
  - The text of the interface cannot be selected by dragging, as in ordinary
    apps, except in inputs and wherever it is needed.
  - Saving closes a form at once.
- Drafted details, not individually owner-approved: the waiting times, the list
  of buttons and its exceptions, what counts as content, and everything about the
  keyboard below.
- Amends [0141](0141-stop-in-place-of-send-and-with-escape.md) (the Stop button
  takes two presses), and the app's part of [0359](0359-shared-skills.md),
  [0381](0381-skills-for-chosen-bots.md) and
  [0402](0402-manage-many-skills.md) (no choice of who uses a skill). The
  engine, its API and the bots' `/skill` tool stay unchanged.

## Context

Some buttons ended work or removed something on one press, with no way back,
while others opened a dialog. Opening a notification left a focus ring on a
message until the next press. Skills asked for a scope that nearly always was
one bot. A drag over the lists and buttons selected their labels.

## Decision

1. **Two presses in place.** A button that acts at once and cannot be undone
   shows "Confirm" after the first press, in the same size and look, and acts on
   the second. It falls back after 4 seconds, when it loses the focus, on a press
   elsewhere, and when what it would act on changes. A second press within a
   quarter of a second does not count, so that a double click is no consent.
2. **Where it applies:** stopping a reply, a background job or the node on this
   computer, leaving or closing a friend or group chat, discarding an unsent
   message, edit or deletion, locking the vault, taking back a trusted site, and
   removing the rules of one channel.
3. **Where it does not:** buttons that already open a question, entries of a
   menu (they take two presses already), refusals of requests, entries of a list
   that are added again as easily, and Escape and the shortcut for stopping.
4. **A skill made in the app is for one bot alone:** the bot of the profile, or
   the one picked in the form of Skill management. An edit keeps the audience a
   skill has. The app still shows it and filters by it. To share a skill, ask a
   bot, which uses `promote`.
5. **A mark that fades.** The message, question or approval that a notification,
   the inbox or a link opens gets the ring of linked messages for 4 seconds. The
   focus moves there as before, for screen readers and the next key, but without
   its own ring unless the keyboard was used last. The first key shows it.
6. **Content can be selected, the interface cannot.** `tokens.css` has the one
   rule: nothing is selectable but inputs, messages, code, tables, addresses and
   error texts. Any other content opts in with `select-text`.
7. **A form closes when it is saved,** not when the lists behind it are loaded
   again. If saving fails, the form stays open and says why.

## Alternatives considered

- **A dialog for every dangerous button.** Not evaluated in depth; the owner
  asked for the change in place.
- **A red "Confirm".** Not chosen: a new look needs the owner's confirmation.
- **Not moving the focus.** Not chosen: a screen reader would stay at the top of
  the page.
- **Making only some parts unselectable.** Not chosen: every new control would
  have to remember it.

## Consequences

- Stopping a reply by button takes one press more; Escape does not.
- Whoever wants a skill for several bots has to ask a bot. A shared skill whose
  original bot is gone cannot be given to another one in the app any more.
- New content outside a message needs `select-text`.
- Firefox has no CSS property against dragging links and pictures, so there they
  can still be dragged.
- Not verified on real iPhones or Android phones, or in the native apps.

## Open questions

- Whether Escape should ask as well, and whether locking the vault, which loses
  nothing, should go back to one press.
