# 0235 — Use assigned app accounts by ID

- Status: proposed
- Extended by [0331](0331-lookups-without-a-card.md) (proposed): MCP setup
  Auto also covers looking up apps and existing connections at the provider.
- Date: 2026-12-28
- Deciders: project owner
- Owner direction: remove the account picker, let the bot use all accounts
  it has access to and avoid a redundant approval when renaming an account
  with full permissions. The exact scope of Auto below is proposed.
- Supersedes the account choice in [0070](0070-optional-integration-providers.md)
  (including the example), also for [existing connections](0091-use-existing-composio-connections.md)
  and [tool search](0111-find-service-tools-by-query-before-the-browser.md).
  Amends [0104](0104-the-ai-manages-croffle-itself.md) item 3,
  [0118](0118-permission-to-manage-croffle-per-bot.md) item 1 and
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  items 3 and 6, including the effects on [alerts](0127-notifications-on-mac-iphone-and-web.md),
  [Inbox](0172-personal-inbox.md) and [chat previews](0184-inbox-ideas-and-chat-blockers.md).

## Context

A bot assigned Work and Personal Gmail could not check both inboxes on a
schedule. Even removing one assignment could leave a prompt for the other.
Separately, asking a bot to rename an account could require approving both
its settings lookup and its label change despite enabling automatic setup.

## Decision

1. In turns with `/mcp` access, each account assigned to the acting bot is
   a separate target, including in unattended turns. `list` gives local IDs
   and names. `tools` and `call` name one ID. Checking both inboxes takes
   two calls. Do not pick a default, repeat a call on another account or
   redirect a stale ID, even when only one account remains.
2. Retire the choice card and remaining-account confirmation. No choice
   state in tool results, settings, Inbox, chat previews or alerts. Remove
   `/api/integrations/choices`, its events, `confirm_bot_ids` and `confirm`.
   Keep assignment, status, sign-in and generation checks. **MCP tools**
   on Manual still requires approval of each exact call on one account.
3. In a reply to the user's own app message, **Manage croffle** plus
   **MCP setup** on Auto also covers `/manage` `integrations` and
   `change_integrations` with `op: rename`. Use the same settings access
   and validation as the user's device. Reading settings or changing a
   label does not grant tool access. Manual asks separately for each.
   Other integration changes still ask, including assignment, removal,
   credentials and sign-in. No new channel operations.

## Alternatives considered

- Keep the picker only for writes: it would still block assigned accounts
  even when the user chose Auto. Manual already covers writes and reads.
- Skip approval for all integration changes: a bot could grant itself an
  account. A rename does not need that authority.

## Consequences

Migration `0115` closes open account choices and keeps past decisions
as history only, never as access rules.
Existing assignments and saved modes stay in effect. A bot may now act on
an unintended account without waiting, including in scheduled work, and
an automatic setup request may expose account metadata to the model or
change a label people rely on. [Review access before upgrading](../../README.md#integrations-composio).
Update clients with the engine. Real provider behavior is unverified.

## Open questions

None yet.
