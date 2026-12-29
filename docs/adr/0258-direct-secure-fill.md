# 0258 — Direct secure fill

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending review)
- Owner direction: add direct input for visible editable fields, including
  JavaScript sign-ins. Keep the private POST and exact website matching.
  Ask before sending a password to a non-password field, even on Auto.
- Proposed amendment: [0261](0261-browser-answers-that-show-the-page.md)
  offers targets only in a snapshot the bot asks for and applies the limits
  of item 2 to its new looks.
- Amended in part by [0269](0269-one-call-sign-in-and-no-automation-flag.md) (proposed):
  targets can carry a role, and `login` also submits a fill.
- Amended in part by [0272](0272-masked-secrets-and-one-time-codes-in-chat.md) (proposed):
  item 2 no longer limits what the bot sees; only filled passwords are masked.
- Amended in part by [0284](0284-secure-fill-in-sign-in-frames.md) (proposed):
  item 1 also covers fields in a single sign-in frame, not only the top document.

## Context

A password step may have no form, no unique input name or no usable
POST action. A matching Vault or provider login doesn't fix that.
Amend [0237](0237-vault-and-secure-forms.md) items 5–6 and the target
checks in [0248](0248-automatic-secure-login.md).

## Decision

1. In the original workspace's default browser, keep **Secure form
   targets** for one same-origin HTTPS POST. Also offer **Secure fill
   targets** for visible, editable text-like inputs and textareas in
   the top HTTPS document. Bind the chosen fields to one fresh snapshot.
   Don't mix modes or accept values, scripts or selectors from the bot.
2. For direct fill, put the values into those fields and focus the last.
   Don't click or submit. Return `filled`, not `submitted`. Limit what
   the bot can observe on the filled document. Treat continuing to the
   next step as a separate browser action.
3. Keep exact HTTPS origin, grants, [lock and profile protection](0238-vault-lock-and-browser-approvals.md).
   For interactive fill, show the site and actual target types, warn
   that scripts can read values and require a fill-specific decision.
   Saved Auto still needs a real unambiguous input name matching each
   field ID. Keep live login compatibility checks. Never automatically
   send a password to a non-password field, even for an explicit item.
   Schedules still require an eligible explicit saved item.

## Alternatives considered

Relaxing the POST checks can't reproduce a site's JavaScript flow.
Using ordinary browser `fill` would give the value to the bot.

## Consequences

Existing grants can now expose values to page scripts, including third-party
scripts, before any click. Sites can display, retain or forward them.
Neither result proves sign-in. More pages can use secure input, but this
changes neither provider matching nor a site's own login requirements.
See [setup](../../README.md#vault-and-secure-forms), [tool contract](../documents.md#agent-tool-secrets)
and [limits](../security.md#which-forms-work).

## Open questions

None yet.
