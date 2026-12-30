# 0265 — Ask for the account first

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 1, in every turn that can show a card.
- Date: 2026-12-28
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-28 (summarized from Korean): the bot first asks
  which account it may sign in with and proposes the email it already
  knows, instead of making the user wait for a 1Password search.

  Everything else below is drafted for this change and not approved
  individually.
- Amends in part:
  - [0244](0244-live-onepassword-logins-in-secure-forms.md) (proposed):
    a form with a proposed account asks before it looks up live logins;
  - [0248](0248-automatic-secure-login.md) (proposed): a sole exact match
    isn't submitted automatically for such a request;
  - [0259](0259-one-time-login-for-another-site.md) (proposed): items 1
    and 2. The separate confirmation in item 3 stands.
- Proposed amendment: [0270](0270-one-approval-per-sign-in-and-cached-login-names.md)
  starts the lookup when the card opens, keeps login names in memory for a
  short time and lets one approval cover the next steps (items 2, 5 and 6).
- Proposed amendment: [0292](0292-the-bot-enters-emails-and-names-itself.md)
  narrows when the bot proposes an account: not just because it knows one.
- Proposed amendment, 2026-12-29: [0320](0320-one-list-of-1password-names-kept-up-to-date.md)
  answers searches from one kept list and asks for usernames apart from it
  (items 6 and 9).
- Note (2026-12-29): with proposed [0321](0321-enter-and-visible-usernames-in-the-secure-form.md)
  Enter also answers the card, as **Use this account** does.
- [0260](0260-trusted-sites-for-secure-input.md) (proposed) stands: the
  user already agreed to a trusted login, so item 3 below keeps using it.

## Context

The search under **Choose from other sites** could run out of time. To show
usernames, the 1Password reader ran `op item get` for every login of the
account without an exact match, whatever the user had typed. That could take
up to 14 seconds, and the engine waits 15 for all connections. After the
user approved a login, the engine listed the whole account twice more to
check that the login hadn't changed.

The bot often knows the right email already, from the chat or its memory.
Its guidance told it never to ask which account to use, so the user had to
search for it.

## Decision

1. In a private direct user turn, `/secrets` `request` takes an optional
   `account`: the email or username the bot proposes, 1–200 characters.
   Refuse it with `item_id` and on schedules. Without it nothing changes,
   including a sole exact or trusted match on Auto.
2. With `account`, open the card at once, without asking any reader. The
   card shows the real destination and asks `Sign in as …?`. The user can
   use that account, choose another, enter values or cancel. The bot asks
   nowhere else. Even a sole exact match on Auto asks.
3. The one exception is a login the user already trusts. On Auto, without
   `choose_login`, if this bot has exactly one trust record for the origin
   and its name matches the account, first make the ordinary trusted check
   of [0260](0260-trusted-sites-for-secure-input.md) and submit without
   asking if it passes. If it fails, open the card. The name matches if it
   is the account or ends with ` · ` and the account, ignoring case.
4. The proposal selects and grants nothing. The bot learns neither the
   match nor the list. It must not invent an account.
5. If the user agrees and the step only wants a username, use the approved
   text itself, without any lookup.
6. For other steps, look up live logins for the exact HTTPS origin that
   match the account first. Only if there are none, look at other sites.
   If the lookup is complete and finds exactly one login, a live 1Password
   one for this exact site with that verified username, the same approval
   submits it. In every other case the user approves the login found. That
   always includes Dashlane, which shows the connection name instead of
   the username.
7. Keep the separate confirmation for a login from a different site
   ([0259](0259-one-time-login-for-another-site.md)). Bind the list to the
   device that asked for it.
8. On every card, look up logins from other sites only when the user
   searches, not when the search box opens.
9. Send the search text to the reader. For 1Password, get details only for
   logins whose title or CLI summary contains it, or that have no summary.
   The summary only narrows the search. Never return or show it, or trust
   it as a username. The engine still filters by the verified name. Narrow
   the checks of other-site logins after approval, and the lookup of a
   trusted login, in the same way. If usernames take too long, return the
   titles without them. If a search then finds nothing and left out a
   1Password login without a username, mark the answer as incomplete.

## Alternatives considered

- **A longer timeout.** The user would wait longer, and a larger account
  would run out of time again.
- **Caching 1Password metadata.** Conflicts with
  [0243](0243-onepassword-connection-grants.md), which doesn't sync, import
  or cache entries.
- **Asking through `/ask`.** This adds a second question before the form,
  and the engine can't check its answer as consent to use a login.

## Consequences

- The user sees a question right away and waits for 1Password only after
  answering, and not at all on a step for just the username. With a
  matching trusted login, the check comes first: if it fails, the card
  opens only after that wait.
- **This has not been tried with a real 1Password account.** How much faster
  the search is there isn't known. An empty or very common search text can
  still run out of time.
- If 1Password doesn't return a username in time, a search by email misses
  that login. If nothing else is found, the card says that some logins may
  be missing; if something is, it doesn't mention the missed one. The user
  can search by title or enter the values.
- Update standalone reader nodes with the engine. Older ones refuse a search
  text. Their part of the list then shows as incomplete, and logins from
  other sites can't be used through them.
- Dashlane logins match by title or connection name, not by login email.
  A proposed email often finds nothing there; the user can search by title.
- A bot can propose a wrong or misleading address, for example one taken
  from a page. The card therefore marks it as a suggestion and shows the
  real destination. The user must check both.
- The bot can't see trusted sites. If it proposes a different account than
  the trusted one, the card asks.

See [setup](../../README.md#vault-and-secure-forms), the
[tool contract](../documents.md#agent-tool-secrets) and
[security limits](../security.md#vault-and-secure-forms).

## Open questions

None yet.
