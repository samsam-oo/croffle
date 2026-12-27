# 0234 — Refresh models and choose a custom ID

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (reported missing current models; details proposed)
- Amends [0036](0036-guided-sign-in-and-models-from-the-clis.md) item 4
  and [0092](0092-default-model-in-settings-and-for-a-new-bot.md) item 4.
  Supersedes [0029](0029-per-conversation-model-choice.md) item 3 only
  where it limits entering custom IDs to Settings.

## Context

“New bot” showed Sonnet 5.5. [Anthropic's model configuration guide](https://code.claude.com/docs/en/model-config#model-aliases)
requires Claude Code 2.1.354 or later for Sonnet and Opus 5.6. The previous
pin was 2.1.352. Even with an updated CLI, a cached list can be stale and
a model reported only as the resolved default had no entry of its own.
Which models an account can use is still up to the provider.

## Decision

1. Update the Compose pins to Claude Code 2.1.358 and Codex 0.180.0 under
   the existing [verified installer policy](0227-first-run-ai-clis.md).
   Keep reading the signed-in account's CLI, not a built-in model list.
2. `POST /api/ai/models` accepts an optional boolean `refresh`. Omitted
   or false uses the existing cache. True requires an answer from a probe
   completed since the request arrived. Overlapping requests for the same
   profile share that probe. Its result replaces the old success or failure
   under the usual lifetimes. No prompt or turn is sent. Account access,
   sign-in checks, response fields and error codes stay the same.
3. When Claude Code's `default` resolves to an ID no listed alias or
   explicit model runs, list that checked ID as the default with its
   reported capabilities. Use the family and version from a plain Claude
   ID, otherwise the ID itself. A family-only label can also take its
   version from an explicit model ID when there is no `resolvedModel`.
   “Auto” still sends no model; choosing an alias still sends that alias.
4. In “New bot”, including “Import a bot”, choosing a signed-in account
   requests a fresh list. “Refresh models” asks again. “Custom…” allows a
   model ID under the same validation as Settings, including when the CLI
   returns no list. A disappeared selection is not silently changed to a
   custom ID or another model. Bot creation and import use the existing
   account and model fields.

## Alternatives considered

Hardcoded names would overstate availability and grow stale. Discarding
all caches would add CLI starts to unrelated lookups and Fast mode checks.
Refreshing alone cannot make an older executable support a new model.

## Consequences

Selecting an account can now start a CLI even when its cache is fresh.
The CLI may contact its vendor. Refresh does not install a new CLI or
verify access to a typed model; the provider can still refuse it at run
time. An older engine rejects the new request field. See the
[operator guide](../ai-engines.md#models-effort-and-fast-mode).

## Open questions

Owner acceptance and the lists returned by real signed-in accounts.
