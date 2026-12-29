# 0259 — One-time login for another site

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending review)
- Owner direction: allow requesting input even when the domains differ.
- Proposed amendment: [0265](0265-ask-for-the-account-first.md) lets the
  bot propose an account in item 1 and narrows the lookup of item 2. The
  separate confirmation in item 3 stands.
- Note (2026-12-29): with proposed [0321](0321-enter-and-visible-usernames-in-the-secure-form.md)
  Enter goes on in the form, but never gives that confirmation.

## Context

A login can be visible in the provider catalog but missing from a sign-in
step because the saved website differs from the page or is absent. Auto
could even choose another account that matches. Amend the interactive
choice rules in [0237](0237-vault-and-secure-forms.md),
[0244](0244-live-onepassword-logins-in-secure-forms.md),
[0245](0245-live-dashlane-logins.md), [0248](0248-automatic-secure-login.md)
and [0258](0258-direct-secure-fill.md).

## Decision

1. In a private direct user turn, let the bot request the ordinary picker
   with `choose_login:true` and no `item_id`, even on Auto with a single
   exact match. Keep the real page's exact HTTPS origin and fresh snapshot.
   Don't broaden search, automatic use, explicit items or schedules.
2. Only on a paired user's separate action on a pending form without a
   specified item, offer authorized 1Password and Dashlane logins without
   an exact website match and compatible saved items for another HTTPS
   origin. Don't send this list to the bot or include it in polling.
3. Require selection and separate confirmation of the actual destination
   for one direct fill or same-origin POST. Accept only a choice listed
   for this request. Recheck grants, revisions and browser binding. Keep
   lock and profile protection. Don't save or change any grant or website.

## Alternatives considered

Matching related domains would also broaden unattended access and miss
logins without a website. Changing a saved website for one sign-in could
change future automatic use.

## Consequences

A convincing fake site can collect a password. With direct fill, scripts
can read it before submission. The site can keep a session even after the
request ends. Each new step needs its own decision for a nonmatch. Update
standalone reader nodes for the private lookup. See [setup](../../README.md#vault-and-secure-forms),
[tool contract](../documents.md#agent-tool-secrets) and
[security limits](../security.md#vault-and-secure-forms).

## Open questions

None yet.
