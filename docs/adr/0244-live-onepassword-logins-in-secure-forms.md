# 0244 — Live 1Password Logins in secure forms

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Amends item 2 of [0243](0243-onepassword-connection-grants.md).
- Proposed amendment: [0265](0265-ask-for-the-account-first.md) lets the
  bot propose an account. The form then asks before it looks up logins,
  except to check one the user already trusts for the site.
- Proposed amendment: [0270](0270-one-approval-per-sign-in-and-cached-login-names.md)
  keeps login names in the engine's memory, reuses them for 5 minutes and
  lets one approval cover the next steps of the same sign-in.
- Proposed amendment, 2026-12-29: [0320](0320-one-list-of-1password-names-kept-up-to-date.md)
  keeps one list per connection for up to a day. A form can show it while the
  rest is still being looked up.

## Context

A bot can see a connected account in the catalog yet still ask the user
for a password because the secure form only offers saved items.

## Decision

Before asking the user to sign in, search the exact HTTPS origin in
private direct chat. Return matching live Login names separately from
saved items. Keep `catalog` read-only. Neither names nor catalog IDs
can select an account for submission.

A secure form without a specified item checks authorized connections
independently of the bot's search. Let the user choose a matching Login
and submit once. Don't sync, import, link or grant future use. Keep the
saved-item rules for unattended submission.

## Alternatives considered

None recorded.

## Consequences

The reader must be available at sign-in. Report an incomplete lookup
rather than treating it as no matches. See [reader access and limits](../security.md#browsing-1password).

## Open questions

None yet.
