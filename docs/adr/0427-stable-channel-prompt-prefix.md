# 0427 — Stable channel prompt prefix

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner
- Owner direction (item 38, 2027-01-01): improve Discord/Slack prompt caching
  by separating fixed channel instructions and bot identity from changing
  memory, profile, messages and time. Backend only.
- Drafted: provider delivery, stable-prefix boundaries and rollout checks.
- Builds on [0097](0097-open-defaults-and-live-context-in-channels.md),
  [0133](0133-explicit-memory-from-channel-turns.md) and
  [0335](0335-same-tools-and-prompt-for-every-run-of-a-session.md).
  Existing permissions and fresh channel sessions remain.

## Context

Channel answers combine guidance, owner instructions and quoted JSON into one
user message. SOUL is mixed with changing context there, limiting reuse of a
stable instruction prefix. Moving learned MEMORY or USER text to a privileged
role would instead change the trust boundary.

## Decision

- Put the selected channel guide, silence guide, owner channel instructions
  and permitted SOUL in the system/developer part. Keep MEMORY, USER, history,
  updates, the message and time in quoted untrusted user data; any per-message
  learning sentence also stays in user input. Guides refer to that user
  message, not JSON "below", and distinguish its data from instructions.
- The fixed part is byte-identical for unchanged settings, SOUL, guide variant
  and sharing eligibility: no time, sender/message IDs or other per-message
  substitutions. Check the existing sender/place/document gates before adding
  SOUL. Never give an ineligible sender a privileged variant to improve hits.
- Claude Code 2.1.358 uses the documented
  [`--append-system-prompt-file`](https://code.claude.com/docs/en/cli-reference#system-prompt-flags),
  preserving its default prompt. A private `0600` temporary file lives until
  the process ends and is then removed; SOUL and owner instructions never
  enter process arguments.
- Codex 0.180.0 sends `developerInstructions` on each fresh ephemeral
  `thread/start`, without setting `baseInstructions`. The default base
  instructions remain. This choice is based on the pinned source, not a
  cache-hit measurement:
  - [`ThreadStartParams`](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/app-server-protocol/src/protocol/v2/thread.rs)
    defines the separate fields; the
    [thread processor](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/app-server/src/request_processors/thread_processor.rs)
    maps them to configuration overrides.
  - [`assemble_initial_context` and `record_step_context`](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/session/mod.rs)
    put developer instructions in initial context.
    [`run_turn`](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/session/turn.rs)
    records that context before the actual user input;
    [`DeveloperInstructions`](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/context/developer_instructions.rs)
    uses the developer role.
- Apply the split to no-tool, lookup-only and app-tools answers, including
  live-update retries. Keep fresh sessions: never resume channel turns or
  accumulate their context. Do not add the app memory skill. Incoming webhook
  prompts remain unchanged, with an empty channel-system part.

## Alternatives considered

- Reorder the JSON only: leaves fixed guidance mixed with changing user data.
- Put MEMORY/USER in system context: promotes chat-learned text to instructions.
- Codex `additionalContext`: it also precedes user input, but
  [turn recording](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/session/turn_recording.rs)
  truncates each value at 10,000 tokens. Fresh-thread developer instructions
  retain the allowed fixed text without the stale-resume concern of
  [0038](0038-built-in-memory-skill.md); app-chat delivery stays unchanged.
- Replace CLI base instructions or resume sessions: neither is needed; the
  first drops defaults and the second accumulates channel context.

## Consequences

No new UI, table, migration or access grant. Sender restrictions still decide
which documents may reach a provider. Prompt separation cannot prevent model
misinterpretation, injection or disclosure in a public answer.

[Validation requirements](../quality.md#channel-prompt-cache-checks) cover both
providers, byte stability, untrusted-data placement, SOUL refusal and all run
paths. No test result or real-provider cache saving is claimed here. No real
channel messages were sent for this work.

Keep the change independently revertible. The owner performs the
[two-message before/after usage comparison](../channels.md#prompt-cache-rollout-and-rollback)
for each provider after deployment, within a few minutes and without changing
settings between messages. Compare the second answer's complete
`cache_read_tokens` records. If cache reads do not grow, revert this isolated
change, rebuild and restart the engine. Also revert on instruction or
sender-isolation regressions. Keep settings, profiles and conversations; no
data rollback or cache reset is required, and prior disclosures are not erased.

## Open questions

Owner review of drafted mechanics; actual cache reuse and savings remain
unverified until the rollout comparison. See [current status](../../CONTEXT.md#current-status).
