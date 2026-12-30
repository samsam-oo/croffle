# 0241 — Approval mode for all nine categories

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): ten categories, with `manage`.
- MCP setup default superseded by [0252](0252-bot-access-defaults.md)
  (proposed): Auto without a saved policy.
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Amends only the “Approval mode” exception in item 2 of
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
  also proposed.

## Context

A bot with eight categories on Auto and MCP setup on Manual showed Auto.
Choosing Auto left MCP setup unchanged. A user could still get approval
cards for setup with no indication in the summary that the bot would ask.

## Decision

1. Show Auto or Manual only when all nine categories agree. Show Custom
   for any mix, including the [defaults](0229-per-bot-approval-defaults.md):
   MCP setup on Manual and the other eight on Auto. Custom describes the
   current settings, not a third mode to save.
2. Choosing Auto or Manual under Settings → Bots → the bot → Access →
   Approval mode sets all nine categories for that bot, including MCP
   setup. Keep the individual choices. No migration, write on load or
   change to pending decisions.
3. Warn before the choice that Auto includes remote MCP setup. It does
   not grant [Manage croffle](0118-permission-to-manage-croffle-per-bot.md).
   With that permission and app tools on, anyone the bot answers in
   [Discord or Slack](0144-discord-learning-without-account-linking.md)
   can have it add a server by URL for itself without asking the owner.

## Alternatives considered

Showing Custom but keeping MCP setup out of Auto would still leave the
bot on Custom after the user chose Auto. Changing the default instead
would let some bots add servers without a new choice by the user.

## Consequences

Selecting Auto turns on both setup and tool calls. A bot could send
private data to a server supplied by someone in a channel without a
review of either step. To review setup, leave MCP setup on Manual and
change other categories individually.

The [requests eligible for automatic setup](../documents.md#mcp-setup-without-a-card)
stay the same. Other management approvals, sign-in, confirmation before
posting to friends and [secure form consent or grants](0237-vault-and-secure-forms.md)
remain separate.

## Open questions

None yet.
