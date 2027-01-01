# 0421 — Reload channel settings without restarting

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner
- Owner direction, batch item 30: settings apply without restarting the
  channel or engine; replace only the affected adapter connection when its
  connection credentials change, without dropping or doubling messages.
- Drafted details: the reload boundaries, handling of an already claimed
  answer, and tests below. The direction is owner-directed; these details
  are not a separate owner approval.
- Amends [0076](0076-channel-connections-owned-by-one-bot.md) and
  [0097](0097-open-defaults-and-live-context-in-channels.md) only in how
  saved changes reach running channel adapters.

## Context

Managed Discord and Slack connections previously captured their whole
configuration for a provider session and worker. Every settings revision
aborted both, including an answer already in progress. The older linked
Slack, Discord and Telegram adapters also captured saved rooms and their
sponsor at startup. Incoming and outgoing webhooks are request-driven.

A permission change must not leave old authority available, and retrying an
interrupted answer can repeat a tool or a post whose result is unknown.
Changing a channel's display name has neither consequence.

## Decision

Keep managed provider listeners separate from their single inbox worker.
Decode each provider event with the latest enabled configuration; pin that
snapshot when accepting it. The worker reloads configuration before each
queued message. Access lists, room overrides, answer rules, context,
memory/profile, instructions, tools, typing, permissions and limits therefore
apply without replacing the provider session. Pruning also pins its policy:
a stale pruning pass cannot discard messages admitted by newer settings.

A credential generation change replaces only that connection's listener,
after awaiting the old listener's exit. Its worker and durable inbox stay.
Slack acknowledges only after acceptance; Discord keeps its resumable
position across policy revisions and credential rotation. Disabling,
removing, transferring or losing the sponsor stops work and invalidates
Discord replay eligibility, including a late drop of the old session.

An in-flight answer may finish after a name-only edit or identical re-save.
All other configuration fields, its sponsor and sealed credential generation
remain pinned before further actions or posting. A material change can end
that answer; it is not replayed. The boundary is the durable inbox claim,
not the start of a visible reply. A claimed message can therefore remain
unanswered after a simultaneous policy or credential change, even if no
external action happened. Still-queued messages are not flushed by ordinary
edits or credential rotation; they are re-evaluated under the latest policy.
Disabled, expired, transferred and newly forbidden messages retain their
existing discard rules.

The legacy linked adapters read saved room selection on each event without
reconnecting their sockets or polling session. Acceptance checks the same
selection while holding the settings row, so a concurrent relink cannot
store old-room text under the new room. The current saved sponsor is checked
and recorded. Telegram continues committing polling positions while
unlinked, without text. Outbound sends and approvals resolve current saved
routing, and refuse a room that changed after approval was requested.
Environment variables still supply credentials only at process start;
changing an external environment file cannot replace a running process's
environment. Saved routing wins live, while explicit environment room
variables seed it again at the next start.

Incoming webhooks read configuration and signing keys per delivery.
Outgoing webhooks read the selected connection and credentials per operation;
a prepared post for an obsolete target is refused, never redirected or
retried. No new table, column, migration or app RPC field is required.

## Alternatives considered

- Restart every adapter after any edit: rejected because it interrupts
  unrelated work and makes even a cosmetic edit discard an answer.
- Let running answers continue using old permissions: rejected because
  revoked tool access and private context must not remain usable.
- Automatically replay claimed answers: rejected because an external side
  effect may already have happened.
- Add a mutable live environment credential store: not implemented; managed
  connections already provide editable sealed credentials, while the legacy
  environment adapters have no such settings contract.

## Consequences

The implementation covers managed Discord and Slack, incoming and outgoing
webhooks, and the saved routing of all three legacy adapters. Focused tests
exercise same-session filter/routing changes, preserved queues and dedup,
single-listener credential replacement, cosmetic edits during a prepared
reply, stale-policy refusal, webhook key replacement, and linked-room
selection races. These tests and builds were not run by the delegated
editor; the coordinating agent verifies the joined changes.

No claim is made of exactly-once external delivery, provider replay outside
its own retention window, recovery of messages never delivered, or removal
of the existing queue expiry and rate limits. Real Discord, Slack and
Telegram, adverse networks and live credential replacement remain unverified.
User-facing behavior and limits are in [Channels](../channels.md#changing-settings-without-restarting).

## Open questions

None requiring a schema or screen change. Operational verification against
real platforms remains outstanding; see the shared status in
[CONTEXT.md](../../CONTEXT.md).
