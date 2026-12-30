# 0248 — Automatic secure login

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): automatic login in every turn.
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): also in Discord and Slack answers.
- Date: 2026-12-28
- Deciders: project owner (details pending review)
- Owner direction: don't ask permission to use a single matching login
  when Computer use is on Auto. The selection and grant rules below
  are proposed.
- Proposed amendment: [0258](0258-direct-secure-fill.md) extends these
  rules to direct fill and requires user review for a password going
  to a non-password field, including on explicit saved item requests.

## Context

Even with Auto and one matching 1Password login, the user has to choose
**Use once**. Amend only the automatic submission rules in
[0237](0237-vault-and-secure-forms.md), [0243](0243-onepassword-connection-grants.md),
[0244](0244-live-onepassword-logins-in-secure-forms.md) and
[0245](0245-live-dashlane-logins.md).

## Decision

In a user's private direct turn, a secure form without `item_id` checks
all authorized sources for the exact HTTPS origin. Require complete
discovery and exactly one eligible match across saved and live items.

- For a live 1Password or Dashlane login, require the connection's bot
  grant and compatible input types in the fresh, bound default-browser
  snapshot. A username or email can go to a text input named `login`;
  passwords need password inputs and codes need compatible code inputs.
  Don't infer roles from names or expose provider IDs to the model.
- For a saved item, keep the automatic grant and exact field ID to input
  name checks. Don't convert Ask to Auto. Keep explicit saved item
  requests unchanged; schedules still require one.

On Manual, incomplete discovery, no match, multiple matches or incompatible
fields, keep the interactive form. One choice authorizes one submission.
Never save automatically, even with `allow_save`. Keep the secure dispatch
checks, including lock, grants, revisions and Auto for automatic use,
and the existing outcome, activity and notification rules.

## Alternatives considered

Keeping the prompt for a sole match defeats Auto. Picking the first of
several matches risks signing in to the wrong account.

## Consequences

Existing connection grants now permit sign-in without review, even for
previously unused logins. A site can mislead a bot and retain the session.
[Review access before upgrading](../../README.md#vault-and-secure-forms).
See [security limits](../security.md#vault-and-secure-forms).

## Open questions

None yet.
