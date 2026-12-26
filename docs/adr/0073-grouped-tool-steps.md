# 0073 — Three or more tool steps in a row as one group

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the user suggested (summarized from Korean) that
  three or more tool calls be grouped automatically and that a click
  list them all. Everything else below (what counts as in a row, what
  the closed line tells, and what stays open) is drafted while
  implementing it and is not owner-approved.
- Amends, in part:
  [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md)
  item 5 (from three in a row, tool steps show inside one closed group
  instead of each on its own line in the chat). Its text is not
  rewritten.
- Amended in part by: [0081](0081-tool-steps-in-plain-words.md)
  (proposed), only item 4: the listed steps no longer show who ran them
  or croffle's internal command, and one with nothing more to read is a
  plain line. The rest of this ADR stands.
- Superseded in part by:
  [0096](0096-tool-calls-always-counted-and-listed.md) (proposed; the
  user asked on 2026-12-22 that three or more calls no longer be hidden
  and that their number always show): item 1, since every run of tool
  steps, also of one or two, has a line with its count and is listed from
  the start; in item 2, that memory steps are left out; and in item 5,
  that a group starts closed. What ends a row, approvals never being
  grouped, what the line tells, and the rest stand. The text below is not
  rewritten.
- Note: since [0108](0108-tool-call-lists-closed-until-opened.md)
  (proposed) every list starts closed again, now for any number of calls,
  and one the user opened (item 5) is closed again after leaving the chat
  and coming back.
- Builds on: [0067](0067-natural-replies-and-quiet-memory-steps.md)
  (memory steps that are not shown) and
  [0052](0052-date-dividers-and-event-times.md) (date dividers).

## Context

[0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md) item 5
made each AI tool call one closed line. A bot that makes many calls
without writing in between still fills the chat with a column of such
lines and pushes the messages around them apart.

A closed group hides the lines that say how each call went, so what
needs attention has to show on the group itself.

## Decision

1. **From three (user-suggested).** One or two tool steps in a row show
   as before. From the third on, all of them show as one group, closed
   at first. A click on its line opens the list, and another closes it.
2. **In a row (drafted).** Steps are in a row when the same bot ran them
   and the chat shows nothing between them. A message, a date divider,
   an approval (pending or decided), a typed node action, another bot's
   entry, or any other visible entry ends the row. Approvals are never
   put in a group. Memory steps that 0067 does not show neither count
   nor end a row; one that does show counts like any other step.
3. **The closed line (drafted).** It tells how many calls the group
   holds, that one is still running, and that some failed. A call that
   was stopped, has no recorded result, or may have its result outside
   the loaded history is never presented as a success. The exact wording
   is not part of this decision.
4. **The open list (drafted).** It holds the same steps as 0048 item 5,
   in log order, each closed at first and opened on its own to who ran
   it, the exact command, and its labeled output.
5. **Opening and growing (drafted).** The group is a native disclosure,
   so the keyboard opens and closes it as well. A group the user opened
   stays open while further calls join it.
6. **Display only (drafted).** Only the web app's chat changes. Events,
   the wire schema, HTTP routes, approvals, and how a reply is split at
   its tool calls stay as they are, and older logs are grouped the same
   way.

## Alternatives considered

- Grouping from two: not chosen; the user suggested three, and two lines
  take little room.
- Opening the group by itself while a call runs or after one failed: not
  chosen; the view would move without the user asking, and the closed
  line already tells both.
- Grouping a whole turn's calls across the text between them: not
  chosen; the steps would leave their place in the reply.
- Grouping in the engine: not chosen; it is a view of events that are
  already in the log.

## Consequences

- A run of calls takes one line, and one more click to reach a single
  call's command and output.
- When the third call arrives, the two lines before it move into the
  closed group, also when the user had opened one of them.
- Only loaded entries count, so loading earlier messages can form a group
  or make one larger.
- The changed chat screens need the first-view review of
  [0032](0032-at-a-glance-ui-and-first-view-review.md).

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether three is the right threshold in everyday use.
