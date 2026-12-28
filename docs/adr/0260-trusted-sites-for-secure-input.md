# 0260 — Trusted sites for secure input

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending review)
- Owner direction: let users consent in advance to repeat use on another
  site and manage that trust separately.

## Context

[0259](0259-one-time-login-for-another-site.md) asks again at each step
when the login's website differs or is missing. A user may want the same
account on that site next time without changing the original login.

## Decision

1. Keep one use as the default. When confirming the actual HTTPS origin
   on a paired device, offer separate consent for that workspace, bot,
   origin and login revision. Require a live 1Password or Dashlane login
   or a saved item already eligible for automatic approval. Never upgrade
   Ask. Cover later compatible fields too, including passwords and codes.
   Record consent at authorized dispatch, not on selection or proof of
   sign-in. Keep the website and bot grants unchanged.
2. Amend [0248](0248-automatic-secure-login.md) only for ordinary private
   user requests without a specified item. On Computer use Auto, count
   trusted choices alongside exact matches. Require complete discovery,
   one eligible choice and all existing field and dispatch checks. Ask if
   trust is stale or ambiguous, never fall back to another account. Keep
   explicit review, search, named items and schedules unchanged.
3. List and revoke trust separately in Vault, even when locked or a
   reader is unavailable. Keep stale entries visible. Never let the bot
   inspect or change the list.

## Alternatives considered

Changing the login's website affects other users or bots. Trusting a
whole domain or provider would authorize accounts the user didn't choose.

## Consequences

Trust can expose passwords and codes on later steps, even if the user
only filled a username. The whole origin must be trustworthy. Revoking
can't recall a dispatch or end a session. See [setup](../../README.md#vault-and-secure-forms)
and [security limits](../security.md#vault-and-secure-forms).

## Open questions

None yet.
