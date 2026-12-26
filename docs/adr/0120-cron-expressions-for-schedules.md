# 0120 — Cron expressions for schedules

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Direction by the user, 2026-12-22 (summarized): add cron jobs, after a
  comparison with OpenMausBot (a methodology reference only; no code is
  copied).
- Drafted for this change and not approved by the owner: everything else
  below, namely how cron jobs fit croffle (a repeat rule of `/schedule` for
  prompts and reminders in the same chat, no shell commands, no UI), the
  field `cron`, the accepted syntax and its limits, time zone and daylight
  saving behavior, storage, and the libraries.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Amends, in part: [0044](0044-scheduled-reminders-and-prompts.md)
  (proposed) items 3, 5, and 8, only by adding one more repeat rule (its
  text is not rewritten beyond a note). This does not accept 0044 or any
  other part of it.
- Unchanged: `interval` from 1 minute as in
  [0110](0110-schedules-repeat-from-every-minute.md), and check-backs as in
  [0045](0045-check-back-reminders-and-work-between-bots.md).

## Context

The repeat rules of [0044](0044-scheduled-reminders-and-prompts.md) are
daily, Monday to Friday, weekly, and a fixed interval. "Monday, Wednesday,
and Friday at 9", "the last day of the month", "the second Monday", and
"every half hour in working hours" need several schedules or cannot be said
at all. Cron expressions say all of these in one short line.

## Decision

1. **A repeat rule of `/schedule` (cron jobs directed by the user; this form
   drafted).**
   `create` takes `repeat` `cron` with `cron`, the expression, and an
   optional `zone` (IANA, `UTC` by default). `at`, `after_seconds`, and
   `every_seconds` are refused with it, and `cron` is refused with every
   other `repeat`. Both kinds, `reminder` and `prompt`, can use it. There is
   no new tool, route, or app view, and `text` stays a prompt or a note for
   the bot, never a command to execute.
2. **Syntax (drafted).** Exactly five fields with one space between them, at
   most 128 ASCII bytes: minute, hour, day of month, month, day of week.
   Lists, ranges, steps, month and weekday names, `0` or `7` for Sunday,
   `L`, `W`, and `#` are accepted. Seconds, a year, nicknames such as
   `@daily`, line breaks, and commands are not. The full reference is in
   [documents.md](../documents.md#cron-expressions). When both day fields
   are restricted, a day matching either one counts, as in common cron; a
   step such as `*/2` restricts its field, unlike in Vixie cron. An
   expression without a match up to the year 5000 is `invalid`.
3. **Time (drafted).** The first run is the first match strictly after the
   approval (in auto mode, after the call), by the database clock. Matches
   are wall times in `zone`; daylight saving follows the defaults of the
   `croner` library. With one minute and one hour, a time skipped by a clock
   change runs at the first moment after the gap, and a repeated time runs
   once, the first time. With a list, range, step, or `*` in either field,
   times in the gap do not run and repeated times run twice. The calendar
   rules of 0044 differ: they shift a skipped time by the gap and take the
   later of two repeated times.
4. **Missed runs (drafted).** As in 0044 item 8: what fell due while the
   engine was down or the chat was busy is delivered once, late, and the
   next run is the first match strictly after now.
5. **Exact spacing stays with `interval` (drafted).** Cron describes
   calendar times, not distances. "Every 3 days" is `interval` with
   `every_seconds` 259200; a day-of-month step such as `*/3` starts again on
   the 1st of each month.
6. **Storage and answers (drafted).** Migration `0069` adds the text column
   `cron` to `croffle.schedules`, set exactly when the rule is `cron`. Such
   a row always has `wake` `true`, for a reminder and a prompt alike, and
   has neither an interval nor a stored wall time. A schedule answer carries
   `cron`, the expression as given, only for these schedules; `at` is the
   next local time and `every_seconds` `null`.
7. **What stays.** Creation follows the bot's "Schedules" approval; the
   limits of 64 schedules per chat and 4 automatic turns at once, the ban on
   changing schedules in automatic turns, delivery at most once, and
   deletion on revoke do not change.
8. **Libraries (drafted).** `croner` parses expressions and finds the next
   match, with `chrono` and `chrono-tz` for time zones, instead of a parser
   of our own.

## Alternatives considered

- More fixed repeat rules, such as a list of weekdays: not chosen; the user
  asked for cron, and each rule would cover one case only.
- Cron jobs that run shell commands: not chosen (drafted); a command would
  run without the bot and need its own permissions and approvals. A prompt
  can already ask the bot for the same work under its usual rules.
- A page in the app to manage cron jobs: not chosen (drafted); schedules
  have no app view so far, and this change stays small.
- Seconds and nicknames: not chosen (drafted). The worker looks every 5
  seconds, and nicknames only repeat what five fields can say.
- Computing the next match in PostgreSQL like the other rules: not chosen
  (drafted); it has no cron parser of its own, and an extension would be one
  more requirement on the database.

## Consequences

- One line covers most calendar routines, and the user can ask in ordinary
  words; the bot writes the expression.
- Every run, of a prompt or a reminder, is a model call on the bot's
  accounts without the user present. `* * * * *` can start up to 1440 a day.
  In the default auto mode it is stored without asking.
- A valid expression can still mean something else than the user wanted,
  most easily when both day fields are set or a step is taken for a
  distance. The approval shows the expression and zone but no computed time,
  and the answer shows only the next run.
- `chrono-tz` brings its own copy of the time zone rules, next to
  PostgreSQL's. When a country changes its clocks, both have to be updated,
  or cron schedules and the other rules can differ by the change. A zone
  known to only one of them is `invalid` for a cron schedule.
- Older engines cannot deliver these schedules; stop them before the first
  cron schedule is made.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether cron jobs should also run shell commands, or get an app view.
- Whether an approval should show the next few runs or a description in
  words next to the expression.
- Whether frequent runs need a limit or an end (also open in
  [0110](0110-schedules-repeat-from-every-minute.md)).
