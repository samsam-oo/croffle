# 0419 — Engine updates, bounded drain and restart recovery

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (short interruption, reconnect and no repeated external effects); implementation details drafted

## Context

The owner accepts a few seconds without an engine during an update. Apps
and nodes reconnect themselves; unfinished safe work continues. An
interrupted operation must not be mistaken for a failed operation and sent
again. This changes the restart and production-stop behavior described in
[0037](0037-send-during-a-reply-and-paged-history.md) and
[0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md).
Question cards retain the continuation in
[0431](0431-questions-without-a-deadline.md).

## Decision

### One writer, bounded stop

The engine has one active writer per database/workspace. SIGTERM closes
admission to new turns and automatic workers, allows about five seconds
for existing work, including active ACP sessions in opened workspaces, to
finish. Health becomes unavailable during this stop. App, media and node
links then receive WebSocket 1012 with `reconnect`, sharing a one-second
bounded close deadline. Startup migrates and
recovers before admitting work. This is a short interruption, not live
migration, multi-engine serving or an exactly-once external-service
protocol. Decisions for accepted work remain usable until the idle seal:
app approvals and ACP answers, decisions and Stop continue to work. Normal
drain waits for accepted RPC passes to deliver their final durable events.
SIGUSR1 development draining remains distinct.

### Durable recovery and an execution fence

Migration `0215` adds only internal columns and partial indexes to the
existing `event_records`, under its existing forced workspace RLS. Nothing
is added to event views, public wire events or another table. A direct
app message records its recovery eligibility in its accepting transaction.
A per-message model or account choice remains ephemeral per
[0040](0040-account-and-model-for-this-chat.md). Those requests cannot
resume safely: never save the choice or retry them with the default
account. Attachments and reply links remain
on that same user event. Queued direct follow-ups survive in cursor order,
at most the existing eight-place queue bound per chat; typed node actions
that were never accepted are not reconstructed.

On startup the old turns end once as `ai_failed: interrupted`, pending
approvals expire and leases are released. A direct request resumes at most
once, with the original device, bot and message, only if there
was no possible mutating call, steering uncertainty, group/connected-app
routing, pending question, cancellation or revocation. No new `user` event
is manufactured. Earlier recovery items precede later queued messages;
new messages receive `unavailable` while earlier recovery is waiting.
Claims, attempt accounting and a replacement turn commit together. Four
automatic turns may run concurrently; candidate reads are bounded.
Withdrawn/deleted messages and revoked devices cannot be claimed.

Before polling any potentially mutating tool, commit an effect fence and
bounded call-identity digests. Failure to commit refuses execution. This
includes shell calls labeled as reads, MCP discovery that can start a
program, MCP calls whose server claims they only read, node/ACP actions,
settings, browser/desktop inputs and side channels. An error does not
clear the turn's fence: scripts can fail after partial effects. Question
cards receive the same digest snapshot in that transaction, including
concurrent calls, so a crash cannot lose an effect between checkpoints.
Identities also remain after returned errors: unlike the earlier
relaxation in 0431, neither a failed script nor a post-dispatch validation
error proves that no effect happened. Same-turn intentional retries remain
possible; inherited late-answer continuations conservatively refuse an
identical attempted operation.

A fenced interrupted turn is never replayed as its original request.
Instead its bot receives a separate **interrupted-unknown** inspection and
report turn: the result may already have happened, so check evidence and
tell the user what is unknown. An execution allowlist permits only bounded
local history/document/job/ACP reads and node file reads. Commands, MCP
calls/discovery, browser actions, approvals, questions, settings, sends and
other writes fail closed even if a caller labels them as reads. The
report itself is not retried if cut. A clean retry later cut after an
effect may still get this one read-only report.

Handoff jobs and reports consult the same pre-dispatch fence in addition
to their existing log guards and one-retry accounting. A queued node frame
may have reached the node even if its caller never saw an acknowledgement;
that uncertainty never authorizes a resend. ACP recovery discards queued
intents, marks unfinished sessions failed with `interrupted_unknown`, and
wakes the owning bot to inspect/report instead of resending start, prompt
or approval. A node-side process can still have run. Untimed question cards
keep their own durable answer continuation rather than replaying the
interrupted request or producing another card. Stop and an accepted
message retain their cancellation rules.

### Checked Compose replacement

For an engine-image-only update, stop the canonical engine using bounded
drain, then run an isolated candidate from the exact requested image ID.
Its `upgrade-check` entry point performs migration/runtime/secrets checks
and serves health only: no recovery, workers, node links or user turns.
Probe it, remove it, then start the canonical engine pinned to that
identical image ID with `--no-deps`. Only the canonical engine recovers and
runs work. Never let candidate and canonical writers overlap, and never
switch to an image tag that can change between probe and start.

A failed candidate leaves the engine stopped with an actionable failure,
not a false successful switch. Do not automatically downgrade after
migrations: restore a tested database/volume backup or use a compatible
forward fix. Preserve the original Compose project, environment, ingress
and unrelated overrides. CLI, browser-service and PostgreSQL changes use
the offline upgrade procedure, not this engine-only path.

## Alternatives considered

- Replay every interrupted prompt: rejected because a missing result does
  not prove an operation never happened.
- Trust outcome events or MCP read annotations: rejected because a crash
  can precede the outcome, and an external program's annotation is not an
  execution guarantee.
- Give an uncertain original request to an unrestricted new turn with a
  warning: rejected; the read-only boundary must be enforced, not merely
  suggested to the model.
- Run a normal candidate beside the current engine: rejected because both
  could recover, schedule or dispatch work against the same database.
- Full zero-downtime blue/green migration: not chosen; the owner explicitly
  accepts a short interruption.

## Consequences

Back up the database, profiles and keys before migration `0215`. The new
metadata is not reconstructible for requests accepted by an older binary:
older unfinished direct requests are not guessed from chat history.
Existing handoff log guards remain conservative. Recovery does not make
external APIs transactional, stop an already-delivered node command, or
identify semantically equivalent actions with different arguments in a
later user-authorized task. It never silently retries unknown execution.

No app UI changes or new public RPC are required. Clients must retain their
existing reconnect and cursor replay behavior. The downtime also includes
migration, health probes and canonical startup. A bounded shutdown does
not bound the duration of database migrations or client reconnect delays.

## Open questions

None yet.
