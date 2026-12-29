# 0046 — Automatic approval by default, manual approval as an option

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Partially superseded by [0229](0229-per-bot-approval-defaults.md)
  (proposed): the environment setting in item 1, retained as a fallback
  by 0053, no longer applies.
- Note: on 2026-12-20, after seeing an "Approval needed" card wait for a
  reminder and the list of actions that ask for approval (schedules,
  skills, SOUL changes, Computer Use, risky node commands, and risky
  channel text), the owner directed (summarized, owner-directed, not
  drafted defaults): keep the approval system, but allow all of these
  by default without asking. The variable, its values and failure
  rules, the event shapes, and the stored rows below are drafted for
  this change and not approved by the owner.
- Amends, in part: [0007](0007-pairing-and-authentication.md)
  (accepted: "only risky actions require explicit user approval"),
  [0016](0016-m2-core-pairing-events-chat-approvals.md) item 6,
  [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
  item 5, [0019](0019-m5-channels-hosted-push-and-telemetry.md)
  items 4 and 6, [0023](0023-agent-channel-tools.md) item 4,
  [0031](0031-bot-documents-memory-and-search.md) item 4,
  [0039](0039-agent-history-task-skill-and-node-tools.md) item 5, and
  [0044](0044-scheduled-reminders-and-prompts.md) items 4 and 7. Each
  of them describes the manual mode below, which keeps that behavior
  unchanged; their texts are not rewritten.
- Superseded in part by:
  [0286](0286-cancel-reminders-of-finished-work.md) (proposed), only item 4:
  the turn of a repeating schedule may cancel that schedule.
- Amended in part by: [0053](0053-approval-settings-per-bot.md)
  (proposed; the owner's 2026-12-20 correction that the approval mode
  must be configurable per bot): each bot has its own stored approval
  policy of seven categories, set in Settings → Bot settings and read
  at each decision; `CROFFLE_APPROVAL_MODE` remains only the fallback
  for bots without one; the risk classifier runs in both modes, so only
  gated actions read the policy. The rest of this ADR stands.
- Superseded in part by:
  [0088](0088-shell-commands-kept-out-of-the-shared-log.md) (proposed),
  only item 3 where `ai_tool` holds the exact action and `result` the
  output, and only for the AI's `/run`: the log holds a label and a fixed
  outcome instead. What runs without asking is unchanged.

## Context

Since M2 a risky action waits until an active device approves it
([0016](0016-m2-core-pairing-events-chat-approvals.md) item 6); M3
gated every Computer Use action, M5 and
[0023](0023-agent-channel-tools.md) risky channel text,
[0031](0031-bot-documents-memory-and-search.md) agent SOUL changes,
[0039](0039-agent-history-task-skill-and-node-tools.md) skill
activation, and [0044](0044-scheduled-reminders-and-prompts.md) every
schedule. A single operator using their own engine meets these cards
for work they just asked for, and a turn blocks until they answer. The
owner wants the system kept but the waits gone by default.

Forces: authentication, node pairing and grants, the secret guard,
validation, cancellation and leases, the restrictions on automatic
turns, and revocation are independent of approvals and must not
weaken; schedules and skills store the approval they were made under;
the wire protocol and the app should not change; requests already
pending when the setting changes must not be decided for the user.

## Decision

1. **One engine-wide setting.** `CROFFLE_APPROVAL_MODE` is `auto`
   (the default while unset) or `manual`. Any other value, including an
   explicitly empty one, stops the engine at startup like other
   malformed configuration. It is read once at startup; changing it
   needs a restart. It is not a database setting and has no UI.
2. **Manual mode** is the behavior of the ADRs listed above, unchanged:
   risky node commands typed in chat or sent by the agent, every
   `/computer` action, risky channel text, agent SOUL edits and
   relinks, `/skill enable`, and `/schedule create` wait for an active
   device's decision.
3. **Auto mode** decides those new requests at once, as allowed:
   - a risky command typed in chat, `/computer` included, takes the
     route of an allowed command, dispatched as the sending device;
   - a risky node or channel call of the agent is recorded and
     dispatched like an allowed one (`ai_tool` with the exact action,
     then its `result` or `error`, as the turn's device);
   - an agent SOUL `edit` or `link` is validated and written like any
     other `/doc` write;
   - `/skill enable` and `/schedule create` write `ai_tool` with only
     the verb and operation (`/skill enable`, `/schedule create`) and a
     `result` `ok` or an `error` fault code; the skill activation or
     schedule still references an approved row in `croffle.approvals`
     holding the exact approval text, the turn, and the turn's device
     as both requester and decider at the time of the operation,
     written in the same transaction, so revocation and the stored
     bound data work as before.

   No `approval_requested`, `approval_approved`, or `approval_denied`
   event, pending card, or OLLO approval push is produced, and the
   `ai_tool`, `result`, and `error` events carry approval `0`.
4. **What does not change in either mode.** Device and node
   authentication, node pairing and per-node scopes and the node's own
   root and scope checks, the secret guard, parsing, validation, and
   limits, the running-turn and lease checks, cancellation, revocation,
   the room binding of channel posts, and the restriction that a
   scheduled turn cannot create or cancel schedules. Only manual mode
   uses the risk classifier: in auto mode the typed and the agent's
   node and channel gates decide before classifying, so the
   classification is not computed; parsing and every check above still
   run.
5. **Only new decisions.** A request already pending when the engine
   starts in auto mode stays pending and is approved, denied, or
   expired as before; switching back to manual approves nothing
   retroactively.
6. **Tests and demo.** Engine constructors default to auto; tests of
   the approval flow and the end-to-end demo (which denies and approves
   risky actions) select manual explicitly.

## Alternatives considered

- Removing the approval system: rejected by the owner, who asked to
  keep it.
- A per-action or per-bot choice, or a toggle in Settings: not chosen
  for this change; the owner asked for one default, and a stored
  setting would need new UI and wire fields.
- Auto-approving by writing `approval_requested` and `approval_approved`
  events at once: not chosen; it keeps the cards' noise in the event
  log and pushes for decisions nobody makes.

## Consequences

- By default nothing the agent or a device asks for waits for a human:
  destructive, credential-reading, privilege-raising, and
  data-transferring commands, Computer Use input on a node's screen,
  sensitive-looking channel posts, SOUL rewrites, standing skills, and
  schedules all take effect at once. Prompt injection through external
  data (channel messages read with `/recent`, document or history
  text, tool output) can therefore cause those effects without a human
  check; the classifier and approvals no longer stand between them.
- Scheduled prompts run unattended with the creating device's authority
  and, in auto mode, their risky actions run without anyone present.
- The limits that remain are node grants and roots, revocation, the
  secret guard, and the automatic-turn restrictions. An operator who
  wants the M2 to M7 behavior sets `CROFFLE_APPROVAL_MODE=manual`.
- Approval rows for skills and schedules still exist in auto mode, so
  "approved by" names the requesting device.
- Not verified: any real Codex or Claude Code turn in either mode.

## Open questions

- Whether this ADR is accepted, and whether the variable, values, and
  event shapes stay as drafted.
- Whether some actions (for example Computer Use or SOUL) should stay
  manual by default, or the mode should be per bot or per node.
