# 0282 — Less text in the app

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 (summarized from Korean): there is far too much
  unnecessary text throughout the app, above all in dialogs; clean all of it
  up. Then, shown a list that marked warnings to keep and the note beside
  "Take control": nothing needs keeping, just delete what is unnecessary.
- Drafted, not approved individually: the rules below for what counts as
  necessary.
- Extends [0032](0032-at-a-glance-ui-and-first-view-review.md) item 2 ("not
  more prose").

## Context

Pages, rows, and dialogs had gathered descriptions, field help, footnotes,
and standing warnings that repeated a label or explained how croffle works.

## Decision

Titles, labels, buttons, and visible state carry the meaning. Text that is
always on screen to explain or warn goes, security notes beside a control
included. Only text that does a job stays, as short as possible:

1. an error, or a blocked or empty state, with the next step;
2. a warning about something out of the ordinary right now, such as entering
   a secret over HTTP or a login that belongs to another site;
3. what an approval or consent covers: names, addresses, commands,
   permissions, and how far it reaches;
4. the question of a confirmation, with one line only if it destroys
   something the question does not name;
5. the steps of a setup outside croffle, and a format nobody could guess.

The docs carry the rest.

## Alternatives considered

- **Keep one short security line at each choice.** This was the first draft;
  the owner's second direction replaced it.
- **Move the text behind info icons or tooltips.** Not chosen: the text stays,
  and is hard to reach on a phone.
- **A lint limit on text length.** Not chosen: it cannot tell an error from
  filler ([0032](0032-at-a-glance-ui-and-first-view-review.md) item 3).

## Consequences

- **Lasting effects are no longer announced where they are chosen.** For
  example, taking control of the default browser still
  [protects its profile](../security.md#protected-browser-profiles)
  permanently, but only the docs say so.
- New UI follows the same rules in the
  [first-view review](../quality.md#first-view-review).

## Open questions

- Whether this ADR is accepted.
