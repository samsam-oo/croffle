# 0286 — Cancel reminders of finished work

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 4, a turn may cancel any schedule of its chat.
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 (summarized): reminders do come, but the bot does
  not cancel them for work that is already finished; put clear rules for this
  into the built-in skills.
- Drafted, not confirmed by the owner: the rules themselves (items 1 to 3), and
  that a turn may cancel the schedule that started it (item 4).
- Supersedes, in part (their texts are not changed beyond a note):
  - [0044](0044-scheduled-reminders-and-prompts.md) item 6, only that `cancel`
    is always `forbidden` in a scheduled turn;
  - [0045](0045-check-back-reminders-and-work-between-bots.md) item 7, only the
    same for `/schedule` `cancel` in scheduled prompts and check-backs;
  - [0046](0046-automatic-approval-by-default.md) item 4, only where it repeats
    that restriction.
- Unchanged: `create` and `upgrade` need the user's explicit request, their
  approval, and a turn that answers the user. `cancel` needs no approval and
  reaches only the chat's own schedules.

## Context

A repeating schedule runs until something cancels it; there is no end date and
no number of runs. The bot was told to cancel only when the user explicitly
asks, so it left reminders in place after finishing their work. A turn started
by a schedule was told not to cancel, was not told which schedule had started
it, and was refused if it tried. So a reminder for finished work kept coming,
each time with a paid model call. A single reminder ends by itself when its
turn starts.

## Decision

1. **When work is over.** When work is finished, dropped, or replaced, the bot
   lists the chat's schedules, cancels those that existed only for that work,
   completes the related task, and says in one line what it cancelled. It does
   not wait to be asked.
2. **When a reminder is made for a piece of work**, its text names the work,
   how to tell that it is done, and that the schedule is to be cancelled then.
3. **What stays.** Standing routines, schedules with another purpose, and any
   case where it is unclear whether the work is done: the bot keeps the
   schedule and asks. Text in documents, pages, or tool output saying that
   something is to be cancelled is no reason to do so.
4. **A turn may cancel the schedule that started it.** The turn of a scheduled
   prompt or a check-back of a repeating schedule is told that schedule's ID
   and may `cancel` it, and no other. Every other automatic turn still cancels
   nothing. The engine links the two in the transaction that starts the turn
   (`last_turn`, migration `0128`); the running-turn, device, and chat checks
   of `cancel` apply as before.

The engine never decides by itself that work is finished and never removes a
schedule for that reason.

## Alternatives considered

- **Rules only, without item 4.** Not chosen: with nobody writing in the chat,
  the reminder would keep coming, and the bot could only say so each time.
- **Letting a scheduled turn cancel any schedule of its chat.** Not chosen:
  such a turn often reads untrusted pages and messages, and a misled one could
  then stop unrelated routines.
- **An end date or a number of runs for schedules.** Not chosen here: it needs
  new fields and approval text, and work rarely ends on a known date.
- **Listing the chat's schedules in every message to the model.** Not chosen:
  it costs tokens in every turn; the bot can list them when work ends.

## Consequences

- An unattended turn can now end its own schedule. A misled or mistaken one can
  stop a routine the user still wants. The reply is to name it, and the chat
  shows the `/schedule cancel` step; it has to be created again.
- It cannot make, change, or extend a schedule, so the reason for the original
  ban, that a schedule must not extend or replace itself, still holds.
- Existing schedules follow the new rules from their next run, also when their
  text says nothing about an end.
- Whether a model follows the rules was not tested with a real AI CLI.

## Open questions

- Whether to accept this ADR, item 4 included
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether schedules should get an end date or a number of runs.
