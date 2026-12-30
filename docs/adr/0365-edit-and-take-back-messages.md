# 0365 — Edit and take back messages

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): a sent message
  can be edited and a chat can be rewound to before one. The owner approved a
  picture of it. Editing sends the message again with the new text, and what came
  after it goes. Rewinding removes the message too and puts its text back into the
  message field; it alone asks first. Only the conversation goes back: files and
  sent messages stay. Undo until the next message is sent.
- Drafted for this change and not approved individually: everything else below.
- Amends in part (proposed unless noted, their texts unchanged):
  [0003](0003-transport-and-wire-format.md) (accepted), what a replay returns;
  [0191](0191-context-compaction-in-direct-chats.md), when a provider session is
  resumed; [0362](0362-reply-to-a-message.md), a message can now go.

## Context

A wrong or unclear request stayed in the chat and in the bot's context. The log
only grows (0003), on purpose: every device replays it. So taking back cannot mean
deleting, and more than a hundred places read the log: replay, history, search,
previews, the Inbox, notifications, recall, learning, summaries and the bot's
tools. One of them forgotten would show or repeat what the user took back.

## Decision

### The log

1. **Taking back is an event.** `chat_rewound` says from which message on and how
   many. Nothing is deleted and no event is changed. `chat_restored` undoes it.
2. **What shows is a view.** The table is now `croffle.event_records`, and
   `croffle.events` is a view of what was not taken back (migration `0167`), like
   the chats and bots since `0123`. So every reader, also one written later,
   leaves it out without knowing of it. A mark beside each event
   (`hidden_by`) follows from the events above; the trigger still refuses every
   other change.
3. **Turns go with the message they answer,** not with their place in the log.
   A reply to an earlier message stays also where it was written later. A reply that
   had taken the message in while it ran ends there: a copy of its ending with the
   text up to that point takes its place.
4. **Devices read the chat again** when either event comes.

### What happens around it

5. **A running reply is stopped first,** in the way "Stop" does, for at most 15
   seconds. Then the chat is held while the messages go, so that nothing starts in
   between. Messages that waited behind go too and are never answered.
6. **Nobody takes back what they did not see.** The device tells up to where it
   knows the log. If someone wrote in the chat after that, the engine refuses.
   Of two devices that take back at once, the second is refused.
7. **Open cards** (approvals, questions) in that part are closed, for good.
8. **Work already begun goes on:** background commands, work of other bots,
   schedules, notices already sent. While the messages that began it are taken
   back, its end starts no turn in the chat; a schedule still runs. The app still
   shows such a command, can stop it and says how it ended
   ([0366](0366-background-commands-in-the-app.md)). What a command begun before
   that part told of itself stays.
9. **What else stays:** files, sent messages, the notes of the chat, what the bot
   learned, usage, and notifications already shown.

### The bot

10. **A new provider session.** One that saw the messages is not resumed. The next
    turn starts a new one with what is left, as after a lost session. A local
    summary that covers any of it is dropped. The tool `/history` no longer finds it.
11. **No use of the CLIs' own ways back.** Neither CLI was verified to go back to a
    chosen message, and croffle does not store where in their sessions one is.

### In the app

12. **Edit is a rewind and then a normal message** with the new text, its pictures and
    files, and what it answered. If sending fails, it stands as unsent.
13. **Undo is for a rewind only,** and until anything new is said in the chat, also by
    a schedule. An edit has sent the next message already. It shows on every device
    and after a reload. The old provider session then fits again and is resumed.
14. **Only the user's own messages** in chats with bots, groups included. Not node
    commands, chats of a connected app, channel conversations or friends' rooms: there
    someone else has the messages too.

## Alternatives considered

- **Delete the events.** Not chosen: devices that were away would keep them, and
  there would be no undo.
- **A filter in every reader.** Not chosen: a reader forgotten is a leak.
- **A table of hidden ranges** joined by the view. It would leave the rows of the log
  untouched, but a range does not tell what belongs to a message (item 3), and
  the join would slow every "newest event" query.
- **Also restore files.** Not chosen by the owner.
- **Hide the messages while the reply still runs.** Faster, but the reply would write
  into a chat that no longer has its question.

## Consequences

- The next turn after an edit or rewind writes the prompt cache anew and costs
  accordingly. The new session gets up to about 48 KiB of the messages left and has to
  read the rest with `/history`. It does not know what files changed.
- **What was taken back is still stored,** in PostgreSQL, in its backups, in the CLIs'
  own session files and at the AI provider. It is no way to remove a password.
- A typed node action that still runs shows its outcome in the chat, although its
  message is gone.
- Foreign keys, indexes and triggers on the log must name `croffle.event_records`.
- Needs a new engine image, which holds the app. An older app shows the messages until
  it is reloaded.
- **Not verified:** a real AI model, a real phone and a screen reader.

## Open questions

- Whether notes the bot kept in the chat in that part should go back too.
- Whether there should be a way to delete messages for real.
