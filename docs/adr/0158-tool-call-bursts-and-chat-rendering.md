# 0158 — Tool call bursts and chat rendering

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner
- User direction: fix both the excessive calls themselves and the stutter
  in the chat. The limits, timing, and rendering choices below are drafted,
  not owner-approved.
- Supersedes, in part: [0156](0156-stop-replies-that-run-away-with-tool-calls.md)
  items 1 and 7 and the examples based on those numbers.
- Extended by [0302](0302-parallel-tool-calls.md) (proposed): several calls
  can run at once, and item 2 drops all of them.
- Superseded in part by
  [0283](0283-native-web-operations-outside-the-burst-limit.md) (proposed):
  native web operations count only toward the total of 200.
- Extended by
  [0313](0313-repeated-command-failures-in-unattended-turns.md) (proposed):
  one more reason to end a turn nobody watches, in the way of item 2.
- Superseded in part by
  [0397](0397-tool-calls-wait-instead-of-being-refused.md) (proposed, 2026-12-31): item 1; calls wait instead of being refused.

## Context

One reply made 138 successful `/run` calls in 24 seconds. Sending a screenshot
by reference ([0157](0157-show-a-screenshot-the-ai-just-took-in-the-chat.md))
removes the need for that particular loop. But 0156 still allows 30 calls
immediately, even if all succeed. And a long list can come from history:
closing it hid the rows without saving the work of rendering them. A 50 ms
interval rarely combined live updates arriving 45 to 160 ms apart.

## Decision

1. **Limit all tools together per reply.** Start with room for 8 calls and
   restore one every 2 seconds, up to 8. Refuse excess calls immediately,
   without running them or writing a tool event. The third refusal in the
   reply, the fourth consecutive fault, or attempt 201 including refusals
   ends the reply with `ai_failed` `runaway`. As in 0156, `forbidden` neither
   adds to nor breaks a fault streak; any answer breaks it, even a command
   with a nonzero exit status.
2. **Stop, not pause.** Kill the CLI process group, drop the running call
   and discard waiting calls. Keep the text so far and move on to the next
   message without trying another account or step. Nothing already done is
   undone. The entry points and separate one-shot lookup cap of 0156 stand.
3. **Render rows only in an open list.** Keep the count and status visible
   and reuse unchanged rows during updates. The user's choice of when to
   open a list ([0108](0108-tool-call-lists-closed-until-opened.md)) and
   where screenshots appear ([0154](0154-ai-screenshots-inside-their-tool-call.md))
   stay the same.
4. **Group live display updates, not events.** Show the first `ai_tool`,
   `ai_screen` or `result` without an approval immediately, then show
   consecutive updates of these kinds together about every 200 ms, including
   the last batch. An `ai_boundary` neither starts nor ends a burst. Any
   other live event, including text, an approval request or the end of a
   reply, brings the display up to date immediately during a tool burst.
   Ordinary bursts keep their 50 ms interval. Keep every event in order,
   with no change to replay, storage or the wire format.

## Alternatives considered

- Only count faults: the reported calls succeeded.
- Only tighten the engine limits: old chats and long, paced replies still
  have large lists. Only changing the display leaves the actions running.

## Consequences

A legitimate quick batch can also hit the limit. With no refill and no
faults, calls 9 and 10 are refused and attempt 11 ends the reply. A bot
that heeds the first refusal can still answer. Live counts can lag slightly,
and opening a long list still costs the work of drawing its rows.

## Open questions

- Whether to accept these limits and display timings, particularly for
  short batches of useful calls
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
