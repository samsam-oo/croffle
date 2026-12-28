# 0229 — Per-bot approval defaults

- Status: proposed
- MCP setup default superseded by [0252](0252-bot-access-defaults.md)
  (proposed): Auto without a saved policy.
- Date: 2026-12-28
- Deciders: project owner (removal requested; details pending review)

## Context

The owner asked to remove `CROFFLE_APPROVAL_MODE`. It made the same bot
without saved approval settings behave differently on Dokploy, which set
`manual`, and on installations that left the variable unset.

## Decision

The engine neither reads nor validates the variable. There is no replacement
or migration. Without a saved policy, a bot uses Auto for eight categories
and Manual for MCP setup on every deployment.

This supersedes only the environment setting in
[0046](0046-automatic-approval-by-default.md) item 1, retained as a fallback
in [0053](0053-approval-settings-per-bot.md) item 3 and used for Skills in
[0109](0109-automatic-learning-on-by-default-and-set-per-bot.md) item 3 and
MCP tools in [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
item 2. Saved policies, pending requests and independent mandatory approval
checks are unchanged.

## Alternatives considered

Copying the former Manual setting into each bot's policy would preserve
prompts but turn a deployment default into saved user choices.

## Consequences

**Before upgrading** from Dokploy or another installation that relied on
`manual`, save Manual under Settings → Bots → the bot → Approvals for each
bot that should keep asking. Otherwise new actions in eight categories,
including risky commands and MCP calls, can proceed without a prompt.
Choose Manual separately for new bots as needed.

## Open questions

None yet.
