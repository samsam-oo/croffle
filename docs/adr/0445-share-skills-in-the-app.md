# 0445 — Share skills in the app

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner
- Owner directions, 2027-01-02 (summarized from Korean): bring back sharing a
  skill and taking it back, for one skill and for several; no choice of scope in
  the forms and no filter for it. Of two drafts the owner chose the one where
  "Used by" opens a dialog and a button applies the choice. On a phone the sort
  is always in sight. The dialog says that sharing removes links to memory
  documents, which do not come back.
- Drafted details, not individually owner-approved: what happens to refusals, a
  deleted original bot, unsaved edits and the profile of a bot that loses a skill.
- Amends in part [0408](0408-dangerous-buttons-ask-in-place-and-other-web-fixes.md)
  item 4 (only asking a bot could share), [0430](0430-settings-pages-drawers-and-asking-back.md)
  item 6 ("No choice of scope") and [0402](0402-manage-many-skills.md). Uses the
  engine operations of [0381](0381-skills-for-chosen-bots.md) unchanged.

## Context

0408 took the choice of scope out of the forms, and with it the only way to share
a skill in the app. A skill of a deleted bot could not be given to another one.

## Decision

1. **One dialog for both.** "Used by" on the page of a skill and "Share" in the bar
   of selected skills open the same list: all bots, which includes later ones, and
   each bot. The original bot is always chosen and cannot be taken out.
2. **Only the button changes something.** It says what it does: "Share with 2
   bots", "Share with all bots" or "Stop sharing". It is off while nothing differs.
3. **Several skills** start without a choice, as each may have other bots now.
   "Original bot only" stops sharing them. What is refused stays selected, and the
   page says why. With one bot chosen, its own skills stay or become unshared:
   sharing them with nobody else would only remove their links.
4. **Links** to memory documents are removed by the engine when a skill is shared.
   The dialog always says so.
5. **Refusals.** A skill that is too long or incomplete can lose bots but get none.
   A taken title and a skill that changed meanwhile are named in the dialog; after
   a change it has to be opened again. A skill whose original bot is gone needs at
   least one bot.
6. **Unsaved edits** are saved or undone before sharing, which would otherwise
   share the older text.
7. **From a bot's profile,** a skill that this bot can no longer use closes, and the
   list of its skills shows.

## Alternatives considered

- **Switches on the page that act at once.** Drafted, not chosen by the owner.
- **Three scopes to choose from, as before 0408.** Not drafted again: choosing bots
  says the same without the word scope.
- **Giving a skill another original bot,** as the earlier app could. Left out; the
  engine and bots still can (`demote`).

## Consequences

- Web client only. No engine change, migration or new table.
- A skill, and so what it tells bots to do, reaches other bots with two presses. It
  grants them no permission ([risks](../security.md#shared-skills)).

## Open questions

None yet.
