# 0295 — Schedules bring archived chats back

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner
- Owner direction in chat, 2026-12-29 (summarized from Korean): when a
  schedule runs in an archived chat, the chat is unarchived automatically.
- Details drafted by an agent, not approved individually: everything else
  below, above all what happens in an archived folder (item 3).
- Amends, in part (their texts are not changed beyond a note):
  - [0044](0044-scheduled-reminders-and-prompts.md) item 7: delivery also
    brings the chat back;
  - [0057](0057-archived-chats-in-settings.md) items 4 and 6 and its
    consequences: "Restore" is no longer the only way back, and a scheduled
    turn in an archived chat no longer stays out of sight.
- Unchanged: archiving neither pauses nor cancels a chat's schedules.

## Context

Archiving hides a chat but its schedules go on. A reminder or a scheduled
prompt then ran where nobody saw it, at the cost of a model call each time.
The chat could only be found in Settings → Other → Archived chats.

## Decision

1. **When.** The transaction that stores the event of a due schedule (a
   reminder, a check-back or a scheduled prompt) also clears the chat's
   `archived` flag. One that is not due, was cancelled, waits for a busy
   chat, or may not run (its device revoked, no bot to answer) changes
   nothing. Neither does the turn's outcome: a failed turn leaves the chat
   visible.
2. **Which chats.** Direct and group chats, and every other chat that can be
   archived by hand, such as an imported one. A chat that only holds a
   channel's conversation is in no list and stays as it is.
3. **In an archived folder**, at any depth, the chat moves to the top level.
   The folder stays archived, with everything else in it. A chat archived on
   its own in a visible folder stays in that folder.
4. **What stays.** The chat's pin, title and place in the shared order.
   Moving out of a folder this way doesn't count as moved by hand, so Organize
   may file the chat again.
5. **Telling devices.** The usual `chat_tree` event comes just before the
   schedule's own event, from the schedule's approving device, and only when
   something changed. Open apps then read the list again, as after any change.
6. **At the same moment.** Delivery takes the chat list's lock first, then
   the device, the chat and the schedule. An archive request therefore comes
   either before, and the chat is brought back, or after, and it stays hidden
   until the next occurrence.

A repeating schedule brings the chat back at every occurrence. To keep the
chat archived, cancel the schedule.

## Alternatives considered

- **Restoring the folder.** Not chosen: it would also reveal chats that have
  nothing to do with the schedule.
- **Clearing only the chat's flag in an archived folder.** Not chosen: the
  chat would stay hidden. The app has no precedent to follow; its archive
  lists only the folder, and restores only that.
- **Pausing or cancelling schedules when a chat is archived.** Not chosen:
  the owner asked for the opposite.
- **Unarchiving in the app when the event arrives.** Not chosen: no app may
  be open, and several would each send the change.
- **Doing the same for bot work and notices between chats.** Not part of the
  request; notices never reach an archived chat
  ([0278](0278-notices-between-chats.md)).

## Consequences

- A chat archived to get rid of it returns while it has a schedule. Nothing
  says so when archiving.
- A chat that came out of an archived folder doesn't return there when the
  folder is restored.
- As after "Restore", a visible private direct chat may again be recalled in
  other chats and get notices ([0263](0263-recall-notes-and-other-chats.md),
  [0278](0278-notices-between-chats.md)).
- Every delivery waits for a change of the chat list under way, and the other
  way round. Both are short.
- No migration, route, or change of the app.

## Open questions

- Whether this ADR is accepted, item 3 included
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether archiving a chat with schedules should say so or offer to cancel
  them.
- Whether a report of delegated bot work should bring its chat back too.
