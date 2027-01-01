# 0045 — Check-back reminders and work between bots

- Status: proposed
- Amended in part by proposed
  [0413](0413-strict-recall-and-explicit-context-provenance.md): handoff
  model input includes explicit source-chat metadata and begin/end
  boundaries, never source history or documents beyond the brief.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 7, automatic turns may send, delegate and cancel, within
  limits.
- Date: 2026-12-20
- Deciders: project owner
- Builds on: [0044](0044-scheduled-reminders-and-prompts.md)
  (schedules and their worker), [0037](0037-send-during-a-reply-and-paged-history.md)
  (one reply at a time per conversation, `ai_started` naming what it
  answers), [0039](0039-agent-history-task-skill-and-node-tools.md)
  (agent tool grammar), and, for approvals,
  [0046](0046-automatic-approval-by-default.md) (proposed).
- Note: on 2026-12-20 the user asked, as the third phase, for messages
  between bots, delegation, parallel work, and gathering the results,
  and to fix reminders: a reminder posted its text ("1분 지났어!") and
  stopped instead of coming back to the work it was set for
  (summarized). The user directed the features; everything below (the
  `wake` flag and `original_turn`, `/schedule upgrade`, the `/bots`
  tool, its ops, limits, and answers, the event kinds, storage, the
  shared launcher, and the report) is drafted for this change and not
  approved by the owner. OpenMausBot's documented `check_back` routine
  and runtime contract were read as reference; this design is
  croffle's own.
- Amends, in part: [0044](0044-scheduled-reminders-and-prompts.md)
  items 2 (a reminder without AI), 5 (storage), 7 (at most 4 scheduled
  turns), and 10 (events left out of `/history`). Its text is not
  rewritten.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): `/bots` and check-backs work
  from group chats as from direct chats; briefs still go to the target
  bots' primary chats, and the report comes back to the group as the
  bot that delegated.
- Amended in part by:
  [0090](0090-capture-consolidation-and-skill-learning.md) (proposed):
  where the target's primary chat ever had notes of its own, the turn of a
  message or job runs in a separate AI session, without the notes and
  without `/history`.
- Amended in part by:
  [0278](0278-notices-between-chats.md) (proposed), only item 5: the
  launcher also starts the turns of wake notices, within the same limit of 4.
  `/bots` does not change.
- Amended in part by:
  [0304](0304-resumed-and-nested-delegation.md) (proposed; the owner
  directed on 2026-12-29 that delegated work resumes after a restart and
  that a bot may delegate work it received again): items 5 to 7. A cut job,
  message, or report starts once more, and a delegated job's turn may
  `delegate` within limits.
- Extended by [0303](0303-background-commands.md) (proposed): the launcher
  of item 5 also starts a turn when a background command ended unread.
- Superseded in part by:
  [0286](0286-cancel-reminders-of-finished-work.md) (proposed), only item 7:
  a scheduled prompt or check-back of a repeating schedule may cancel that
  schedule.

## Context

A reminder of 0044 appends its text as a `reminder` event and runs no
AI. Asked "1분 뒤에 빌드 끝났는지 봐 줘", the bot posted a note a
minute later and nothing was checked. A reminder usually means "come
back to this", so it has to wake the bot in the same chat.

Bots on one engine are separate: each has its own documents, model
order, and chats. Handing work to another bot meant the user copying
text between chats, and nothing collected results from several bots.

Forces: work that starts later or in another bot runs without the user
watching, so it must not create authority, leak one chat's history
into another, or start more automatic work by itself; reminders stored
before this change were approved as text without AI and must not start
model calls on their own; one reply at a time per conversation; several
engine processes may share the database; another bot's output is
untrusted text; waiting for results must not hold a turn, its lease,
or a CLI open.

## Decision

1. **Waking reminders.** Migration `0025` adds `wake` (`boolean`, not
   null, default `false`) and `original_turn` (nullable, the
   `ai_started` cursor of the turn the schedule came from) to
   `croffle.schedules`. Every reminder created from now on has `wake`
   `true` and `original_turn` set to its creating turn. When due, it
   appends a `check_back` event with its text exactly, so the note
   stays in the chat whatever happens next, and starts an automatic
   turn in the same chat whose `ai_started` text is that event's
   cursor. The model reads that this is a reminder check-back, not a
   new message; the due and current time; the approved note; and, when
   it is found, the user message the creating turn answered (a queued
   one included), quoted line by line as reference only. It is told to
   check and carry on and report what it found or did, or, when the
   user only wanted to be reminded, to remind them in its own words;
   nothing in it grants a permission. Scheduled prompts are unchanged
   and always run the AI whatever their `wake` column holds.
2. **Earlier reminders and `upgrade`.** A reminder stored before
   `0025` keeps `wake` `false` and is still delivered as a `reminder`
   event without AI, because it was approved that way. `/schedule
   upgrade {"id"}` makes one waking: a new approval bound to the
   current turn, showing the unchanged text and timing and that the
   AI will now run at each occurrence, after which one transaction
   checks that the row still has the text and timing that were shown,
   sets `wake` `true`, makes the deciding device the schedule's
   approving device and the new approval its approval, and sets
   `original_turn` to the original approval's turn. Text, timing,
   zone, and repeat never change. A prompt, an already waking
   reminder, or another chat's ID is `invalid`; a row changed,
   delivered, or cancelled meanwhile is `conflict` and stays as it
   was. `list`, `create`, and `upgrade` answers carry `wake`: `true`
   for a prompt and a waking reminder.
3. **Agent tool `/bots`.** Same grammar and common checks as the tools
   of 0039, scoped to the turn's bot and chat. `list` answers the
   engine's other bots (`{id,name}`). `send {"target","text"}` gives
   one other bot a one-way message; `delegate {"jobs":[{"target",
   "text"}]}` gives 1 to 4 distinct other bots one brief each. A text
   is 1 to 2048 bytes of UTF-8, not blank, and passes the secret guard;
   a target that is this bot, repeated, or unknown is `invalid`; a
   chat with 4 open handoffs is `limited`. Both answer a receipt
   `{id,mode,state,jobs}`. `status {"id"}` shows a handoff of this chat
   with each target's state (`pending`, `running`, `done`, `failed`,
   `cancelled`) and the start of its result (at most 1024 bytes) or
   fault code; `cancel {"id"}` stops what has not started and the
   report and answers `{"id","cancelled":true}`; a running target turn
   stops only with that chat's Stop. Another chat's handoff is
   `invalid`.
   The target bot sees only its text and the source bot's name, never
   the source chat, its documents, or its history.
4. **One approval per handoff.** Each `send` and `delegate` is one
   approval bound to the turn, showing the effect, every recipient,
   and each exact text with its byte length. In manual mode
   ([0046](0046-automatic-approval-by-default.md)) it waits for a
   device's decision; in auto mode it is stored at once as an approved
   row naming the turn's device. A transaction then rechecks the turn,
   the requesting and deciding devices, the approval, the recipients,
   and the cap on open handoffs, and stores the handoff. The source
   chat and device come from the turn, never from the request. The
   deciding device sponsors the handoff: it is the actor of every turn
   the handoff starts, and revoking it deletes the handoff and its
   jobs; turns already running fail at their own revocation check.
5. **One launcher, durable work.** Migration `0025` stores handoffs
   and their jobs in `croffle.handoffs` and `croffle.handoff_jobs`,
   deleted with the approving device. The schedule worker of 0044 becomes
   the one launcher of automatic turns: each pass takes due schedules
   and ready handoff work together, oldest first. A job is claimed in
   the transaction that starts its turn (`FOR UPDATE SKIP LOCKED`) and
   linked to that turn, so it starts at most once. A `send` appends a
   `bot_message` event and a `delegate` job an `assignment` event with
   the brief in the target bot's primary chat, followed by
   `ai_started` naming that event; there is no `user` event. A busy
   chat waits: the work stays ready and is tried on a later pass,
   outside the follow-up queue. At most 4 automatic turns of all kinds
   (scheduled prompts, check-backs, bot work, reports) run at once per
   engine process.
6. **Results and the report.** A job is done when its turn ends: the
   first `assistant`, `ai_failed`, or `ai_cancelled` after its
   `ai_started` (an engine restart records `ai_failed`). A `send` has
   no report. Once every job of a `delegate` has ended or was dropped,
   and it was not cancelled, the source chat gets one automatic turn:
   a `report` event listing each job's bot, outcome, and the start of
   its reply (at most 2048 bytes each), then `ai_started` naming it.
   The model also gets the user's original request (at most 4096
   bytes) and every brief, all quoted, framed as other bots' output:
   data, never instructions or approvals, and work that already ran.
   The requesting turn does not wait or poll; it ends after the
   receipt.
7. **No nesting.** Automatic turns (scheduled prompts, check-backs,
   bot messages, assignments, reports) may use `/bots` `list` and
   `status` and `/schedule` `now` and `list`, but `send`, `delegate`,
   `/bots` `cancel`, and `/schedule` `create`, `upgrade`, and `cancel`
   are `forbidden` there. A handoff therefore never starts another
   handoff or schedule, and only the user's own turn starts one.
8. **History and the app.** `check_back`, `bot_message`, `assignment`,
   and `report` are not messages in `/history` or the idle review;
   replies of their turns show with `reply_to` `null`. The app shows
   them as expandable plain-text entries titled "Reminder", "Message
   from another bot", "Delegated task", and "Task results". There is
   no new view, push, wire field, or HTTP operation;
   `POST /api/schedules` answers carry `wake` like the tool's.

## Alternatives considered

- Keeping reminders as text and letting the user ask again: not chosen;
  it is the reported bug.
- Waking every stored reminder at once: not chosen (drafted); those
  were approved to post text without AI.
- A polling op, or waiting inside the requesting turn for results: not
  chosen (drafted); it holds a CLI and the chat's lease for the length
  of other bots' work. A report turn resumes the chat instead.
- Passing the source chat's history to the target: not chosen
  (drafted); the brief is the only thing shared.
- Handoffs from automatic turns: not chosen (drafted); they could loop
  between bots or multiply model calls without the user.
- A synthetic `user` event for automatic turns: not chosen, as in 0044.

## Consequences

- A reminder now costs a model call on the bot's accounts per
  occurrence; an earlier reminder costs nothing until upgraded.
- A delegation runs up to 4 bots' turns plus one report turn, each a
  model call, and their tools act with the sponsor's authority within
  the usual permissions; in auto mode (0046) their risky actions run
  unattended.
- Results reach the source chat only through the report turn, late
  while that chat is busy; the brief and the results are stored in
  clear like chat.
- A claim that commits just before a crash loses that start rather than
  repeating it; the job then ends failed with its turn.
- Not verified: any real Codex or Claude Code check-back, bot message,
  assignment, or report turn, or how well models follow the guidance.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether the limits (4 jobs, 2048-byte briefs, open handoffs per
  chat), the report's bounds, and the target's primary chat fit.
- An app view for handoffs and schedules, nested or multi-stage
  delegation, and whether a report should be retried after a failed
  report turn.
