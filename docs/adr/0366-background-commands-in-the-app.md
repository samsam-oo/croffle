# 0366 — Background commands in the app

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): the app shows
  that background commands run. The owner approved a picture of it: a strip
  above the message field with their number and time that opens to a list, on
  phones as a sheet from below; a log and Stop for each; a line in the chat
  where one ended; a blue ring on the chat's picture with "2 tasks running" in
  the chat list, and the ring on a closed folder; icons for running, done,
  failed and unknown. The owner decided that the app has a Stop button and that
  the bot gives each command a short name.
- Drafted for this change and not approved individually: everything else below.
- Amends in part (proposed, text unchanged):
  [0303](0303-background-commands.md) item 7, what the event log holds, and its
  open question about a list with a Stop.

## Context

A command of `/job` runs for up to 7 days. The app showed only the call that
started it and, if the bot had not read the end, one line when it ended. Nobody
could tell that something still ran, look at its output, or end it without
asking the bot.

## Decision

### Names

1. **`/job start` takes `name`**, what the command is for in a few words and in
   the user's language. It is optional: a chat that began before this change
   doesn't know of it. Without a name, and for older rows, the app shows the
   first part of the command.
2. **A name is untrusted text.** Control and direction characters are dropped,
   white space becomes single spaces, and it is cut at 60 characters. One that
   looks like a credential refuses the start. The app shows it as plain text.
3. **The approval doesn't show the name.** It is the bot's word for the
   command, and what is approved is the command.

### Events

4. **`job_state`.** The engine writes one when a command runs, is being
   stopped, or ended, in the transaction that changes its row. Its text is
   `{"id","state","name"?,"started","ended"?}` with times in Unix milliseconds.
   `state` is `running`, `stopping`, `succeeded`, `failed`, `stopped` or
   `lost`. `job_done` stays as the cause of the automatic turn.
5. **The name is in the event, nothing else of the command is.** The log is
   kept while the row goes after a week, so an old chat can still say what
   ended and how long it took. A name is the bot's own words, like its reply
   and the briefs between bots that the log has too. Where there is no name the
   event has none: the first part of the command is given only by the API.

### What a device can do

6. **List, log, stop.** `GET /api/jobs` answers what runs in all chats,
   with `session_id` the newest 50 commands of that chat. `GET /api/jobs/{id}`
   adds the command and at most 12 KiB of the latest output, from the node or
   as stored. `POST /api/jobs/{id}/stop` stops it. All need an active device of
   the account and leave out chats that only a channel uses.
7. **The same rule for output.** Output shaped like a credential is withheld,
   as from the bot. The app tells apart that there was none, that it was
   withheld, and that it is gone, a day after the end.
8. **Reading a log in the app is not reading by the bot.** The end still starts
   its turn.
9. **Stop in the app starts no turn.** It takes the path of `/job stop`, so it
   works on an offline node as soon as that is back. The reason is `user`, which
   the bot sees when it asks. If the command ended by itself first, or its node
   no longer knows it, that end counts and the bot hears of it.

### In the app

10. **The strip** shows while something runs in the open chat, with the time of
    the one that has run longest. The list also has those that ended since that
    one started.
11. **The line of the end** stands where the command ended, for every end, also
    one the bot read or the user caused. The `job_done` that follows is not
    drawn again. Alone, as in older logs, it is drawn the same way.
12. **The log** opens over the chat and is asked for again every 2 seconds while
    the command runs and the log is open.
13. **The ring is not the moving character.** The character moves while the bot
    replies. When only commands run it rests, and only the ring turns. With
    reduced motion the ring stands still.
14. **Which chat.** A command belongs to the chat its bot started it in. Work
    delegated by another bot runs in the chat of the bot that does it, so the
    strip, the ring and the line are there and not where the work came from. In
    a group chat the strip has the commands of all its bots, and it and the
    lines of their ends name the bot of each. An archived chat keeps its
    commands; Settings > Archived chats shows no ring. Channel chats aren't in
    the app, and neither are their commands.
15. **Light lists.** The page asks once for what runs, at most 4 commands per
    bot, and then follows the events. A row gets only the number of its chat.

## Alternatives considered

- No names in the log: the line of an old chat would be only a number once its
  row is gone, or the rows, with the first part of commands, would have to be
  kept for good.
- The number of running commands in the list of chats: every page would load it
  with each change of that list, and it would be a second source beside the
  events.
- Streaming output as events: private output in the log, and a lot of it.
- A turn after Stop in the app: the user knows, and a reply costs tokens.

## Consequences

- Names stay in the event log and its backups and go to every active device of
  the account. The bot is told not to put anything private in them.
- After Stop in the app the bot doesn't know until it asks with `/job`.
- A command that a chat from before this change started has no name.
- A start that the node did not answer failed for the bot and writes no event.
  If it had begun after all, it is stopped, and is only in the list of its chat.
- The line of an end stays for good, but its log is gone a day after the end,
  and the command a week after it.
- Migration `0169`.

## Open questions

- Whether a command should be named again while it runs.
- Whether the bot should hear of Stop in the app with the next message.
