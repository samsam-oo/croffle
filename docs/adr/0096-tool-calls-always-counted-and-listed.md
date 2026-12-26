# 0096 — Tool calls always counted and listed, memory included

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the user asked (summarized from Korean) that three
  or more tools no longer be hidden, that the chat instead always show
  that N were called, and that changing and reading memory be easy to see
  among the tools too. Everything else below (the line also above one or
  two calls, closing the list by hand, `/memory link` and `/doc context`,
  and the wording) is drafted for this change and not approved by the
  owner.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Supersedes, in part:
  - [0073](0073-grouped-tool-steps.md) item 1 (groups only from three
    calls on, closed at first), the part of item 2 that leaves out memory
    steps, and item 5 as far as it assumes a group that starts closed;
  - [0067](0067-natural-replies-and-quiet-memory-steps.md) item 6, only
    for `/memory read`, `/memory edit`, `/memory link`, and
    `/doc context`: these steps are no longer hidden.
- Amends, in part:
  [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md)
  items 3 and 5, as amended by the two above: memory steps split the
  reply like any other step, and every step stands below a line with the
  count.
- The texts of these ADRs are not rewritten beyond a note.
- Builds on: [0081](0081-tool-steps-in-plain-words.md) and
  [0088](0088-shell-commands-kept-out-of-the-shared-log.md) (what a step
  shows).
- Superseded in part by:
  [0100](0100-safe-details-and-elapsed-time-of-tool-steps.md) (proposed),
  only item 4: a memory step may say which kind of memory it was (SOUL,
  USER, MEMORY, or the notes of a chat). It still never shows what was
  read or saved, or an ID.
- Superseded in part by:
  [0108](0108-tool-call-lists-closed-until-opened.md) (proposed; the user
  asked for it on 2026-12-22), only item 2: a list starts closed, and one
  the user opened is closed again after leaving the chat and coming back.
  The count above every run and the memory steps in it stand. The text
  below is not rewritten.

## Context

[0073](0073-grouped-tool-steps.md) put three or more tool steps in a row
into one closed group, and
[0067](0067-natural-replies-and-quiet-memory-steps.md) hid routine memory
steps altogether. Together they kept the chat short, but the user could
not see at a glance what a bot had done, and a look at or a change of its
memory left no trace in the conversation.

The log already holds what is needed: every call has its event, and
memory calls have labels of their own without role, ID, or content (0067
item 5).

## Decision

1. **Always a count (user-directed; one and two drafted).** Every run of
   tool steps in a row has a line that tells how many calls it holds, also
   for one or two: "1 tool call", "2 tool calls". As in 0073 item 3, the
   line also tells what is running, failed, or has no known outcome, and
   never presents such a call as a success.
2. **Listed from the start (user-directed; closing by hand drafted).** The
   steps show below that line without a click, however many there are.
   Nothing closes the list by itself. The user can close it and open it
   again by click or keyboard, and it stays as the user left it while
   further calls join it. Each step in it still opens on its own only
   when there is more to read (0081 item 4).
3. **Memory steps show (user-directed for reading and changing; the rest
   drafted).** `/memory read`, `/memory edit`, `/memory link`, and
   `/doc context` are ordinary steps while they run and after they
   succeed, live and when history is replayed or paged. They count, stand
   in the list in log order, and split the reply at their `ai_boundary`.
4. **What a memory step says (drafted).** Only what was done and how it
   stands, in fixed words such as "Reading memory…", "Read memory",
   "Updated memory", or "Couldn't update memory". It never shows the text
   that was read or saved, which document it was (SOUL, MEMORY, USER, or
   the notes of a chat), or an ID. A failure still shows its recorded
   reason.
5. **What stays.**
   - What a bot says: the guidance of 0067 items 1 to 4 is unchanged. A
     bot still does not announce routine memory work, and nothing filters
     or rewrites replies.
   - What is in a row (0073 item 2): one bot, nothing visible between.
     Approvals are never part of a run.
   - A `/room call` still shows only when it failed or its turn ended
     before a result
     ([0085](0085-lead-answers-and-may-bring-in-others.md) item 8). While
     hidden it neither counts nor ends a run.
   - Step pictures and their places
     ([0086](0086-continue-work-in-the-same-window-and-tab.md)).
6. **Display only.** Only the web app's chat changes. Events and their
   labels, the wire schema, HTTP routes, approvals, permissions, and what
   the AI receives stay as they are. Older logs show the same way.

## Alternatives considered

- Keeping groups closed and only counting more clearly: not chosen; the
  user asked that the calls not be hidden.
- A higher threshold than three: not chosen; the user asked for the same
  display always.
- One or two steps without a count, as before: not chosen; "always" would
  not hold, and the look would change when a third call arrives.
- A list that cannot be closed: not chosen; a long run would push the
  messages around it apart with no way to shorten it.
- Showing what was read or saved in memory: not chosen; events hold no
  such text on purpose
  ([0031](0031-bot-documents-memory-and-search.md) item 12).

## Consequences

- The chat gets longer. A run of many calls takes a line for each again,
  which 0073 had avoided, until the user closes it; a single call takes
  two lines instead of one.
- Memory work that was hidden in existing chats appears there too, and
  replies it had not split are shown as several messages.
- The user sees when a bot read or changed its memory or the profile, but
  not what changed. `document_changed` events and the stored versions
  remain the way to find and revert a change
  ([docs/security.md](../security.md#bot-documents)).
- Older logs that say `/doc edit` for a memory change still read "Edited
  document"; the app does not guess.
- The changed chat screens need the first-view review of
  [0032](0032-at-a-glance-ui-and-first-view-review.md).

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether very long runs need a limit in everyday use.
