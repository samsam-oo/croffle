# 0044 — Scheduled reminders and prompts

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 6, automatic turns may create and cancel schedules, within
  limits.
- Date: 2026-12-20
- Deciders: project owner
- Builds on: [0039](0039-agent-history-task-skill-and-node-tools.md)
  (agent tool grammar; it left reminders and routines out of its
  tranche) and [0037](0037-send-during-a-reply-and-paged-history.md)
  (one reply at a time per conversation, `ai_started` naming what it
  answers); neither changes.
- Note: on 2026-12-20, after the agent tools of 0039, the user asked
  for reminders, scheduled execution, and recurring automation routines
  as the second phase (summarized). Everything below (one shared agent
  tool, storage in PostgreSQL, no new app view, no push or other
  delivery destination, op names, fields, limits, approval, delivery,
  and missed-occurrence rules) is drafted for this change and not
  approved by the owner.
- Amended in part by: [0046](0046-automatic-approval-by-default.md)
  (proposed), only where item 4 makes every `create` wait for a live
  approval and item 7 and Consequences have a scheduled turn's risky
  actions wait for one: both hold with `CROFFLE_APPROVAL_MODE=manual`.
  In the default `auto` mode a `create` is stored at once, still bound
  to an approved row naming the turn's device, and a scheduled turn's
  risky actions run unattended. Item 6 (no create or cancel in a
  scheduled turn) stands, as does the rest of this ADR.
- Amended in part by: [0047](0047-chat-explorer-and-group-chats.md)
  (proposed): `/schedule` is refused in group chats, so schedules belong
  to direct chats only. The rest of this ADR stands.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): `/schedule` works in group
  chats as in direct chats; a schedule is delivered in its group and
  runs as the bot that created it.
- Amended in part by:
  [0110](0110-schedules-repeat-from-every-minute.md) (proposed; asked for
  by the user on 2026-12-22), only the shortest `interval` in item 3 and
  Consequences: 1 minute (`every_seconds` from 60) instead of 15. The rest
  of this ADR stands.
- Amended in part by:
  [0120](0120-cron-expressions-for-schedules.md) (proposed; cron jobs asked
  for by the user on 2026-12-22), only by one more repeat rule, `cron`, in
  items 3, 5, and 8. The rest of this ADR stands.
- Superseded in part by:
  [0286](0286-cancel-reminders-of-finished-work.md) (proposed), only item 6:
  the turn of a repeating schedule may cancel that schedule.
- Amended in part by:
  [0295](0295-schedules-bring-archived-chats-back.md) (proposed), only item 7:
  delivery also brings an archived chat back into the list.
- Amended in part by:
  [0329](0329-schedules-in-a-new-chat.md) (proposed), items 1, 2, 4, 5, 7
  and 11: a prompt may open a new chat for each run (`new_chat`).

## Context

The agent could keep tasks (0039) but nothing ran at a later time:
a task is a list entry, and a turn exists only while a device's message
is answered. [0001](0001-product-scope-and-architecture.md) names
routines as engine work, but none existed and the routines list has no
place in the UI ([0013](0013-design-system.md)).

Forces: a schedule acts later without the
user present, so it must not let untrusted text the agent read create
standing work, and it must not bypass device revocation, approvals, or
permissions; events carry no time; the engine may be stopped when
something is due; more than one engine process may share the database.

## Decision

1. **One agent tool `/schedule` (drafted).**
   Like the tools of 0039: one strict JSON object, sent only by the
   agent as its `croffle` tool action; the bot and session are those of
   the running turn and cannot be named. Ops: `now`, `create`, `list`,
   `cancel`. The reference is in
   [docs/documents.md](../documents.md#agent-tool-schedule).
2. **Two kinds.** A `reminder` posts its text in the original chat as a
   `reminder` event, without AI. A `prompt` posts its text as a
   `scheduled` event and then runs a normal AI turn of that chat on it.
   The text is 1 to 2048 bytes of UTF-8.
3. **Timing.** `at` is a local wall time `YYYY-MM-DDTHH:MM:SS` in an
   IANA zone (`zone`, UTC by default, checked against PostgreSQL's
   time zone names); `after_seconds` (1 to 31536000) counts from the
   approval; exactly one of the two is given. `repeat` is `once`
   (default), `daily`, `weekdays` (first date Monday to Friday),
   `weekly`, or `interval` with `every_seconds` (900 to 31536000), each
   with either start. Calendar repeats keep the original wall time and,
   for `weekly`, the weekday; `interval` adds absolute time to the
   original due time. A wall time that does not exist is refused for
   `at`; on a repeating day it fires shifted forward by the gap; an
   ambiguous one means the later instant.
4. **Approval for every create.** The agent creates a schedule only on
   the user's explicit request (built-in guidance), and the engine makes
   every `create` wait for a live approval bound to the turn whose text
   shows the kind and its effect, the exact text, the timing, the zone,
   and the repeat rule. On
   approval one transaction checks the turn, the requesting and the
   deciding device, and the session, refuses an `at` that has already
   passed (`invalid`) and a 65th active schedule in the chat
   (`limited`), and stores the row. `cancel` needs no approval; a
   schedule of another chat answers `invalid`.
5. **Storage.** Migration `0024` adds `croffle.schedules`, active
   schedules only: the session, the approving device, the approval, the
   kind, the text, the next due time, the zone, the repeat rule, and for
   calendar repeats the original wall time. A finished or cancelled
   schedule is deleted; there is no history table. At most 64 per chat.
6. **No schedule work in automatic turns.** A scheduled turn may use
   `now` and `list` but `create` and `cancel` answer `forbidden`, so a
   schedule cannot extend or replace itself.
7. **Delivery.** A worker in every engine process checks every 5
   seconds. Each occurrence is claimed in one transaction that locks the
   row (`SKIP LOCKED`), rechecks that the approving device is active,
   moves the due time to the next occurrence or deletes the row, and
   appends the visible events, so it is delivered at most once. A
   prompt also takes the session's reply lease; while the conversation
   is busy it waits for a later pass, outside the queue of 0037 and not
   counted toward its limit, and consumes nothing until its turn starts.
   The turn's `ai_started` text is the `scheduled` event's cursor; there
   is no `user` event. It runs on the bot's default model order, with
   the approving device as actor and the usual tool rules and
   approvals, and the model is told the prompt is scheduled, not a new
   user message. A turn that fails or is stopped is not retried. At most
   4 scheduled turns run at once per engine process.
8. **Missed occurrences.** Whatever fell due while the engine was down
   or the chat was busy is delivered once, late; the next due time is
   the first occurrence strictly after now on the original grid, so
   missed repetitions are skipped, not replayed, and times do not drift.
9. **Revocation.** Revoking the approving device deletes it
   ([0042](0042-device-list-details.md)) and, by foreign key, its
   schedules. A due occurrence whose device is no longer active is not
   delivered.
10. **History.** `/history` shows finished replies of scheduled turns
    with `reply_to` `null`; `scheduled` and `reminder` events are not in
    `/history` or the idle review.
11. **Direct list and cancel.** `POST /api/schedules` lets an active
    device (not a node) list or cancel one session's schedules with the
    same answers as the tool, also when the AI is unavailable. It never
    creates one. The wire protocol is unchanged: event kinds are open
    strings.
    Stopping a running scheduled turn uses the existing Stop; cancelling
    a schedule stops only later occurrences.

## Alternatives considered

- Tasks with a due date: not chosen (drafted); a task is a document and
  list entry, and documents carry no execution rules or approvals.
- A schedule without approval, or approved once per bot: not chosen
  (drafted); text the agent read could then create standing automatic
  work.
- Replaying every missed repetition after downtime: not chosen
  (drafted); a stopped engine would flood the chat and the account.
- A synthetic `user` event for a scheduled prompt: not chosen (drafted);
  the user did not send it at that time.
- An app view, OS push, or channel delivery: not chosen (drafted); kept
  out to keep this change small.

## Consequences

- Reminders and routines work end to end in the chat where they were
  asked, on every device that sees that chat; nobody is notified outside
  an open app. Without new UI the app shows `reminder` and `scheduled`
  events as its generic small event line (kind and text), and a
  scheduled turn's reply like any reply.
- Each prompt occurrence is a real model call on the bot's accounts,
  without the user present. An interval of 15 minutes is the floor.
- A schedule acts with the approving device's authority until it ends,
  is cancelled, or that device is revoked; risky actions still wait for
  a live approval.
- Delivery may be up to a pass late, or later while the chat is busy or
  the engine is down; the at-most-once claim means a crash right after
  it loses that occurrence rather than repeating it.
- Not verified: any real Codex or Claude Code run of a scheduled turn.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- An app view for schedules, creating or editing them from a device,
  OS push, and channel delivery.
- Whether a busy chat should delay a prompt indefinitely, and whether a
  missed occurrence should be dropped after some age.
