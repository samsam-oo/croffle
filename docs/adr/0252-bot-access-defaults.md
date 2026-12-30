# 0252 — Bot access defaults

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): ten categories; `manage` is Auto without a saved policy.
- Date: 2026-12-28
- Deciders: project owner (defaults requested; upgrade details proposed)
- Supersedes only the defaults in [0118](0118-permission-to-manage-croffle-per-bot.md)
  items 2–3, [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  item 2, [0229](0229-per-bot-approval-defaults.md) and
  [0241](0241-approval-mode-for-all-nine-categories.md) item 1.

## Context

With no saved choices, MCP setup alone used Manual. Access showed Custom
before the user changed anything. The owner wants Auto and Manage croffle
on by default.

## Decision

Apply two independent defaults to new and existing bots. Without a saved
approval policy, use Auto for all nine categories. Without saved permissions,
allow Manage croffle. Changing Approval mode never changes that switch.

Do not backfill or overwrite choices. Keep explicit off, mixed policies and
legacy seven-field policies (MCP tools inherit Commands and files; MCP setup
stays Manual). Keep pending decisions, mandatory checks and the limits on
[which requests can skip review](../documents.md#mcp-setup-without-a-card).

## Alternatives considered

Showing Auto for a mixed policy would hide prompts. Rewriting stored choices
would override users who deliberately restricted a bot.

## Consequences

After upgrade a bot may gain either or both capabilities. With app tools,
anyone it answers in Discord or Slack can have it add their MCP server and
send data there without review. Before resuming channel access, review each
bot under Settings → Bots → Access. Turn off Manage croffle to block management,
or set MCP setup and MCP tools to Manual to review additions and calls.

## Open questions

None yet.
