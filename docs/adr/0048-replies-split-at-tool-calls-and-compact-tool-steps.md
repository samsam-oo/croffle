# 0048 — Replies split at tool calls, compact tool steps, smooth streaming, and interrupted turns

- Status: proposed
- Amended in part by [0419](0419-engine-updates.md) (proposed):
  production drain and recovery after interruption in items 7 and 8.
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part:
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 8
  (a turn's events gain `ai_boundary` markers between its streamed text
  and its tool calls; the endings are unchanged), item 9 (a turn left
  open by a stopped engine is failed with `interrupted` instead of
  `unavailable`), and
  [0024](0024-tonal-chat-app-design.md) item 1 (an AI tool call is a
  one-line, closed disclosure instead of a compact card; approvals keep
  their cards). The rest of each stands.
- Builds on: [0003](0003-transport-and-wire-format.md) (new event kinds
  appear without a schema change),
  [0037](0037-send-during-a-reply-and-paged-history.md) (the follow-up
  queue, Stop, and paged history),
  [0041](0041-chat-markdown-and-formatting.md) (Markdown in replies),
  [0046](0046-automatic-approval-by-default.md) (approval modes), and
  [0047](0047-chat-explorer-and-group-chats.md) (group chats, in which
  every event of a reply carries the answering bot's `bot_id`).
- Note: on 2026-12-20, after watching a reply that used tools, the owner
  directed (summarized from Korean; owner-directed, not drafted
  defaults):
  - tool steps read like "Doing something…" while they run and "Did
    something." once done, start collapsed, and take much less room,
    since they are not that important;
  - text the AI writes after using a tool appears as a new message;
  - replies are written out smoothly with an animation instead of
    arriving in visible chunks, following OpenMausBot's approach
    (as a methodology reference only, like the rest of croffle).
- The owner also reported that replies kept stopping mid-way with
  "Reply failed · The AI provider did not answer or timed out.", also
  after `/schedule now` and `/schedule list` had succeeded in the same
  reply. That is a fault report, not a direction; see Context and
  items 7 and 8.
- Note (2026-12-20, later): the user reported that text before a tool
  call stopped short of its last word, which appeared only after the
  tool, and asked that the text before a tool show in full. Drafted:
  right before a tool call's events the secret guard checks the word it
  still holds, with its released context, and releases it when it is
  ordinary text that cannot still begin a credential; a
  credential-shaped or ambiguous end stays held as described in the
  Context and item 2. Boundaries and their offsets, the one turn, and
  approvals are unchanged, and no approval is added. Item 6's reveal
  shows the text before a tool step or approval in full as soon as that
  step appears and paces the rest as before. The rejected alternative
  "Releasing the guard's held text before a tool call" stays rejected
  for any end that could still be a credential. The text below is
  unchanged.
- Note (2026-12-22): the user reported that the waiting dots disappear
  while tools run, which makes the chat jump, that the dots stand still
  and look frozen, and that a reply starting with tool calls has no
  avatar. Drafted: an open reply with no visible text after its last
  step keeps one waiting bubble with moving dots at its end, while a
  tool call runs and after it, until text takes its place or the turn
  ends; with reduced motion the dots hold still. This replaces "no
  empty message appears while a tool runs" in item 3. The answering
  bot's avatar, and in a group chat its name, stands once at the start
  of its run of messages and tool steps, also when a tool step or a
  group of them (0073) comes first. Display only: events, boundaries,
  grouping, approvals, and Stop are unchanged. The text below is
  unchanged.
- Note (2026-12-29): the proposed
  [0300](0300-calm-floating-chat-layout.md) amends the note above: on wide
  screens a chat with one bot shows no avatar beside its messages.
- These directions do not accept this ADR as a whole. Everything else
  below (the `ai_boundary` event and its offset, how the app splits
  replies in old logs, the labels, the reveal pace, what stays
  expanded, the `interrupted` code, and the development reload drain)
  is drafted for this change and not approved by the owner.
  The app's text stays in English.
- Amended in part by:
  [0067](0067-natural-replies-and-quiet-memory-steps.md) (proposed; the
  owner directed on 2026-12-20 that routine memory actions be quiet in
  the chat), only items 3 and 5: steps logged as `/memory read`, `edit`,
  or `link`, and `/doc context`, are not shown while they run or after
  they succeed, and do not split the reply; they show as tool steps when
  they fail or their turn ends before a result. Approvals and every
  other step, ordinary `/doc` steps included, are unchanged.
- Amended in part by:
  [0065](0065-steering-a-running-reply.md) (proposed; the user asked on
  2026-12-20 that a message sent during a reply steer it), only items 1
  and 2: a turn's events may also hold `ai_steered`, a second kind of
  split point beside `ai_boundary` with its offset counted the same way,
  where the reply continues below the steering message. `ai_boundary`
  is unchanged.
- Amended in part by:
  [0073](0073-grouped-tool-steps.md) (proposed; the user suggested on
  2026-12-22 that three or more tool calls be grouped and listed on a
  click), only item 5: three or more tool steps of one bot in a row show
  as one closed group that opens to the same steps.
- Superseded in part by:
  [0081](0081-tool-steps-in-plain-words.md) (proposed; the user asked on
  2026-12-22 for more descriptive steps without internal commands), only
  where item 5 makes every tool step a disclosure that shows who ran it
  and the exact command: a step opens only when it has something to
  read, and never shows croffle's internal command, who ran it, or the
  node. The rest of item 5 stands.
- Amended in part by:
  [0096](0096-tool-calls-always-counted-and-listed.md) (proposed; the
  user asked on 2026-12-22 that tool calls always show with their number
  instead of being hidden, memory included), only items 3 and 5 as
  amended by 0067 and 0073: every run of tool steps, also of one or two,
  stands below a line with its count and is listed from the start, and
  memory steps show and split the reply like any other.
- Amended in part by:
  [0268](0268-smooth-following-pane-slides-and-exits.md) (proposed), only
  item 6: while the reader is at the end, the view glides after the
  growing reply. The pace of the text and the steady composer stand.
- Amended in part by
  [0291](0291-motion-that-holds-in-webkit.md) (proposed), only item 6: the
  pace of the text follows how far apart the pieces come, and unfinished
  Markdown reads as it will when whole.

## Context

Until now a turn's streamed text, before and after its tool calls,
showed as one message, and each tool call as a large card with its
command and output. A reply that checks the time, lists schedules, and
then answers spread one message around several tall cards, and the
words written after a tool sat in the same message as the words before
it.

The event log does not say where a turn's text stood when a tool was
called. `ai_delta` pieces are stored in order with the tool events, but
they are coalesced (about every flush interval and at most 16 KiB), and
the [secret guard](../security.md) may hold back the end of the text
received so far until it is sure the text is not credential-shaped; the
held text is released, and stored, only after the tool's events. The
app also drops the `ai_delta` pieces of a completed turn from memory,
because `assistant_part` and `assistant` hold the canonical full reply
([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 8),
so after completion or in paged history there is nothing left to split
by. Splitting by the visible pieces is therefore inexact, and
impossible after compaction.

The mid-reply failures the owner reported were each recorded as
`ai_failed` `unavailable` after the tool results and more streamed text.
They happened in the development setup of `pnpm dev`, which rebuilt
and restarted the engine on every saved engine source: the restart
stopped the engine in the middle of each reply, and the next engine's
startup recovery failed the open turn with `unavailable`, the same code
as an AI provider that does not answer, so the app blamed the provider.
The AI provider was not involved.

## Decision

1. **A turn is still one turn (drafted).** Splitting is a view of one
   turn: one `ai_started`, at most one ending, the same queue, Stop,
   fallback, and approvals as before. `assistant_part` and `assistant`
   stay exactly as they are and together are still the whole reply,
   committed at once; nothing is stored twice, and no tool runs again
   when a log is replayed or split.
2. **`ai_boundary` (drafted).** Right before a tool call runs, and after
   the text released until then is stored as `ai_delta`, the engine
   appends `ai_boundary` when the turn's text has grown since its last
   boundary. Its text is
   the decimal number of UTF-16 code units of the complete reply that
   come before the call: everything the adapter sent so far, including
   text the guard still holds back. It has the turn's bot, session,
   and actor like the turn's other events, approval `0`, and nothing
   else: no tool name, arguments, or reply text. Consecutive calls
   without text between them, or a call before any text, write no
   boundary. A call the engine refuses before logging anything (for
   example malformed or credential-shaped, or any tool but `/history`
   in a group chat) may leave a boundary with no tool event after it;
   a boundary counts only where a tool event (`ai_tool`, a bot's
   `approval_requested`, or a `result` or `error` of a call refused
   before it was logged) follows it before the next boundary or the
   turn's ending, and is otherwise ignored, its text joining the next
   message's. A
   refused call followed at once by a logged one thus still splits at
   the right place, since both share one boundary. Offsets within a
   turn only grow, and none is beyond the length of a finished reply;
   in a stopped or failed turn one may point past the text that was
   stored. UTF-16 is the unit because the app indexes JavaScript
   strings that way; a Korean syllable counts one,
   most emoji two. The guard, the 4 MiB budget, and the endings are
   unchanged; a boundary is not a turn ending, starts nothing, and is
   left out of `/history` and the idle review like `ai_delta`.
3. **Replies split at tool calls (owner-directed; mechanics drafted).**
   The app shows a turn as its segments in log order: the text before
   the first tool call as one message, the tool steps, then the text
   after them as a new message, and so on. A completed turn is split at
   its counted boundary offsets (item 2) in the canonical `assistant_part` and
   `assistant` text, so the split stays exact after the app drops the
   pieces and in paged history. While streaming, a boundary waits until
   a tool event follows it, and the pieces are then split at the same
   offsets; text the guard held across a call belongs to the
   message before the call even though it arrives after it. A stopped
   or failed turn splits what arrived the same way and shows its end
   after its last segment, so a failure after a tool appears after that
   tool. Only one message of a turn is the running reply that Stop
   ends; no empty message appears while a tool runs, and no failure,
   stop, or fallback shows twice. In a group chat
   each segment keeps the answering bot's name and avatar.
4. **Older logs (drafted).** A turn written before this change has no
   boundaries. For it the app splits at the visible `ai_delta` text
   received before each `ai_tool` or bot `approval_requested`. When it
   compacts such a completed turn whose start it has loaded, it turns
   those pieces into the same boundary markers, kept only in its memory
   at the cursor of the last piece before each call, and drops the
   pieces as for any completed turn; nothing is written to the engine.
   Boundaries the engine wrote are trusted from the turn's first one
   on. A completed turn whose start lies outside the loaded window
   keeps its raw pieces, since the offset cannot be known; stopped and
   failed turns keep theirs as before. This split is not exact: text
   the guard held across a call shows after it. Text is never lost or
   repeated by splitting.
5. **Compact tool steps (owner-directed; labels and layout drafted).**
   Each AI tool call is one quiet line with a chevron, closed at first,
   in the tonal style. It names the action in plain words, in progress
   with an ellipsis ("Checking time…", "Listing schedules…") and in the
   past once done ("Checked time", "Listed schedules"), and says so
   plainly when it failed ("Couldn't check time"). A call whose answer
   the log never records (`/doc`, and reading a room's recent messages,
   which log only failures) reads as done once the turn has moved on
   without a failure; a call whose outcome may lie outside the loaded
   history shows its plain name ("Check time") without progress. A call
   without a result in a turn that was stopped or failed (or that the
   next turn's start shows had ended) never reads as done: it says the
   reply was stopped, or failed, before a result was recorded.
   Opening it shows who ran it, the exact command, and
   its output with the same labels as before (external channel output
   still "External, untrusted"). A pending approval in manual mode is
   never collapsed and stays actionable; decided approvals and typed
   node actions keep their current display.
6. **Smooth streaming (owner-directed; pace drafted).** Live reply text
   is revealed gradually instead of in the chunks the log delivers,
   whole graphemes at a time, so Korean syllables and emoji are never
   cut, at a pace that follows the backlog: each received piece shows
   in full at most about 400 ms after the first frame that saw it. The
   last text that arrives with a successful reply's `assistant_part`
   and `assistant` is paced the same way, so the end of a reply does
   not jump in. A stop or a failure shows everything received at once.
   Replayed, paged, or reopened messages and switching chats show
   their text at once, and so does everything when the device asks for
   reduced motion. The reveal does not move the view or the composer,
   and Markdown, copy, and quote work on the full source text as in
   [0041](0041-chat-markdown-and-formatting.md).
7. **`interrupted` for a turn cut by an engine stop (drafted).** At
   startup the engine fails every turn a previous engine process left
   open (a stop, crash, kill, or restart in the middle of a reply) with
   `ai_failed` `interrupted` instead of `unavailable`, still expiring
   its pending approvals and freeing its lease as before. A handoff job
   whose turn ended that way records the fault `interrupted`. Tool calls
   that already ran are not run again. `unavailable` keeps every other
   meaning (the CLI crashed, broke the protocol, went idle, or ran too
   long). The app names an interrupted reply as such instead of blaming
   the AI provider.
8. **Development reloads drain (drafted).** After a successful rebuild,
   `pnpm dev` no longer stops the running engine at once: it asks the
   engine to drain (`SIGUSR1` to the engine process alone) and starts the
   new build only after it has exited. While draining, the engine keeps
   serving HTTP and the socket: Stop, approvals in either mode, and
   history keep working, and messages sent while any reply, queued
   message, or approved node action is still pending are accepted and
   answered before it exits. It starts no scheduled or other automatic
   turn and no work between bots (due ones stay due for the next
   engine). Once nothing is pending it stops accepting and exits in one
   step; only a message that arrives in that moment is refused with
   `unavailable`, storing nothing. There is no
   drain limit beyond each turn's own 61-minute limit; saves during a
   drain are built meanwhile and the newest successful build starts
   next. `SIGTERM` or Ctrl-C still stops it at once, even while
   draining. The Compose stacks and production stops are unchanged:
   `docker stop` (`SIGTERM`) stops at once as before, so the only change
   there is item 7's code.

## Alternatives considered

- Splitting only by the visible `ai_delta` pieces, without an engine
  change: not chosen; it is wrong when the guard holds text across a
  call, and impossible once completed turns are compacted. It remains
  the fallback for older logs (item 4).
- One stored `assistant` per segment: not chosen; it would change the
  canonical ending that `/history`, the idle review, handoff reports,
  and every client rely on.
- A byte or code-point offset: not chosen; the app would have to
  re-encode the text to use it. UTF-16 matches how the app slices
  strings.
- Putting the offset on the `ai_tool` or `approval_requested` event:
  not chosen; those texts are the exact command, and approvals in manual
  mode have their own meaning and consumers.
- Releasing the guard's held text before a tool call: not chosen; it
  would weaken the secret guard.
- Keeping the tool cards open, or collapsing pending approvals: not
  chosen; the owner wanted tool steps closed and compact, and a pending
  approval needs an answer.
- Animating replayed history: not chosen; it would delay reading old
  messages and replay work the user already saw.
- Resuming or retrying an interrupted turn after a restart: not chosen;
  it could repeat tool calls with side effects.
- Draining on `SIGTERM` in every deployment: not chosen; a production
  stop stays immediate and bounded as before. Only the development
  reload drains.
- A drain timeout shorter than a turn: not chosen; a reload would then
  cut replies again. A user who needs the new build at once stops
  `pnpm dev`.

## Consequences

- Replies that use tools read as short messages between one-line steps
  and take much less room.
- The log grows by one small event per run of text before a tool call;
  older engines' logs keep working with the inexact split of item 4,
  and only completed old turns cut off at the start of the loaded
  window keep their `ai_delta` pieces in the app's memory.
- A boundary reveals the length, never the content, of the text before
  a call, including text the guard holds back and might later refuse,
  in which case the turn fails `invalid` as before and the held text is
  never stored.
- The labels of item 5 are fixed English phrases per known action;
  any other command reads "Running action…" and then "Ran action".
- The reveal shows live text, and the end of a successful reply, up to
  about 400 ms later than it arrives; Stop and failures do not wait for
  it.
- In development a saved engine change takes effect only after the
  replies running at that moment, and every message sent while they
  run, have finished; a busy conversation keeps the old build running
  that long. A message sent just as the drained engine exits is refused
  with `unavailable` and must be sent again after the reload.
- A turn cut by a real stop, crash, or kill still fails, now as
  `interrupted`, and its queued follow-ups are still dropped as in
  [0037](0037-send-during-a-reply-and-paged-history.md) item 6.
- The changed chat screens need the first-view review of
  [0032](0032-at-a-glance-ui-and-first-view-review.md).
- Not verified with a real Codex or Claude Code CLI; the automated tests
  use fake CLIs.

## Open questions

- Whether the reveal pace suits very long replies and slow devices.
- Whether the labels of item 5 should be localized together with the
  rest of the app.
- Whether a production stop should also drain running replies, and
  with what bound.
- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
