# 0238 — Vault lock and browser approvals

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 3, every turn may use a protected profile, whatever started
  it.
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Extends [0237](0237-vault-and-secure-forms.md). Amends
  [0079](0079-browser-for-bots-on-a-node.md) items 4–5 and
  [0053](0053-approval-settings-per-bot.md) item 1 for protected profiles.
- Proposed amendment: [0242](0242-browser-action-approvals.md) replaces
  only the extra approval requirement in item 3.
- Proposed amendment: [0261](0261-browser-answers-that-show-the-page.md)
  lets one call act several times in a protected profile, with the lock
  checked before each step.
- Note, 2026-12-29: [0322](0322-no-alerts-for-sent-private-values.md)
  (proposed) amends item 6. A dispatch shows only in Inbox and Vault
  activity and raises no alert.

## Context

A secure form can leave a bot signed in even when the user entered a
password just once. Removing an item or letting a grant expire doesn't
revoke cookies. Nor can the engine tell from a POST result whether the
site accepted the password. Users need a way to stop further use, and
operators a way to change a Vault key without changing the installation's
other credentials.

## Decision

1. Give each [workspace](0163-local-accounts-and-friends.md) a persistent
   lock. Block secure search, requests, submissions and saves while
   locked. Invalidate pending requests across a lock, even after unlock.
   Require the enrolled passkey, if any, to unlock or rotate the key,
   not to lock. Locking is an access rule, not removal of keys from memory.
2. Keep interactive use of an eligible saved item to one submission per
   decision. Neither a recommendation nor approval of a browser action
   authorizes a submission. Keep the separate automatic grant rules and
   the option to omit saving entirely, enforced by the engine.
3. Treat the whole default browser profile as potentially signed in before
   dispatching a secure submission or giving a viewer control. Persist this
   per bot, independent of the site, item, outcome and expiry. Protect all
   pre-upgrade profiles: neither past viewer sign-ins nor older submissions
   are reliably captured in the bounded activity history. Restrict bot
   use to the user's private direct chats and eligible scheduled prompts.
   Require approval even on Auto for actions other than `snapshot`, `read`,
   `tabs` and `screenshot`. Block access to protected profiles while locked.
   Don't infer sign-out or lift protection on unlock.
4. Rotate only the workspace's Vault encryption key under the existing
   [engine key](0078-one-engine-secret-key.md). Write new encrypted files
   before switching all entries and the key version together. Never fetch
   external values for rotation. Don't change the underlying passwords.
5. Run external reads in short-lived child processes on the selected
   host. Report availability and recent outcomes without polling accounts,
   listing entries, retaining results or silently switching providers.
6. Notify the workspace privately when a submission is dispatched, even
   under an automatic grant. Keep account details out of the alert;
   dispatch doesn't mean authentication succeeded.

## Alternatives considered

- Protect only after successful sign-in: the site can set cookies before
  a timeout and the browser doesn't return the response body.
- Guard only the login origin: cookies and sign-in redirects can cross
  host boundaries, and another tab may share the account.
- Replace the engine key: would also affect unrelated secrets and other
  users. Vault rotation isn't a remedy for a compromised engine key.

## Consequences

Unattended jobs may now need human approval just to navigate. A protected
profile can still disclose page contents through reads. Lock can't recall
work already dispatched, log out of a site or protect a node browser.
Reader processes still run as the host account. Restore the databases and
AI homes as a matched set with the original key held separately. See
[current status](../../CONTEXT.md#current-status), [user controls](../../README.md#vault-and-secure-forms)
and [operator limits](../security.md#vault-and-secure-forms).

## Open questions

Whether to support clearing a protected profile after safely discarding
all of its site data.
