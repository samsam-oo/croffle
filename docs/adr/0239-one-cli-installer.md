# 0239 — One CLI installer

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Owner direction: use one `cli` service and install all five CLIs by default.
- Proposed amendment: [0247](0247-vault-readers-per-workspace.md) changes
  only the workspace restriction in item 3 for automatic `op` and `dcli`.

## Context

[0227](0227-first-run-ai-clis.md) downloads AI CLIs on first startup
without redistributing them. [0228](0228-one-engine-image.md) uses a
separate installer container from the engine image. Under
[0237](0237-vault-and-secure-forms.md) item 4, operators must also supply
and configure external readers. The production engine has no general
package installation interface.

## Decision

1. Extend 0227 and 0228. Use `cli` for both the one-shot service and its
   private volume. Download Codex, Claude Code, 1Password CLI, Bitwarden
   Secrets Manager CLI and Bitwarden Password Manager CLI independently by
   default. Keep individual opt-outs. Use official releases, pinned integrity
   checks, bounded staging and matching installation receipts. A failed
   download or check makes only that command unavailable.
2. Keep credentials and profiles out of the installer. Mount the volume
   read-only on the engine at `/opt/croffle/cli`. Only AI commands go in
   `bin` on the AI `PATH`. Use absolute paths under `vault/bin` for Vault.
3. Amend only the reader default in 0237 item 4. Production, development
   and Dokploy Compose enable managed readers for the original workspace.
   Offer installed `op` and `bws` unless `CROFFLE_VAULT_PROVIDERS` is set.
   An explicit list replaces, never extends, the defaults. Empty or invalid
   configuration enables no readers. `bw` requires explicit configuration,
   an authenticated dedicated profile, an exact allowlist and a session key.
   Don't change native or standalone node defaults. Disable all downloads
   and managed readers in isolated Compose.
4. Installation isn't authentication. Keep credentials in Vault, not the
   deployment environment. Preserve explicit references, provider and item
   grants, on-demand reads and the ban on sync and import.

## Alternatives considered

A second installer would duplicate the download and verification policy.
Automatically offering `bw` would imply a usable profile and permission
for references the operator hasn't selected.

## Consequences

The first startup needs additional network access, disk space and trust
in vendor binaries. Distinct directories are not a sandbox. Keep the cache
private. Upgrade the [Compose files and engine image](../../README.md#quick-start)
together; the new cache is separate from account data. A healthy engine
isn't evidence of a working provider. See [reader setup and trust
boundaries](../security.md#external-vault-providers).

## Open questions

None yet.
