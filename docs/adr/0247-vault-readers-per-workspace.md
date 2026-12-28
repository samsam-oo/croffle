# 0247 — Vault readers per workspace

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending review)
- Owner direction: let every local workspace connect installed 1Password
  and Dashlane independently. Use only its own credentials, items and bot
  grants. Don't share operator-configured programs or other accounts' data.

## Context

Under [0239](0239-one-cli-installer.md) item 3, only the original
workspace gets automatic engine readers. Other [local accounts](0163-local-accounts-and-friends.md)
need a node to connect either provider despite having their own Vault.
Installing a CLI gives the engine a program, not a signed-in account.
An operator override, however, can select a different program or profile.

## Decision

Amend only the workspace restriction in 0239 item 3. Offer the engine's
automatically discovered 1Password (`op`) and [Dashlane](0245-live-dashlane-logins.md)
(`dcli`) readers in every local workspace. Each person connects separately
in Settings → Vault. Use the workspace authenticated by the device or
running the bot, never an account selected by the caller. Keep credentials,
items, lock state and bot grants local to it.

Keep automatic `bws` and all explicit engine readers in the original workspace.
`CROFFLE_VAULT_PROVIDERS` replaces all defaults, even for `op` or `dcli`
pointing to the installed path. Enforce the same restriction when saving
and using connections as when listing readers. If the automatic reader
goes away, don't send a member's saved credentials to its replacement.
Keep the existing opt-outs. Add no setting.

A node still needs its own pairing, online connection, MCP scope and bot
grants. Never switch readers on failure. [Secure forms](0237-vault-and-secure-forms.md)
still require the original workspace's default browser.

## Alternatives considered

- Keep all engine readers in the original workspace: other users would
  need a separate reader host even for these two installed CLIs.
- Allow any reader named `op` or `dcli`: an operator override could then
  receive a member's credentials under the same name.

## Consequences

Members can test and browse their own connections without running a node.
They cannot submit a secure form through another workspace's browser.
All users must trust the engine host, operator and CLIs. Workspace checks
aren't an OS sandbox. See [setup](../../README.md#external-providers),
[reader trust](../security.md#external-vault-providers) and
[verification limits](../../CONTEXT.md#current-status).

## Open questions

None yet.
