# 0108 — Tool call lists closed until opened, and again on return

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the user asked (summarized) that every list of tool
  calls in a chat be closed by default, and that one opened by hand be
  closed again after leaving the chat and coming back. Everything else
  below is drafted for this change and not approved by the owner, such as
  what exactly counts as leaving (item 3). That the user's choice holds
  while the chat stays in view (item 2) continues 0096 item 2, where it
  was drafted too; the user did not ask for it here.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0096](0096-tool-calls-always-counted-and-listed.md) item 2, that the
    list is open from the start, and that it stays as the user left it
    also after leaving the chat;
  - [0100](0100-safe-details-and-elapsed-time-of-tool-steps.md) item 6,
    only that the list open from the start stays.
- Superseded in part by:
  [0154](0154-ai-screenshots-inside-their-tool-call.md) (proposed; directed
  by the user on 2026-12-24), only in item 4 that the pictures of steps stay
  visible while a list is closed.
- Builds on: [0073](0073-grouped-tool-steps.md) and
  [0086](0086-continue-work-in-the-same-window-and-tab.md) item 10
  (pictures below the line of a closed list).

## Context

[0096](0096-tool-calls-always-counted-and-listed.md) put a line with the
count above every run of tool calls and listed the calls below it from the
start. Long runs then take up much of the chat. The line alone already says
how many calls there were and whether one is running or failed.

## Decision

1. **Closed at first (user-directed).** Every list of tool calls starts
   closed: one call or many, running, done, or failed, live or from
   history, memory steps included. Nothing opens it by itself.
2. **The user's choice holds while the chat stays in view (drafted;
   continued from 0096 item 2).**
   A list the user opens or closes stays that way while further calls join
   it, calls finish, or other events arrive, and while the user scrolls or
   points elsewhere.
3. **Closed again on return (user-directed; cases drafted).** All lists of
   a chat are closed when the user comes back to it after:
   - opening another chat or a new one;
   - going back to the chat list on a narrow screen, also when the same
     chat is opened again;
   - opening Settings over it; or
   - the app or browser tab was in the background. Another window merely
     taking the focus does not count.
4. **What stays visible when closed.** The count, "Running…", and the
   failure label on the line; approvals, which are never in a list; and the
   pictures of steps.
5. **Display only.** Events, the wire schema, approvals, and what the AI
   receives stay as they are. Drafts and loaded history are kept when lists
   close.

## Alternatives considered

- Keeping lists open from the start (0096): not chosen; the user asked for
  the opposite.
- Remembering opened lists per chat: not chosen; the user asked that they
  be closed on return.
- Opening a list by itself while a call runs or after one failed: not
  chosen; the line already tells both.

## Consequences

- The chat is shorter again, and reading what a single call did takes one
  more click.
- Memory steps still count, but which call read or changed memory shows
  only in the opened list.
- A user who switches away while reading a list has to open it again.
- The changed chat screens need the first-view review of
  [0032](0032-at-a-glance-ui-and-first-view-review.md).

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
