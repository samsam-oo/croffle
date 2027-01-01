# 0304 — Resumed and nested delegation

- Status: proposed
- Amended in part by [0419](0419-engine-updates.md) (proposed):
  tighter safety checks before restarting a job or report.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 3, other automatic turns may hand on work too, within
  limits.
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given on 2026-12-29 (summarized): resume delegated work
  after a restart of the engine, and let a bot that received delegated work
  delegate again. Every number, limit, state, text, and rule below is
  drafted, not decided. OpenMausBot is a methodology reference only; no code
  is taken.
- Amends in part (proposed)
  [0045](0045-check-back-reminders-and-work-between-bots.md): items 5 (a job
  or report starts at most once), 6 (when a job is done), and 7 (no nesting),
  and its open questions on nested delegation. Its other rules stand.

## Context

A job ended with its turn. A restart of the engine therefore turned a long
piece of delegated work into `failed (interrupted)`, and a cut report left the
user without the results of work that had finished. Repeating work blindly
is no answer either: some of its steps may have taken effect.

Only the user's own turn could delegate. A bot asked to prepare something
larger could not give parts of it to a bot that suits them better. Free
nesting could loop between bots or multiply model calls without the user, the
reason 0045 gave against it. Waiting for a nested result must not hold a
turn, a lease, or one of the few automatic turns that run at once.

## Decision

1. **One more start after a restart.** Startup recovery ends a cut turn with
   `ai_failed` `interrupted`, and nothing else ends one so. A job or one-way
   message whose turn ended so becomes `pending` again, and a cut report's
   handoff `open`. Each starts once more through the normal launcher.
   `cut_turn` (migration 0133) names the cut turn and spends that start: a
   second cut ends a job as `failed`, which is reported, and leaves a report
   as it is. Any other failure is not repeated, nor is a turn the user had
   asked to stop, nor work whose handoff was cancelled.
2. **It is told so.** The cause event of the second start begins with
   `Resumed after a restart.` and a blank line, and the prompt says that some
   steps may already have taken effect and to check files, messages, and other
   effects before repeating anything. The events of the first attempt stay.
   Work that may have sent something outside is not started again: a cut turn
   that was allowed a Discord or Slack action that does not only read, `/say`,
   `/react`, a webhook, or an `/mcp` call. Such a job ends as `failed`
   (`interrupted`) and is reported so; such a report stays cut.
3. **A job may delegate.** The turn that starts a `delegate` job may use
   `delegate`, and `cancel` what that job delegated. `send`, schedules, and
   any bot work from other automatic turns, reports included, stay
   `forbidden`. The delegating bot's own approval policy decides. The new
   handoff keeps the sponsor of the first one, whichever device approves it,
   so revoking that device ends the whole tree.
4. **Limits of a tree.** Counted from the first handoff: at most 4 levels and
   24 jobs, ended ones included (`limited`). A target that delegated on the
   way to this job, the first bot included, is refused (`invalid`), so work
   never circles back. The 4 open handoffs per chat still apply. All of it is
   checked before anyone is asked and again under a lock on the tree's first
   handoff, which every change of a tree takes.
5. **Waiting.** A job whose turn ended, finished or failed, while it has open
   handoffs of its own is `waiting`. It holds no turn, no lease, and no
   automatic turn's place, and a restart does not repeat it. The report turn on those
   handoffs starts in the job's chat, gets the assignment quoted, and becomes
   the job's turn. Its reply is the job's result, reported one level up. With
   several handoffs, the reply to the last report counts.
6. **Stopping.** `cancel`, Stop on a job's turn, and deleting a bot cancel
   everything below that has not started: jobs, waiting jobs, and reports.
   Running turns go on and stop through their own chat. A job that waited for
   handoffs which were all cancelled is `cancelled` too, since its result never
   comes, and is reported so.
7. **Not the user's news.** The report turn inside an assignment answers a
   bot, not the user. Like an assignment it reads no notes or earlier messages
   of a chat that has notes, sends no notification, and is not in the
   inbox. The report to the user's own chat is, as before.

## Alternatives considered

- Resuming the CLI's own session where it stopped: not evaluated in depth;
  the engine cannot tell which steps of a cut call took effect.
- Repeating without a limit, or after any failure: not chosen; a turn that
  brings the engine down would do so forever, and other failures repeat
  model calls that would mostly fail again.
- Keeping the job's turn open while it waits: not chosen; it holds a CLI and
  a lease, and 4 waiting jobs would block every automatic turn.
- Making the deciding device of a nested handoff its sponsor: not chosen; a
  tree could then lose parts, and a waiting job its result, by revoking one
  of several devices.
- Reporting a job as `done` with its last words when what it waited for was
  cancelled: not chosen; that reply only says what it handed on.

## Consequences

- One request can start up to 24 jobs and their report turns, each a model
  call. In automatic mode nobody is asked in between; manual "Bot handoffs" on
  a bot makes it ask before it hands anything on.
- A resumed job may repeat a step whose effect it does not notice. The engine
  only rules out channels, webhooks, and MCP. What `/run`, `/job`, the browser,
  or a desktop did, such as a command that uploads or a form that was
  submitted, is not in the log; there the prompt asks the model to check.
- A job cut after an MCP call that only read is not resumed either, since the
  log does not say what a tool does.
- Which report turns belong to an assignment is read from the stored handoff.
  Revoking the sponsor deletes it, after which old replies of such turns can
  count as the chat's own in the inbox.
- The app shows a report inside an assignment like any other report, and
  neither `waiting` nor the tree.
- Not verified: a real Codex or Claude Code turn that is resumed or delegates
  again, and how well models follow the guidance.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether 4 levels and 24 jobs fit, and whether the app should show the tree.
- Whether a user's own turn cut by a restart should be resumed; not part of
  this decision.
