# 0385 — Bot waits, full replies, and the compaction divider

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner-confirmed designs, 2026-12-31: alternative A for a bot's reply wait,
  the full-reply reader, and the compaction divider. Technical details below
  are proposed; delegation and compaction policy are unchanged.
- Amends in part (all proposed, their texts unchanged):
  [0045](0045-check-back-reminders-and-work-between-bots.md) item 8 and
  [0304](0304-resumed-and-nested-delegation.md), the app's view of bot work;
  [0191](0191-context-compaction-in-direct-chats.md), showing when shorter
  context takes effect.

## Context

A bot can finish its own message while another bot is still doing work for
it. A generic busy indicator does not say whose reply it awaits or which
request started that work. When the result is long, only its beginning may
reach the reporting bot; reading the rest must not ask either bot to run
again.

The context the model uses and the history a person can scroll are separate.
Preparing shorter context is not the same as applying it. A divider must not
claim compaction happened just because preparation started or finished.

## Decision

1. **The wait belongs under the request.** Use one quiet, tool-status-style
   line directly under the bot message that asked other bots to work, grouping
   the targets whose replies are awaited. Use alternative A, not a
   chat-header status.
2. **Read a long reply where it is quoted.** Place a separate full-reply
   action for each truncated job result under the message that reports it.
   Open its full text in a dialog using the existing message reader and dialog
   patterns. Opening, reading and closing it never sends a message or starts
   a model turn.
3. **Mark applied compaction once in the log.** Show a single muted divider
   when shortened context actually takes effect, not while it is prepared.
   Earlier messages stay readable. This changes neither what the compaction
   retains nor its thresholds, account selection or recovery policy.

## Alternatives considered

- **Wait in the chat header (alternative B).** Not selected: it separates
  the status from the message that asked for the work.
- **Send a long reply again to read it.** Not selected: reading is not a new
  request or permission to repeat work.
- **Mark a prepared summary as applied.** Not selected: it may become stale
  or never be used.

## Consequences

### Engine contract (proposed details)

The engine owns wait state, authorization and full reply text. The app needs
an upgraded engine with these paired Bearer read routes:

- Paired Bearer `GET /api/bot-waits?session_id=<chat>` returns
  `{session_id,title,hidden,waits,next_before}`. Pages are newest handoff
  first, with positions ascending within a handoff. `limit` is 1 through 100,
  default 50; `before` is the opaque `<handoff>:<position>` cursor returned
  as `next_before`.
- `source_turn` and `report_turn` identify `ai_started` cursors, not message
  row cursors. Attach waits to the source turn and a full-reply action to
  the report turn for each completed, truncated target result. Leave out
  rewound sources and cancelled handoffs. Refresh the snapshot after chat
  events and reconnect; there is no separate wait-state push protocol.
- Paired Bearer
  `GET /api/bot-waits/{job_id}/reply?session_id=<chat>[&offset=<byte>]`
  reads a completed report job. Its response is
  `{job_id,target_bot_id,target_bot_name,text,offset,next}`. Offsets are UTF-8
  bytes, not JavaScript character indexes. Concatenate `text`, following
  `next` verbatim until it is null. A cut or failed read is not a complete
  reply; the reader must not substitute a new bot request.

Compaction is a durable chat event, `context_compacted`, with no text. The
engine records application; the app renders the divider from that event,
including history replay, without inventing another application event.

- Manual Codex in-place compaction is applied after its successful confirmed
  compare-and-set.
- CLI-native confirmation during a turn records compaction even if that turn
  later stops: the compaction already happened.
- A prepared Claude session copy, summary or excerpts count only on successful
  adoption, never merely because preparation is ready.
- Forking a chat and replaying a rewind do not themselves record compaction.

Neither a reduced context reading nor message length is evidence of applied
compaction.

The existing paired-device and chat visibility boundaries still apply.
Nothing here makes a hidden target chat visible in the chat list or grants
access to it. Reading a result is not the message Reply action of
[0362](0362-reply-to-a-message.md).

## Open questions

None added by these three confirmed designs. Wider bot-work policy and
compaction questions remain with their existing ADRs and
[CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
