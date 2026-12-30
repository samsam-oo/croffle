# 0243 — 1Password connection grants

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Amends 1Password discovery and grants in
  [0237](0237-vault-and-secure-forms.md) items 2 and 4 and
  [0240](0240-vault-provider-browsing-and-device-approval.md) items 1–4.
- Proposed amendment: [0270](0270-one-approval-per-sign-in-and-cached-login-names.md)
  keeps login names for secure forms in the engine's memory and reuses them
  for 5 minutes. `catalog` stays live, and nothing is synced or imported.
- Proposed amendment, 2026-12-29: [0320](0320-one-list-of-1password-names-kept-up-to-date.md)
  keeps those names for up to a day and looks them up ahead.
- Proposed amendment, 2026-12-30: [0334](0334-all-bots-for-the-vault.md) lets
  a connection be on "All", bots created later included. Its links follow.

## Context

Users want to look up what their service account can see without
registering items, selecting fields or granting access a second time.

## Decision

1. Show a live, filterable list across the connection's accessible vaults
   in Settings → Vault. Open an item for field labels and kinds. Remove
   1Password from **Add item**, including manual references and field
   selection. Keep the lock, reader restrictions and exact allowlist
   rule: test only, no browsing.
2. Let the connection's bots use [`/secrets` `catalog`](../documents.md#agent-tool-secrets)
   in private chats to list providers, vaults, items and fields on demand.
   Return metadata only, never values, references or CLI output. Don't
   sync, import or cache entries. Lookup doesn't match forms, fill fields,
   sign in or submit anything. Keep `search` limited to saved items.
3. For existing links with an exact HTTPS origin, the connection's current
   bots inherit automatic item approval. Without an origin or authorized
   bots, the link grants no use. Unattended submission still requires an
   explicit current saved item revision, matching fields and form targets
   at that origin, and Computer use on Auto. Keep expiry and dispatch
   checks. Other sources' rules don't change.

## Alternatives considered

Registering items would leave newly accessible items out of searches.
Copying grants onto old links would let them diverge from the connection.

## Consequences

[Review connection access before upgrading](../../README.md#vault-and-secure-forms).
Authorized bots can now see names and labels even for unlinked items.
Limit the service account at the source.
Existing links with an origin can become available to more bots and work
without a prompt even if previously set to Ask. No saved data needs to be
rewritten. Adding or removing bots changes access immediately across all
those links. Removal cannot recall a submission or end a site session.

## Open questions

None yet.
