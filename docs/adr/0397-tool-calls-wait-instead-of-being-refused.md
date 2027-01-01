# 0397 — Tool calls wait instead of being refused

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (details pending review)
- Owner decision, 2026-12-31 (summarized from Korean): too many tool calls
  wait and then run, and only endless repetition is stopped. Ordinary hard
  work kept ending with "The reply was stopped because it called tools too
  many times."
- Required by the owner's brief of the same day: failures in a row do not end
  a reply but tell the model, so that it can change its approach; a forced end
  only for the identical call that keeps failing and for a very high total;
  where possible the model still gets to answer with what it has; denials and
  [0313](0313-repeated-command-failures-in-unattended-turns.md) are not
  weakened.
- Drafted, not approved by the owner: every number, what makes two calls
  identical, how refusals are grouped into chances, and the wording of the
  note.
- Supersedes, in part (their texts are not changed beyond a note):
  - [0156](0156-stop-replies-that-run-away-with-tool-calls.md) items 1 to 3:
    the limits, and which calls are refused;
  - [0158](0158-tool-call-bursts-and-chat-rendering.md) item 1;
  - [0283](0283-native-web-operations-outside-the-burst-limit.md) items 2 and
    3: the total and its end, and the four consecutive faults.
- Amends: [0313](0313-repeated-command-failures-in-unattended-turns.md) item 3,
  only its last sentence: faults in a row no longer end a reply at the fourth.
- Unchanged: how a reply ends, for whom, and that a call in progress is
  dropped (0156 items 4 to 6, 0158 item 2), the note at 5 and the end at 20 of
  0313, lanes and numbers of [0302](0302-parallel-tool-calls.md), approvals.

## Context

Since 0158 a reply had room for 8 calls and regained one every 2 seconds. A
quick batch of useful calls met that, and a script that did not look at its
refused calls ended the reply at the third. Four faults in a row, for example
four different files on a node that is offline, ended it as well, and so did
the 201st call of a long task. In each case the user lost an answer the model
could have given.

The limits exist because loops once made 138 calls in 24 seconds and the app
stuttered. What hurt was the pace, which waiting limits as well.

Neither CLI limits how long one tool call takes: calls already wait up to an
hour for an approval, and the engine's limit on a silent CLI pauses while a
call is open. Codex's `exec`, from which scripts call `croffle`, returns to the
model after 30 seconds while the script goes on.

## Decision

1. **Pace.** 20 calls of a reply may start at once, and one more every second,
   up to 20. A call beyond that waits and then runs. It is not refused and
   writes no event before it starts. A batch of 50 has started within the 30
   seconds of `exec`, and a loop starts about one call a second.
2. **Waiting holds up nothing else.** Calls start in the order they came. In
   chats the calls that run, the streamed text, approvals, steering and Stop go
   on meanwhile. Replies in Discord and Slack and to friends still run one call
   at a time, and go on checking whether they may continue. Time spent waiting
   is no silence of the CLI. What still waits when the reply ends never runs.
3. **Failures in a row never end a reply.** The answer of every fourth fault in
   a row carries a short note of the engine: the last calls all failed, so try
   another way or finish and say what is in the way. The event log does not get
   it. As before, any answer ends the row, also a command with a nonzero exit
   status, and `forbidden` neither counts nor ends it. The channel helper passes
   on codes only, so its answers carry no note.
4. **Two limits against endless loops.**

   | Limit | Number |
   |---|---|
   | The identical call fails with a fault, in a row | 20 |
   | All calls, native web operations included | 1000 |

   Calls are identical if their actions are the same, apart from space around
   them, the order of JSON fields and the `# <purpose>` line of a `/run`. All
   malformed calls count as one. An answer or a fault of another call starts
   the first count over; a denial does not.
5. **A last answer first.** Past a limit the engine refuses calls at once, with
   the known text that starts with `runaway:` and says to finish the reply with
   what there is. After 20 identical failures that includes calls that still
   wait; past the total, those accepted before it still run. Refusals within 2
   seconds are one chance, because the calls of one batch are all sent before
   the model reads the first answer. After 5 chances the next call ends the
   reply with `ai_failed` `runaway`, and so does the 201st refusal, however
   quickly they come.
6. **Native web operations** neither wait nor can be refused. They count toward
   the total only. Past it each still runs and is shown, and uses up the chances
   of item 5 like a refused call.

## Alternatives considered

- **Only higher numbers, still refusing.** Not chosen: any number refuses some
  useful batch, and the owner asked for waiting.
- **Waiting without a total.** Not chosen: a loop of successful calls would go
  on for an hour.
- **Ending at the limit without a chance to answer.** Not chosen: the results so
  far would be lost.
- **Counting the same failing call also when others are in between.** Not
  chosen: retrying now and then while doing other work is ordinary. The total
  holds for such loops.
- **Counting each refusal as a chance.** Not chosen: one parallel batch would
  use up all of them before the model could react.

## Consequences

- Many quick calls and many different failures no longer end a reply. A user who
  watches one go wrong can press Stop.
- A loop of successful calls now runs up to 1000 calls in about 17 minutes
  instead of ending within seconds. It costs more of the account's quota and
  writes at least two events a second.
- Web operations alone end a reply after at most 1200.
- A long script in Codex's `exec` can take more than 30 seconds. The model then
  has to wait for it, as with an approval.
- No migration, setting, or change to the wire format or the app.
- Tested with fake CLIs of both providers only, not with a real AI CLI.

## Open questions

- Whether to accept the numbers
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether a command that keeps failing the same way with a nonzero exit status
  should also be noted in a reply somebody waits for. Today only the total holds
  there, as such a command was answered; 0313 covers the others.
