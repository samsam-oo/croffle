# 0402 — Manage many skills

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner direction in chat, 2026-12-31 (summarized from Korean): with more than
  100 skills, Skill management is too hard to use. Of three drawn alternatives
  the owner chose A, a dense table with bulk actions.
- Drafted details, not individually owner-approved: the API fields, limits and
  the handling of partial failure below.
- Amends [0384](0384-settings-as-a-wide-screen.md) item 4 in part: the layout of
  Skill management. Extends the API of
  [0381](0381-skills-for-chosen-bots.md); audiences, activation, title conflicts
  and approvals stay unchanged.

## Context

Skill management showed tall rows beside the details of one skill, about seven
at a time, in the order of their titles. There was a search, but no filter, no
other order, and no way to change more than one skill at once. Skill Learning
and imports add skills by themselves, so the list keeps growing.

## Decision

1. **One table over the full width.** A row has the title, when the skill is
   used, the bots that use it, the last change and its switch. The details open
   over the table, so that the filters, the page and the selection stay.
2. **The engine filters, sorts and counts.** `list` of `POST /api/skills` takes
   optional `enabled`, `visibility`, `bot_id` and `sort`. Its answer adds how
   many of the matching skills are on and off, whatever `enabled` asks for.
   Filtering in the app would give wrong counts and pages.
   The app filters by state and bot and has an order, but no filter for the
   scope (owner direction, 2027-01-02).
3. **Bulk actions are one request.** The new `batch` operation turns on, turns
   off, deletes or changes the bots of 1 to 100 skills, each named with the
   version that was seen. The app splits a larger selection.
4. **Each skill on its own.** What one skill refuses, such as a stale version, a
   taken title or a text that is too long, does not stop the others. The answer
   lists what changed and what did not, and the app keeps the rest selected.
   Every skill follows the same rules as with a single request.
5. **Deleting asks first,** with the number of skills. The selection survives
   turning the page, but not another search, filter or order, so that no skill
   is deleted that the current list no longer contains.

## Alternatives considered

- **B, one bot at a time.** Not chosen by the owner: a skill of several bots
  appears more than once, and cleaning up all of them takes longer.
- **C, problems first,** such as equal titles or skills long turned off. Not
  chosen by the owner: finding a certain skill takes longer.
- **One request per skill from the app.** Not chosen: slow for 100 skills, and a
  lost connection leaves it unclear what was changed.
- **All or nothing.** Not chosen: one skill that is too long would keep all the
  others from being turned on.

## Consequences

- No migration and no new table. Engine and web client have to be updated
  together: an older engine refuses the new fields.
- Each changed skill still announces its own `document_changed` event.
- A bot's prompt still lists at most 32 enabled skills in 8 KiB
  ([0359](0359-shared-skills.md)). The table does not show this limit.

## Open questions

- Whether these drafted details are accepted.
- Whether the app should say when a bot has more enabled skills than its prompt
  lists.
