# 0110 — Schedules repeat from every minute

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the user asked (summarized) that the shortest
  interval of a recurring schedule be lowered from 15 minutes to 1 minute.
  Drafted for this change and not approved by the owner: that reminders and
  prompts share the new minimum, and that no other limit is added for short
  intervals.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Amends, in part: [0044](0044-scheduled-reminders-and-prompts.md)
  (proposed) item 3 and Consequences, only the minimum of `every_seconds`
  (its text is not rewritten beyond a note). This does not accept 0044 or
  any other part of it.

## Context

[0044](0044-scheduled-reminders-and-prompts.md) drafted 15 minutes (900
seconds) as the shortest `interval`, because each occurrence of a prompt is
a model call without the user present. Checking on something every few
minutes was therefore not possible with one schedule.

## Decision

1. **From one minute (user-directed).** With `repeat` `interval`,
   `every_seconds` is 60 to 31536000, both included. A smaller or larger
   value is `invalid` as before.
2. **Both kinds (drafted).** The range is the same for a `reminder` and a
   `prompt`. Migration `0062` widens the check on `croffle.schedules` to
   it.
3. **What stays.** The default `once`, the calendar repeats, `at` and
   `after_seconds`, approvals, the limit of 64 schedules per chat, delivery,
   skipping of missed repetitions, and the limit of automatic turns do not
   change. Existing schedules keep their interval.

## Alternatives considered

- Keeping 15 minutes: not chosen; the user asked for 1 minute.
- A longer minimum for prompts and waking reminders than for text without
  AI: not chosen (drafted); every new reminder wakes the AI since
  [0045](0045-check-back-reminders-and-work-between-bots.md), so it would
  leave the request unmet.

## Consequences

- One schedule can start up to 1440 AI turns a day, each using the bot's
  account quota without the user present, until it is cancelled or the
  approving device is revoked. In the default auto mode it is stored
  without asking.
- Delivery stays approximate: the worker looks every 5 seconds and waits
  while the chat is busy. When turns take longer than the interval,
  repetitions are skipped, not queued, and the next turn can start soon
  after the last one ends.
- The chat's history grows faster with a short interval.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether short intervals need a limit on turns or a time after which they
  end by themselves.
