# 0283 — Native web operations outside the burst limit

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner
- Owner approval, 2026-12-29: exempt native web operations from the burst
  limit and keep them in the total of 200 calls per reply. Nothing else about
  the limits changes.
- Drafted, not confirmed by the owner separately: a web operation also leaves
  the row of failures alone (item 3).
- Supersedes, in part (their texts are not changed beyond a note):
  - [0158](0158-tool-call-bursts-and-chat-rendering.md) item 1, and with it
    what remains of [0156](0156-stop-replies-that-run-away-with-tool-calls.md)
    item 1, only for native web operations;
  - [0199](0199-provider-web-search.md) item 2, only that the first web
    report over the burst ends the reply.
- Superseded in part by
  [0397](0397-tool-calls-wait-instead-of-being-refused.md) (proposed, 2026-12-31): the total is 1000 and leaves a last answer.
- Unchanged: every limit on `croffle` tool calls, how a reply ends, and who
  gets web search.

## Context

Codex and Claude Code can search the web and read pages with tools of their
own ([0199](0199-provider-web-search.md)). The engine hears of such an
operation only after it has run. A `croffle` call over the burst of 8 is
refused, and a model that heeds the refusal can still answer. A web operation
cannot be refused, so the first one over the burst ended the reply at once.
Research often searches and reads many sources within seconds, and such
legitimate replies were cut off with `runaway`.

## Decision

1. **Outside the burst.** A native web operation takes no room from the burst
   of 8, does not hold back its refill, and never counts as a refused call,
   in chats and in answers in Discord and Slack alike.
2. **Within the total.** It still counts as one of the 200 calls of a reply,
   together with `croffle` calls. When the 201st is a web operation, the reply
   ends with `runaway` as before, without a step for that report.
3. **Outside the row of failures.** Its outcome neither adds to nor breaks the
   four consecutive faults that end a reply. A failed search is still shown as
   failed.

`croffle` tool calls keep the limits of 0158: 8 at once, one more every
2 seconds, and an end at the third refusal, the fourth consecutive fault or
attempt 201.

## Alternatives considered

- **A larger burst for all calls.** Not chosen: it would loosen the guard on
  `croffle` calls, which can be refused and need no exemption.
- **A separate burst limit for web operations.** Not chosen: whatever its
  size, its first excess would again end a reply that did nothing wrong.
- **Leaving web operations out of every limit.** Not chosen: nothing but time
  and silence would then stop a reply that only searches.

## Consequences

- Quick research finishes, and leaves the full burst for `croffle` calls.
- A runaway made of web operations alone is now stopped only after 200 of
  them, or by the time and silence limits of a reply. Until then it uses the
  account's quota and can send that many requests, each with a step in the
  log.
- Four failed searches in a row no longer end a reply.
- No migration, setting, or change to the wire format, the app's text, or what
  the model is told.
- Implemented first for chats. Answers in Discord and Slack get it together
  with their web search
  ([0279](0279-channel-messages-with-the-apps-permissions.md)).
- Tests with fake CLIs are written but were not run yet when this was
  recorded. Not tried with a real AI CLI.

## Open questions

- Whether to accept this ADR, item 3 included
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
