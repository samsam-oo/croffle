# 0257 — 1Password usernames and item edits

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending review)
- Owner direction: browse each connection separately, show Login usernames
  to the user and authorized bots, and let only the paired user edit the
  original item after verifying it has no passkey on every save.

## Context

A connection label can look like a username but says nothing about which
account a Login signs in to. Editing a local copy wouldn't update the
credential that live lookup uses. Amend browsing and disclosure in
[0240](0240-vault-provider-browsing-and-device-approval.md),
[0243](0243-onepassword-connection-grants.md) and
[0244](0244-live-onepassword-logins-in-secure-forms.md).

## Decision

1. Open **View items** for one connection. For a 1Password Login, show
   its username when available, even if it matches the connection name.
   Never infer it from the connection, a summary or other fields. Allow
   the same exception in authorized private `catalog` and `search` results
   and the secure form picker. Keep [automatic selection](0248-automatic-secure-login.md)
   and bot grants unchanged.
2. Require an unlocked Vault, a paired device, the current epoch and
   connection revision, a matching item version and a permitted reader
   without an exact allowlist. No bot tool can edit. On explicit save,
   replace only the supplied title, primary website or supported existing
   fields in 1Password. Don't reveal the other values or keep a local copy.
3. Pipe the edited item to the CLI privately. Refuse signs of a passkey,
   but [the CLI may omit them](https://www.1password.community/developers-76/edit-items-json-without-losing-passkeys-23882).
   Warn that [JSON edits erase passkeys](https://www.1password.dev/cli/item-edit#edit-an-item-using-a-json-template)
   and require a fresh confirmation even for a title change.

## Alternatives considered

Hiding a username equal to the connection name would hide legitimate
matches. Field assignments on the command line could expose replacements
to other processes.

## Consequences

Existing grants can disclose personal identifiers to the AI provider.
Write access lets paired devices change shared originals. A website edit
can change where automatic sign-in is eligible. If unsure about a passkey,
edit in 1Password instead. See [setup](../../README.md#external-providers)
and [limits](../security.md#editing-1password-items). Live edits are unverified.

## Open questions

None yet.
