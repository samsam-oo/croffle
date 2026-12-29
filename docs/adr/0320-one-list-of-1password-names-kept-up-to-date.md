# 0320 — One list of 1Password names, kept up to date

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29 (summarized from Korean):
  1Password names must be cached so that later lookups are fast, and loading
  them must not end in an error, as it does today.

  Everything else below is drafted for this change and not approved
  individually, including every limit.
- Amends in part (all proposed):
  - [0270](0270-one-approval-per-sign-in-and-cached-login-names.md) items 1
    to 3: one list per connection instead of one per site and search text,
    used for up to a day instead of 5 minutes, and looked up ahead;
  - [0265](0265-ask-for-the-account-first.md) items 6 and 9, and
    [0244](0244-live-onepassword-logins-in-secure-forms.md): a form no
    longer starts a lookup of its own, and names may still be on their way
    when it shows what there is;
  - [0243](0243-onepassword-connection-grants.md) item 2: entries were
    already kept in memory since 0270.

## Context

The kept names helped only if a lookup had succeeded before. On a slow or
large account it never did. With a fake `op` and the real reader process,
each of these lost the names every time:

| Cause | Effect before |
| --- | --- |
| `op item list` takes longer than 15 seconds | The reader ended it, and the engine stopped waiting at the same time and threw the answer away. The next form began from nothing |
| It prints more than 512 KiB, about 800 logins | Refused, however long the form waits |
| One login has an address as its title | The whole list was refused |
| One login can't be read | Up to 128 logins lost their usernames |
| 300 logins, 50 ms each | 128 usernames after 10 seconds, then the same again for the next search text |

All of them looked the same: the reason was in no log. Each username costs
1Password one request, and a personal or Families account allows its service
accounts [1,000 requests a day](https://www.1password.dev/service-accounts/rate-limits).
Repeating such lookups can use that up, and then every lookup fails.

Which of these the owner's account hits isn't known. Its engine log showed
nothing about it.

## Decision

1. The engine keeps **one list of logins per connection** and uses it for
   every site and search text. For each login the reader tells the title, the
   version and the HTTPS origins of its websites, never a path or a query.
   Usernames follow in separate requests of at most 32 logins and are stored
   as they come.
2. **A lookup belongs to no form.** One runs per connection, however many
   forms wait. A form waits at most 15 seconds, then shows what there is, and
   the lookup goes on for up to 5 minutes. The answer says `loading` then, and
   the same search again waits for the rest. What a waiting form needs is
   looked up first: logins of its site, then, on an account with many logins,
   those that the reader finds for the search text.
3. **A list is used for up to 24 hours**, so that daily use doesn't start from
   nothing. From 5 minutes on, using it also asks for a new list in the
   background. A username belongs to one version of a login, so a new list
   asks only for usernames of logins that are new or changed. "No login found"
   always comes from a list that is newer than the form.
4. **One bad login costs no other its name.** If a request for usernames
   fails, ask for half as many, down to the one that fails. Leave that one
   without a username and ask for it alone after 30 minutes. A title that is
   an address, or looks like a credential, shows as "Untitled login". A row
   that can't be told apart from others is left out, and the list says that
   it isn't whole.
5. **A failing reader is asked less and less**: after 5 seconds, then twice
   as long each time, up to 5 minutes. Eight failed requests for usernames in
   a row count as such a failure. Until then a form ends its wait at once,
   shows the names that are kept, and says that some may be missing. Searching
   again and entering values by hand stay possible.
6. **List ahead**, for 1Password connections with at least one bot: when a
   connection is saved, Vault is unlocked or its key rotated, the engine
   starts with an unlocked Vault, or a node with the reader connects. This
   takes only the list, not the usernames, in the name of the device that did
   it or else the last that connected. After a form used the connection, look
   up at most 300 usernames that no form waits for, as long as the list is
   kept.
7. **Automatic use without an approval never uses kept names.** It still needs
   a complete new answer for this site, and one that left out a login doesn't
   count as complete. Kept names fill in on the card if that answer fails, and
   serve a card that asks anyway, on Manual or with `choose_login`. An
   approved account at a next step needs a list of at most 5 minutes.
8. The other rules of 0270 stay: names only, in memory only, for one
   workspace, connection revision and Vault epoch. Lock, unlock, key rotation,
   and editing or removing the connection drop the list and end its lookup,
   and what still comes is thrown away. If a login turns out to have changed,
   the list isn't used again, but usernames of unchanged versions are. A kept
   name permits nothing: grants, device and lock are checked around each use
   and each step of a lookup, and the login is read before and after its
   values.
9. Limits: a list of all logins may take 60 seconds and 8 MiB of `op` output,
   and its answer 1 MiB, also from a node. What doesn't fit is left out, and
   the list says so. Reading a value keeps 15 seconds and 64 KiB. At most two
   lookups in the background run at once per workspace.
10. **Log why a reader failed**, without anything about the account: refused,
    busy, timeout, output too large, nonzero exit or unreadable answer. For a
    node, the node's own log has it.

## Alternatives considered

- **Only a longer wait.** The user would wait longer for the same failure, and
  an account over the size limit would still fail.
- **Keep the lookup per site and search text, but let it go on.** Every new
  site or text would still be a new full lookup.
- **Look up all usernames ahead too.** The first form would be faster, but
  each start of the engine would cost one request per login.
- **Use the summary that `op item list` prints as the username.** It would
  save those requests, but [it isn't verified](0265-ask-for-the-account-first.md)
  and must not leave the reader.
- **Keep the names on disk.** They would survive a restart, but 0270 rejected
  it for good reasons.
- **Fall back to the old lookups for an older node.** More code for nodes that
  need the update anyway.

## Consequences

- With 300 logins at 1 second for the list and 50 ms per username, a search
  among other sites took 10 seconds and found 128 usernames, each time. Now
  the list takes 1.1 seconds, the first form gets its own logins right after
  it, and later searches need no reader. These are times of a fake `op`.
- **1Password's own log shows more, and earlier.** It can show a list without
  any sign-in, each time the engine starts, a node connects, a connection is
  saved or Vault is unlocked, and one read per login after the first form. A
  list costs one request plus one per vault. After each restart up to 300
  usernames are read again. On an account with 1,000 requests a day, several
  restarts with a sign-in after each can still use them up.
- Names stay in the engine's memory longer, together with the sites of the
  logins. Someone who can read that memory can read them. Nothing removes an
  old list by itself: it goes at the next lookup, a lock or a restart.
- A name can be up to a day old in the moment it is shown. Filling still
  fails if the login changed since.
- **Update nodes that read 1Password or Dashlane along with the engine.** An
  older node refuses the new requests. Automatic use of a sole match and a
  card opened on Auto still work through it, but searches, a proposed account
  and cards on Manual find no live logins there and say that some may be
  missing. A newer node works with an older engine.
- An older web app shows `loading` as missing logins until the user searches
  again.
- Filling a login still lists its site's logins twice. On an account whose
  list takes 30 seconds, that is a minute.
- **View items** in Settings and the bot's `catalog` aren't changed. A vault
  whose items don't fit 512 KiB still fails there. (Changed by
  [0333](0333-view-items-of-large-and-odd-vaults.md), proposed.)
- **Not tried with a real 1Password account.**

See [setup](../../README.md#vault-and-secure-forms) and the security notes on
[login names in memory](../security.md#login-names-in-memory).

## Open questions

- Which cause the owner's account hits. The log now tells.
- Whether 24 hours, 5 minutes and 300 usernames suit real accounts.
