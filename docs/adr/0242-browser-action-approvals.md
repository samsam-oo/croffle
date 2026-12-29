# 0242 — Browser action approvals

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Amends only the extra approval requirement in item 3 of
  [0238](0238-vault-lock-and-browser-approvals.md), retained in item 4 of
  [0240](0240-vault-provider-browsing-and-device-approval.md). Both are proposed.
- Proposed amendment: [0261](0261-browser-answers-that-show-the-page.md)
  adds a look after each action on Auto, which counts as the fresh snapshot
  of item 2, and refuses several actions in one call on Manual.
- Proposed amendment, 2026-12-29: [0325](0325-browser-scripts-in-one-call.md)
  refuses scripts on Manual too.

## Context

Under 0238, protecting a default browser overrides Computer use on Auto
for everything except four read actions. Even opening another page or
scrolling asks again. Users who chose Auto can't leave a task unattended,
even when the bot needs no new credentials.

## Decision

1. Apply the bot's existing Computer use setting to every ordinary
   `/browser` action, as in [0079](0079-browser-for-bots-on-a-node.md)
   item 5. Auto runs without a card. Manual asks once per action,
   including reads. Changing the setting doesn't decide pending requests.
2. Keep the profile protected. The workspace lock, private direct chat
   and scheduled prompt restrictions, fresh snapshot and stale action
   checks still apply. Viewer control and node browsers are unchanged.
3. Keep [secure form submission](0237-vault-and-secure-forms.md) separate.
   Neither Auto nor approving a browser action replaces consent for that
   submission or an eligible automatic grant. As in 0240, approval uses
   a paired device without a Vault passkey.

## Alternatives considered

Keeping the exception in 0238 would limit unattended use of signed-in
accounts but leave users unable to opt in through Computer use. Removing
profile protection would also remove the lock and chat restrictions.

## Consequences

With Auto, a bot can use an existing session to read private data, send
messages or make purchases without asking, including on an eligible
schedule. A site can keep the bot signed in after a grant expires. Review
[Computer use](../../README.md#browser-for-bots) before upgrading. Choose
Manual for per-action review or [lock Vault](../security.md#protected-browser-profiles)
to block access to protected profiles. Neither signs the bot out.

## Open questions

None yet.
