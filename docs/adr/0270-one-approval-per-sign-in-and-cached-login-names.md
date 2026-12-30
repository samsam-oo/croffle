# 0270 — One approval per sign-in and cached login names

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): also in turns the user did not start.
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29 (summarized from Korean):
  - look up and cache login names ahead of time, so that the
    `Sign in as …?` card finds a login quickly instead of asking 1Password
    from scratch each time;
  - after approving an account at the email step, don't ask again at the
    password or one-time code step of the same sign-in.

  Everything else below is drafted for this change and not approved
  individually, including every time limit.
- Amends in part (all proposed):
  - [0243](0243-onepassword-connection-grants.md) item 2 and
    [0244](0244-live-onepassword-logins-in-secure-forms.md): both rule out
    keeping provider entries. Login names now stay in the engine's memory
    for a short time. Nothing is synced or imported;
  - [0265](0265-ask-for-the-account-first.md) items 2, 5 and 6: the lookup
    starts when the card opens, and later steps may not need a card. Its
    rejected alternative of caching 1Password metadata is chosen here, in
    memory only;
  - [0269](0269-one-call-sign-in-and-no-automation-flag.md) item 4: consent
    for one step can cover the next ones.
- [0260](0260-trusted-sites-for-secure-input.md) (proposed) stands
  unchanged. The approval below is not trust in a site.
- Proposed amendment, 2026-12-29: [0320](0320-one-list-of-1password-names-kept-up-to-date.md)
  keeps one list per connection for up to a day, looks it up ahead and lets a
  lookup go on without its form (items 1 to 3).

## Context

Since 0265 a card with a proposed account opens at once, but the search in
1Password starts only after the user agrees, and starts over at every step.
Many sites ask for the email, the password and a code one after another. The
user then answers up to three cards for one sign-in and waits at most of
them.

## Decision

### Login names in memory

1. The engine reuses the login lists it gets from 1Password and Dashlane for
   secure forms for 5 minutes after the lookup, per workspace. An older list
   is never used and is dropped at the next lookup, not by a timer. For each
   login a list holds which one it is, its title and its verified username,
   never values, field references or codes. It is never written to disk, the
   database or a log, and counts only for the same connection revision, Vault
   epoch, origin and search text. A list that found nothing and lacks a
   1Password username isn't reused.
2. When a card with a proposed `account` opens, the engine starts looking
   for that account in the background: this exact site first, other sites
   only if there is none there. The card doesn't wait for it. If the user
   answers before the lookup ends, the form waits for that lookup instead of
   starting another.
3. Use the kept names only for the form's own search and to find the
   approved account at a next step. Always ask the provider again
   - when the same search is repeated on one card;
   - before using a sole exact match or a [trusted login](0260-trusted-sites-for-secure-input.md)
     without an approval;
   - for the bot's `search` and `catalog`.
4. A kept name permits nothing. Grants, devices and the lock are checked
   around each use as before. The provider is still read before and after the
   values, so a login that changed can't be filled. If that check finds a
   change, or the item is edited in croffle, drop what is kept for that
   connection. Lock, unlock and key rotation drop everything.

### One approval for the rest of a sign-in

5. A card can offer to cover the next steps. It must be for the user's
   private direct turn, with Computer use on Auto, for a direct fill of
   only username and password fields, at most one of each, that fit their
   inputs, without `item_id`. A card that asks for a code doesn't offer it,
   since nothing follows. A card with the offer says: "This also covers the
   next steps of this sign-in here for 10 minutes, such as a password or
   one-time code."
6. The offer applies if the user chooses
   - **Use this account** on a step for just the username;
   - a live 1Password or Dashlane login, also one from another site after
     the separate confirmation of [0259](0259-one-time-login-for-another-site.md);
   - an item saved for this exact site with automatic approval.

   Typed values, items set to Ask and items saved for another site cover
   only the step on the card.
7. Record the approval in memory only, once the browser reports that the
   step was filled or submitted. It belongs to that workspace, chat, bot,
   exact HTTPS origin, Vault epoch and account or login. Later values are
   read and sent in the name of the device that approved, which must stay
   paired. The turn may come from another paired device of the same person,
   for example after approving on the phone. The approval ends 10 minutes
   after the user's answer; later steps don't extend it. It covers each of
   username, password and code at most once, including the step on the card.
8. A later request in that chat uses it without a card if it is for the same
   origin, names the same `account` or none, has no `item_id` and meets the
   conditions of item 5. A code is allowed here. The checks before and after
   reading the login stay. The approval comes before a trusted login: if it
   can't be used, the card opens, and trust isn't used for that step.
9. If the user approved just a username, the engine looks for that account
   at the next step under the rule of 0265 item 6: a complete lookup with
   exactly one login, a live 1Password one for this exact site with that
   verified username. The approval then stays with that login. If that
   fails, or the login can't be read before anything was sent, for example
   because it has no code, the card opens as before.
10. The approval ends early when the user answers any other secure form in
    that chat, also by cancelling it, when Vault is locked or its key
    rotated, when the engine restarts and when the approving device is
    revoked. `choose_login:true` ignores and ends it. On `login` that happens
    at the first step only; the login chosen then covers the later steps of
    that call.
11. Save nothing and list nothing under **Trusted sites**. Record the later
    uses as automatic, in Vault activity and the Inbox notice. Don't tell the
    bot about the approval.
12. `GET /api/vault/requests` marks such a card with `"next_steps":true`, and
    the answer confirms it with the same field. The engine refuses `false`,
    a confirmation that wasn't offered and one with an answer outside item 6.
    Without the field the answer covers one step, as before.

## Alternatives considered

- **A cache on disk or in the database.** It would survive a restart, but
  leave a list of the user's accounts in files and backups, and need rules
  for deleting it.
- **Consent for each step, as in 0269.** The user sees every page before
  anything is filled, but answers the same question up to three times.
- **Saving a trusted site for exact matches too.** Later sign-ins wouldn't
  ask either, but the consent would last until it is revoked. The user agreed
  to one sign-in.
- **An approval for the whole turn, or for longer.** A turn can run for a
  long time and visit the site again for something else. Ten minutes leave
  time to fetch a code or a phone.

## Consequences

- One card is enough for a usual sign-in with an email, a password and a
  code, if the login has all of them. The engine and the web client need
  this change **together**: an older app doesn't confirm the offer, so it
  asks at each step as before.
- **1Password is asked before the user answers.** A card with a proposed
  account causes a lookup even if the user then cancels. The provider can
  show it in its own logs.
- **Login names stay in the engine's memory after the card closes.** They
  are used for 5 minutes, but can stay there longer, until the next lookup,
  a lock or a restart. Someone who can read that memory can read them.
- A login added or changed in 1Password in the meantime may be missing or
  show its old name. Pressing search again asks 1Password.
- **After one approval the bot can fill up to two more kinds of field on
  that site without a card**, within 10 minutes, also after a later message
  in that chat. A page that misleads the bot can cause it. The user approved
  the login, not the later pages. Scripts on any page of that origin can
  read what is filled. Locking Vault stops it, but can't recall what was
  sent.
- A later step is also submitted if the bot uses `login` for it, even if the
  approved card only filled its fields. With `request` it is only filled.
- The later steps are faster, not instant. A username approved alone may
  still need a lookup, and every fill still reads the login from the
  provider twice.
- Lasting consent still exists only for a login from another site, as in
  0260. The next sign-in after 10 minutes asks again, unless one exact match
  is used automatically.
- **Not tried with a real 1Password or Dashlane account or a real site.** How
  much time the kept names save isn't known.

See [setup](../../README.md#vault-and-secure-forms), the
[tool contract](../documents.md#agent-tool-secrets) and the security notes on
[later steps](../security.md#next-steps) and
[kept login names](../security.md#login-names-in-memory).

## Open questions

- Whether 5 and 10 minutes suit real accounts and sites.
