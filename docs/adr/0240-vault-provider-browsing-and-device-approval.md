# 0240 — Vault provider browsing and device approval

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Owner direction: let users find and link 1Password fields without a
  sync or import. Remove Vault passkeys entirely.
- Proposed amendment: [0242](0242-browser-action-approvals.md) replaces
  only the extra browser approval requirement retained in item 4.
- Proposed amendment: [0261](0261-browser-answers-that-show-the-page.md)
  changes how a turn's actions follow each other in the protected browser
  of item 4.
- Proposed amendment: [0243](0243-onepassword-connection-grants.md)
  replaces 1Password field selection with live lookup and connection grants.

## Context

Typing a reference requires knowing the provider's addressing rules. A
user who can't resolve one needs to distinguish a connection problem
from a mistake in the reference. Giving a bot the provider inventory
would disclose accounts the user never intended to share. Separately,
Vault approvals need to work from paired devices without a second
credential tied to a particular croffle address.
Reusable templates also ask users to understand a separate collection
of field definitions before they know whether they'll reuse them.

## Decision

1. Supersede the prohibition on listing in [0237](0237-vault-and-secure-forms.md)
   item 4 and [0238](0238-vault-lock-and-browser-approvals.md) item 5
   only for explicit actions on a saved 1Password provider. A paired
   user can test the connection, list vaults, search the titles in a
   selected vault and inspect the fields of one chosen item. With an
   exact reference allowlist, permit the test but no listing. Keep the
   [reader defaults](0239-one-cli-installer.md) unchanged.
2. Require an unlocked workspace, current epoch, active device and current
   provider revision. Use only the selected engine or authorized node
   reader. Run fixed, bounded CLI operations in a short-lived worker.
   Return only identifiers, labels, field kinds and references built
   from IDs. No raw output, account details from a test, value previews,
   background scans, retained inventories or fallback readers.
3. Picking fields populates the same editor as entering references by
   hand. Save only on explicit submission. Encrypt the references and
   resolve them at use time. A bot can filter eligible saved item names
   at the exact HTTPS origin, never search the provider. Linked items
   require both item and provider grants.
4. Supersede item 3 of 0237 and the passkey requirement in item 1 of
   0238. Remove registration and verification, discard stored registrations
   on upgrade and advance the epoch for affected workspaces. Keep device
   authentication, lock state, per-use consent, automatic grant rules and
   protected browser approvals. This doesn't add a site sign-in method.
5. Replace the workspace templates in item 2 of 0237 with starting
   fields chosen in **Add item**. Default **Item type** to **Login**.
   Users can define fields on the item itself. A one-time migration
   removes reusable definitions only. Existing items already have their
   own fields, so neither local values nor provider references need
   to be re-entered.

## Alternatives considered

- Importing an inventory would retain unrelated account information and
  introduce stale copies. Manual references alone make selection harder.
- Keeping verification just for existing enrollments would still require
  a second credential to regain access to those workspaces.

## Consequences

Trust every paired device with Vault administration and the visible
metadata of the service account. Restrict that account at the source.
The reader host is trusted with more than the labels it returns: the CLI
can emit the entire selected item inside the worker during discovery.
A successful test doesn't prove that a particular field can be read.
See [setup](../../README.md#vault-and-secure-forms), [security boundaries](../security.md#browsing-1password)
and [current status](../../CONTEXT.md#current-status) for verification limits.

## Open questions

None yet.
