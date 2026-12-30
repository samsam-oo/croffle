# 0353 — Background commands for days

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending)
- Owner direction in chat, 2026-12-30: background commands should be able to
  run for more than an hour.
- Drafted, not agreed individually: the default of 24 hours, the most of 7
  days, whole hours, the time a node remembers an ended command, and what
  happens on older nodes.
- Amends [0303](0303-background-commands.md) (proposed): the 60 minutes of
  item 2 and the hour the node keeps the output.

## Context

The node kills a command started with `/job` after 60 minutes. Training runs,
large downloads, long test suites and data jobs take longer. Everything else
about such a command already has no end of its own: its row in the engine is
only deleted after the command ended, and passes, the grant checks and the
turn at its end don't depend on how long it ran.

## Decision

1. **A time limit per command.** `/job start` takes `hours`, a whole number
   from 1 to 168. Without it a command has 24 hours. The node kills it then,
   as before with the state `stopped` and the reason `time_limit`.
2. **There is always a limit.** A command nobody remembers ends after 7 days
   at the latest, and by default after one. Runs that take longer are what a
   service manager on the node is for.
3. **The approval shows it.** The request for an approval has `hours`, given
   or not, and the card says "for up to 24 hours".
4. **The node remembers an ended command for a day**, not an hour. The engine
   asks for the end over the link. If the link is down when a long command
   ends, an hour is easily missed and the command would be reported as lost.
   A day is also how long the engine keeps the output. At most 64 ended
   commands are remembered, as before.
5. **Older nodes and engines.** `shell_start` takes the limit as `seconds`.
   - A node from before it refuses the unknown argument before it starts
     anything. The engine then asks again without it, and the node allows its
     60 minutes. The answer to the bot has `"hours":1` and a note, so the bot
     can stop the command and ask for an update.
   - An engine from before it sends no `seconds` and tells its bots 60
     minutes. A newer node keeps to that.
6. **Unchanged:** 4 commands per bot and 8 per node at a time, 64 KiB of
   output on the node, and the stop when the device, grant, chat or bot is
   gone.

## Alternatives considered

- No limit: a forgotten command would hold one of the bot's four places and
  the node's resources until the node program ends.
- Keeping 60 minutes as the default: a bot often can't tell how long a build
  takes, and losing its work after an hour is the reported problem. The limit
  guards against forgotten commands, for which a day is short enough.
- Asking the node for its tools before each start to learn whether it takes a
  limit: one more request for every start, instead of one only on older nodes.
- Refusing to start on an older node when the bot asked for more than an hour:
  the command may well end within the hour, and the bot knows at once.
- Storing the limit with the command, to name it when it was reached: a
  migration for one number that the answer to `start` already gave.

## Consequences

- One approval, or none in automatic mode, can keep a command running with the
  rights of the node's user for up to 7 days. Withdrawing the grant or
  revoking the device ends it as before.
- The limit counts while the node program runs. On most systems the time a
  computer sleeps doesn't count.
- A command still ends with the node program. An update or restart of croffle
  on the node, which a long command is more likely to meet, ends it, and the
  bot hears that it was lost.
- An approval shown in a page from before this change shows the request as
  JSON until the page is reloaded.

## Open questions

- Whether 24 hours and 7 days fit real use.
- Whether a command should survive an update of croffle on its node.
