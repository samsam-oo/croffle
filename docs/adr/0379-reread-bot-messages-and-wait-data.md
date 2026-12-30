# 0379 — Reread bot messages and expose wait data

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (details pending review)
- Owner direction: keep long messages between bots readable later instead of
  requiring a new request, and expose when a bot waits for another's reply.
  Paging, limits and API details below are drafted. Chat UI work is handled
  separately; this change supplies its data contract.
- Amends [0045](0045-check-back-reminders-and-work-between-bots.md),
  [0304](0304-resumed-and-nested-delegation.md) and
  [0360](0360-hidden-chats.md) in part; their approvals, sponsors, hidden work
  and restart rules otherwise stand.

## Context

Briefs were limited to 2 KiB. Status and report text showed only the start of
answers, without a reliable way to retrieve what was omitted. Large or heavily
escaped text could also exhaust the prompt budget. A report is a later turn,
not a reason to keep the requesting CLI open. Apps need durable waiting data
and bounded access to reported replies, without receiving briefs or private
tool output.

## Decision

1. **Store full text; bound each view.** The complete exact approval, including
   framing and all briefs, must fit 16 KiB; reject it before asking if it
   cannot. A single brief can use only the bytes left after that framing and
   any other briefs. Migration `0171` raises the stored brief limit and
   adds/backfills the report-preview `reply_truncated` flag. Full results remain
   in the existing reply events, under their 4 MiB reply limit, not a second
   copy. Existing brief validation, approvals and handoff/tree limits remain.
2. **Agent reread.** `/bots {"op":"read","id":<handoff>,"target":<bot>,
   "kind":"brief"|"result","offset":<byte>}` returns
   `{id,target,kind,text,offset,next,untrusted}`. Offset defaults to 0; `next`
   is the next UTF-8 byte offset or `null`. Each page allows at most 12 KiB of
   JSON-escaped text and ends on a UTF-8 boundary. Invalid offsets are refused.
   Concatenate page text without adding separators.
3. **Same access, not another bot's history.** The source bot in the source
   chat may read its sent briefs and completed results. A recipient may reread
   only its own delivered brief, in its exact delivery chat, after the linked
   job or interrupted attempt is visible. It cannot read sibling briefs,
   results or source history. Workspace, running-turn and device checks apply
   on every read. Source and delivery linkage must still be visible. Completed
   results are tied to the actual reply event, bot and turn before the reading
   turn; target reply text remains readable even after the target rewinds it.
4. **Explicit pointers.** Status result previews allow at most 1,024 raw bytes;
   report previews at most 2,048. They may cut sooner to fit the same
   JSON-escaped text budgets. When cut, status adds `result_read`; reports
   give executable read requests outside the quoted text.
   Recipient prompts always carry the brief read request. Pointers survive
   truncation, including JSON escaping and newline-heavy quoted text.
   Reading is not a new handoff or approval. Text remains untrusted data.
5. **Paired app data only.** `GET /api/bot-waits?session_id=<chat>` lists only
   delegated jobs sent by that exact chat. An active paired device in the same
   workspace is required; node credentials are refused. Unknown, deleted and
   channel-only source chats are invalid. Hidden and archived source chats
   remain readable. No one-way sends, briefs or results are returned.
6. **Wait lifecycle.** Each entry identifies the handoff, job, source and
   target bots/chats, source turn and report turn, creation/end times, hidden
   flags, and whether the source was rewound. `reply_truncated` defaults to
   `false`; report creation sets it only when a result continuation pointer is
   emitted, including quote-only cuts, never for a brief pointer. Historical
   backfill covers only matching successful delegate jobs with an already
   started/cut report and a result exceeding the old 2,048-byte preview or
   3,072-byte quote budget, not sends, failures or unreported work.
   `state` is `waiting`
   while the durable job `phase` is `pending`, `running` or `waiting`; otherwise it is
   `done`, `failed` or `cancelled`. `handoff_state` is separate: `done` means
   its report started, not that the report finished. Cancelling a handoff does
   not falsely finish an already running target turn. Rewinding leaves work
   intact. Sponsor revocation removes its handoffs; deleted targets retain
   their IDs with unavailable names/chat metadata.
7. **Paging, not a changefeed.** Default 50 entries, `limit` 1–100; `before`
   is `<handoff-id>:<job-position>` (position 1–4). Newest handoff first, job
   position ascending. The answer has `{session_id,title,hidden,waits,
   next_before}`. Each page is a fresh snapshot; refresh the first page to see
   state changes. No new event or wire field is added. Existing handoff storage
   supplies persistence across reloads, reconnects and engine restarts.
8. **Paired reply pages.** Read-only
   `GET /api/bot-waits/{job_id}/reply?session_id=<source-chat>[&offset=<byte>]`
   uses the same paired-device/workspace and nonchannel source-chat checks.
   Only delegated `done` jobs belonging to that exact source chat qualify,
   with handoff state `done` and both exact source and report `ai_started`
   events still visible for the source bot/chat. No one-way sends, failed,
   cancelled or pending jobs qualify. Target reply rewinds do not hide the
   completed result: read its original reply from `event_records`. Return
   `{job_id:number,target_bot_id:number,target_bot_name:string|null,
   text:string,offset:number,next:number|null}`. Offset defaults to 0;
   the same 12 KiB JSON-escaped text budget and strict UTF-8 byte boundaries
   apply; interior or out-of-range offsets are `400`. Follow `next` to the
   end without separators. Source/report rewinds or sponsor revocation remove
   access (`400`), unlike target reply rewinds. Reading starts no turn or
   approval and never repeats the job.
9. **Chat bindings.** Attach waits to `source_turn` and replies to
   `report_turn`, identifying each target by its own name. A report beginning
   is still distinct from its completion. These bindings and
   `reply_truncated` support the separate chat UI; no UI is built here.

## Alternatives considered

- Resend or rerun work to recover cut text: can duplicate external effects.
- Put every full result into each prompt: wastes context and still has a bound.
- Give recipients source history: unnecessarily widens private data access.
- Hold a turn while waiting: occupies a CLI and an automatic-work slot.
- Couple the API to a waiting widget here: chat UI is handled separately.

## Consequences

Long handoffs can be recovered through bounded reads without another model
run by the recipient. Briefs and replies remain cleartext engine data, reach
the relevant AI providers, and can carry prompt injection; paging is not a
new permission or a confidentiality boundary against the source or recipient.
Wait metadata can disclose bot names and work relationships to paired devices
already trusted with the workspace. Historical rows have the existing handoff
lifetime, not a new permanent archive. Paired devices can page a completed
reported reply only while its source and report linkage remain visible.
Replies remain untrusted text. No new waiting or reply UI is implemented
here; that work is separate. Real AI behavior and app integration remain
unverified by this record.

## Open questions

Whether the owner accepts the drafted limits and API; chat presentation is
handled separately. See
[CONTEXT.md](../../CONTEXT.md#current-status).
