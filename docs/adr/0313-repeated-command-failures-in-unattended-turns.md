# 0313 — Repeated command failures in unattended turns

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29: cut token use and "match it
  the same as OpenMausBot". OpenMausBot is a methodology reference only; no
  code or wording is taken.
- From that reference: only shell commands count, only turns nobody watches
  are guarded by default, the bot is told at 5 identical failures in a row,
  the turn ends at 20, and a setting of 2 to 1000 or `off` changes that.
- Drafted, not decided: which croffle turns count as unwatched, what proves
  the same failure, how `/job` counts, the wording, the reused `runaway` code
  and the name of the variable.
- Extends (both proposed):
  [0156](0156-stop-replies-that-run-away-with-tool-calls.md) and
  [0158](0158-tool-call-bursts-and-chat-rendering.md). Their limits stay as
  they are, and this is one more reason to end a reply in the same way.
- Amended by
  [0390](0390-tool-calls-wait-instead-of-being-refused.md) (proposed, 2026-12-31): other faults in a row no longer end a reply.
- Unchanged: approvals, how many calls run at once
  ([0302](0302-parallel-tool-calls.md)), and how much of a command's output
  the bot gets.

## Context

0156 leaves failed commands out of its limits: searches and tests that fail
many times are ordinary work, and any answer ends a row of faults. So a bot
that repeats one failing command, slowly enough for the burst limit, goes on
for up to 200 calls. Each of them sends the whole conversation to the model
again. In a chat a person sees that and presses Stop. In a scheduled turn or
in work for another bot nobody does.

## Decision

1. **Which turns.** Those that no person's message started: scheduled prompts,
   check-backs, messages and assignments of other bots, reports on such work,
   notices, and the turn after a background command. A reply to a message in
   the app, in Discord or Slack, or from a connected app is not guarded: its
   sender waits for it.
2. **What counts.** The commands of `/run` and `/job start`, in the order in
   which they finish, also when several run at once. One adds to the row if
   the exact command, the node and the whole answer are the same as those of
   the command that finished before it. A `# <purpose>` line is no part of
   the command. Without a node in the call, it is the one node the command
   goes to.
3. **What does not add to the row.**

   | Outcome | Effect |
   |---|---|
   | Exit status other than 0, end by a signal, or an error of the node's tool, same as before | one more |
   | The same with another command, node or output | a new row of 1 |
   | Success, or a background command the node accepted | ends the row |
   | Output without a known status | ends the row |
   | Time limit: the command was only stopped | ends the row |
   | Cut output: the rest may differ | ends the row |
   | Node offline, lost or not answering, and any other fault | ends the row |
   | Output withheld because it looks like a credential | ends the row |
   | Every other action, `/job read` included, and a command a device denied | none |

   Faults in a row still end a reply at the fourth, as in 0158.
4. **At 5** the answer of that command carries a short note of the engine: it
   failed the same way 5 times, so try another way or finish and say what is
   in the way. Each row is noted once. The event log does not get the note.
5. **At 20** the reply ends as in 0158 item 2: `ai_failed` `runaway`, the CLI
   stopped, running calls dropped, the text so far kept, no other account or
   step. The app says "The reply was stopped because it called tools too many
   times." Work for another bot is reported as failed and not started again.
   The log gets the same warning as for the other limits, with the count.
6. **Setting.** The engine reads `CROFFLE_UNATTENDED_REPEAT_STOP` when it
   starts: 2 to 1000 replaces the 20, and `off` removes both the note and the
   stop. Anything else means 20. With 5 or less the reply ends without a note
   first.
7. **What is kept.** One SHA-256 digest of node, command and output, and a
   count, in memory until the turn ends. Neither text is logged or stored for
   this.

## Alternatives considered

- **Guarding every turn.** Not chosen: a person who waits can stop the reply,
  and a command repeated until something is ready is the same failure
  repeated.
- **Counting time limits and cut outputs that look alike.** Not chosen: they
  do not show that the same thing went wrong.
- **A code and message of its own.** Not chosen: `runaway` already ends work
  for other bots without a restart and is explained in the app and the inbox.
  Its sentence is true here as well, though it does not name the command.
- **Counting how a background command ends.** Not chosen: that is told in a
  turn of its own, which starts with an empty row.

## Consequences

- A scheduled turn stuck on one command ends after 20 tries instead of 200.
- A scheduled turn that waits for something by repeating a failing command is
  ended as well. It should wait inside the command, start it in the
  background, or run where the limit is higher.
- Output that differs each time, for example by a time stamp, is never the
  same failure. Two commands that fail in turns never make a row either. The
  total of 200 calls still holds for both.
- In a guarded turn, a `/run` that names no node costs one more small query.
- No migration and no change to the wire format or the app.
- Not run with a real AI CLI.

## Open questions

- Whether to accept this ADR, the list of turns and item 3 included
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether the app should say that a repeated command was the reason.
