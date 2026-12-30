# 0303 — Background commands

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 8, `start` in every chat, and its end starts a turn with
  every tool.
- Date: 2026-12-29
- Deciders: project owner (details pending)
- Owner direction, 2026-12-29: a bot can run a command in the background
  while its turn goes on. Everything else below, numbers included, is
  drafted, not decided by the owner. OpenMausBot is a methodology reference
  only, as in [0001](0001-product-scope-and-architecture.md); no code is
  taken from it.
- Extends [0039](0039-agent-history-task-skill-and-node-tools.md) and
  [0045](0045-check-back-reminders-and-work-between-bots.md).
- Amended in part by [0353](0353-background-commands-for-days.md) (proposed):
  a command may run for 24 hours, or up to 7 days when the bot asks for it,
  and the node remembers its end for a day.
- Amended in part by [0366](0366-background-commands-in-the-app.md)
  (proposed): item 7, the event log also holds the name and the states of a
  command, and the open question about a list with a Stop.

## Context

`/run` waits for its command and kills it after 10 seconds. A build, a test
suite or an install doesn't fit in that. A bot could not start one, let alone
do something else meanwhile and come back when it is done.

A longer limit for `/run` would hold the turn, its node task and its AI
process for as long. Leaving a process behind with `nohup` or `&` doesn't work
either, on purpose: what a command leaves in its process group is killed.

A command that outlives the call raises questions `/run` doesn't have. It must
be found again after a lost link or an engine restart. It must stop when the
access it was started with is withdrawn. And its end must reach the bot
without the bot asking all the time.

## Decision

1. **`/job`.** `start` runs a command on a node and answers an ID at once.
   `list`, `read` and `stop` work on the commands the bot started in this
   chat. `start` is decided like a `/run` with the same command: the same
   risk classification, approval category (`commands`), grants and
   credential guard.
2. **The node runs it.** The node has three new tools under the `shell` scope:
   `shell_start`, `shell_poll` and `shell_stop`. The command gets the same
   shell, folder, empty environment, closed stdin and process group or job as
   `/run`, and is killed as a whole. It may run for 60 minutes. The node keeps
   the last 64 KiB of output, and for an hour after the end. At most 8 run at
   a time per node and 4 per bot.
3. **The engine names it.** Each command has a random 128-bit name, chosen by
   the engine and stored before the node is asked. If the answer gets lost,
   the engine can still find and stop the command. A node doesn't know a name
   from before it was restarted, so a lost command is never taken for
   another one.
4. **What it survives.** The end of the turn, Stop, an engine restart and a
   lost link. It doesn't survive the croffle program on the node. It is then
   `lost`: nobody knows how it ended. While a node is offline, nothing is
   concluded.
5. **The end starts one turn.** If the bot hasn't read how the command ended,
   its chat gets one automatic turn as soon as it is free. The launcher of
   0045 starts it, with its limits and its lease. A `job_done` event comes
   first. The prompt quotes the command, the last 8 KiB of output and the
   user's request at that time, as untrusted data. As in any automatic turn,
   schedules and work for other bots are refused. `/run` and `/job` work.
6. **Withdrawn access stops it.** When the device it runs for, the bot's
   `shell` grant, the chat or the bot is gone, the engine stops the command
   on the node, and keeps trying until the node answers. `shell_stop` therefore
   needs no scope: it only takes away. A node whose link has no `shell` stops
   all of them by itself.
7. **Nothing private in the log.** Events hold `/job <op>`, `ok` or a fault
   code, and in `job_done` the ID and the outcome. Only the request for an
   approval shows the node and the exact command, since a device has to know
   what it approves. The table `croffle.background_commands` (migration
   `0134`) holds the command and the end of the output. The output is deleted
   after a day and the row after a week.
8. **Not where nobody would hear of it.** `start` is refused in chats of
   channels and connected apps. An automatic turn there answers nobody.
9. **Older nodes.** A node without the tools makes `start` fail with a text
   that says so. The command never runs in the foreground instead.

## Alternatives considered

- A longer or adjustable limit for `/run`: blocks the turn and one of the
  node's four task slots, and the command dies with the link.
- The node reports the end by itself: a new frame that older engines and
  nodes refuse. Asking every 5 seconds costs little and also notices a
  restarted node.
- The node picks the name: a start whose answer is lost would leave a
  command nobody can find.
- Commands that survive a restart of the node program: needs a supervisor
  outside croffle, and something would keep running after the program was
  stopped.
- Giving the turn to the bot only when it asks: the bot would have to poll or
  set reminders.

## Consequences

- A command can use the rights of the node's user for an hour instead of ten
  seconds. The approval, the grant and the limits are the same kind as for
  `/run`, and like `/run` it is not a sandbox. A process that leaves its
  group (Unix) or job (Windows) is not killed.
- If the node program is killed with `SIGKILL` or crashes, Unix does not end
  the commands with it. A service manager that ends the whole service does.
  Without one, such a command runs on unnoticed, without the 60-minute limit,
  and croffle reports it as lost.
- Stop in the chat ends the turn, not the command. The user asks the bot to
  stop it, or withdraws the node.
- The command and up to 12 KiB of its output are in the database for a while,
  readable by whoever can read the database.
- Withdrawn access takes effect on the node with the next pass, normally
  within 5 seconds. A node that is offline goes on until it is back.
- An automatic turn costs tokens. A command that ends while the bot reads it
  costs none.
- `cancel` of delegated work doesn't stop commands the other bot started.
- A command started inside another bot's assignment is not part of that
  assignment's result. The assignment ends without waiting for it, and its
  end is told only in the chat where it was started, not to the bot that
  delegated the work.

## Open questions

- Whether the app should list running commands with a Stop of their own.
- Whether the limits (60 minutes, 4 and 8 at a time, 5 seconds between
  passes) fit real use.
- Whether the end of a command in a channel conversation should be posted
  there.
