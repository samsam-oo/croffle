# 0329 — Schedules in a new chat

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 8, `new_chat` in the chats of channels and connected apps
  too.
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): when
  scheduling an automation, a flag must choose between the existing chat and a
  new chat that is created and proceeds automatically.
- Details drafted by an agent, not approved individually: everything else
  below, above all a new chat for every run instead of one for the schedule
  (item 1), the limit (item 6), and which chats may not use it (item 8).
- Amends, in part (their texts are not changed beyond a note in 0044):
  - [0044](0044-scheduled-reminders-and-prompts.md) items 1, 2, 4, 5, 7 and
    11: a prompt may run outside its original chat, the approval says so, and
    a run's chat reaches its schedule;
  - [0120](0120-cron-expressions-for-schedules.md): prompts no longer run in
    the same chat only;
  - [0286](0286-cancel-reminders-of-finished-work.md) item 4: the turn that
    may cancel its schedule can be in another chat;
  - [0295](0295-schedules-bring-archived-chats-back.md) item 1: a run in a new
    chat does not bring the original chat back.
- Unchanged: the default, reminders, times, approvals, tool permissions, at
  most one delivery per occurrence, and revocation.

## Context

A schedule always ran in the chat it was made in. A daily summary then mixes
with the conversation there, makes its context longer, and waits while that
chat is busy. Independent runs are easier to read and answer one by one.

## Decision

1. **The flag.** `new_chat` in `/schedule create`, in every Schedule answer,
   and in `op` `schedule` of `POST /api/ai/dreams`. It is `false` unless given:
   the existing chat, as before. With `true` every run opens a chat of its own
   and goes on there, also for a schedule that runs once. Only for prompts; a
   reminder checks back on its own chat (`invalid`). The bot sets it only when
   the user asks for a new or separate chat. An approval says where the prompt
   will run.
2. **The chat.** The same bots as the original chat, answered by the bot that
   made the schedule, in the same folder. When that folder or one around it is
   archived, the chat is at the top level. The title is the start of the prompt
   on one line and the local time the run was due, `· MM-DD HH:MM`, within the
   80 characters of any title, or "Scheduled" with that time when the start
   makes no valid title.
3. **All or nothing.** One transaction creates the chat, stores the prompt and
   the start of its turn, moves the schedule on, and tells devices to read the
   chat list again. If anything fails, no chat stays and the run is still due.
4. **The original chat** gets no event, is not brought back from the archive,
   and may be busy.
5. **One run at a time.** The next run waits while the last one goes on.
   Stopping, limits, restarts and revocation work as for other automatic
   turns. The model is told that the chat was opened for this run and does not
   hold the earlier messages.
6. **Room for people's chats.** Chats are never deleted, and a workspace lists
   at most 4096. With fewer than 1024 places left, runs happen in the original
   chat, exactly as without the flag. The approval mentions it.
7. **Turning it off from a run's chat.** While a schedule repeats, `list` and
   `cancel` in a chat it opened reach it, for the bot and for
   `POST /api/schedules`, and nothing else of the original chat. A run may
   cancel its own schedule. The original chat alone counts it towards 64.
8. **Which chats.** `forbidden` in the chat of a channel connection or of a
   connected app. A run in a private chat would have rights those do not have.
9. **Inbox.** A failed run can never be followed by a success in its own chat.
   The start of the next run therefore resolves the failure of the last one.
   Replies are separate items, one per chat.
10. **Storage.** Migration `0143` adds `schedules.new_chat` and
    `sessions.schedule_id`, the repeating schedule that opened a chat. The link
    is cleared when the schedule is gone.

## Alternatives considered

- **One new chat for the whole schedule.** Not chosen: later runs would again
  share a growing context; the user can already get it by making the schedule in
  a new chat.
- **A new chat by default.** Not chosen: it would change what existing requests
  do and fill the chat list.
- **Skipping or failing runs when room is short.** Not chosen: a routine would
  stop without a word.
- **Deleting or archiving the chats of old runs.** Not chosen here: chats are
  never deleted today, and the user may still want to read or continue them.
- **Letting runs overlap.** Not chosen: a slow run of a frequent schedule would
  take all four places for automatic turns.

## Consequences

- A frequent schedule fills the chat list: one that runs every minute opens up
  to 1440 chats a day, until item 6 applies. The bot is told to warn about it.
- The text has to stand on its own. A prompt that refers to "the above" fails
  in a new chat.
- Each chat has its own alert setting. Muting the original chat does not mute
  the runs; the switch for scheduled replies does.
- Once a schedule is gone, nothing links the chats it opened to it or to each
  other.
- A schedule cannot be switched between the two. Cancel it and make it anew.
- Not tried with a real AI CLI.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether chats of old runs should be archived or deleted after some time.
- Whether runs should follow the alert setting of the original chat.
- Whether the 1024 places are the right reserve, and whether the app should
  say that a run fell back to the original chat.
