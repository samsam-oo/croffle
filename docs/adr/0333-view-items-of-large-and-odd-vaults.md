# 0333 — View items of large and odd vaults

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending)
- Owner direction, 2026-12-30 (in chat, summarized from Korean): Settings
  still says "Could not load all 1Password items."; it must load them.
- Drafted, not approved individually: everything below.
- Amends in part [0320](0320-one-list-of-1password-names-kept-up-to-date.md)
  (proposed): its last consequence but one, that **View items** and the bot's
  `catalog` aren't changed.

## Context

0320 fixed the list of logins behind secure forms, not **View items**, which
asks for the items of each vault, four vaults at a time. One failed vault is
enough for the message. With a fake `op` or a fake node, each of these failed:

| Cause | Effect before |
| --- | --- |
| Four readers run already, such as lookups in the background and other vaults | Refused at once, without waiting |
| `op item list` prints more than 512 KiB for a vault | Refused |
| The list has more than 64 KiB, even without usernames | Refused |
| One item has a blank title or can't be read, or a title or username looks like a credential | The whole vault was refused |
| A vault takes longer than 10 seconds, usernames included | `POST /api/vault` was cut off with `503`, whatever the reader's own limit |

The last one fits the owner's account best. A failed reader writes "vault
lookup failed" to the engine's log, and the owner's server logged none with
1.0.1. A request that was cut off left only its usual line with `503`, without
a reason. That this is the only cause there isn't confirmed.

## Decision

1. **A reader waits for one of the four places**, in order of arrival, within
   its own time limit. This also holds for reading a value and for an edit.
2. The items of a vault may take 60 seconds and 8 MiB of `op` output, and the
   answer 1 MiB, as a list of all logins does. Usernames still get 10 seconds.
3. **One bad item doesn't hide the others.** An unusable title shows as
   "Untitled item", and a username that looks like a credential is left out.
   An item without a valid ID, and a second one with the same ID, is dropped.
   An item of another vault still refuses the whole answer.
4. A list that lost items says so with `partial`. The app shows the items with
   a note of its own, "Some 1Password items can't be shown." The old message
   is left for a vault that failed, and then only that message shows. The
   bot's `catalog` passes `partial` on.
5. **`POST /api/vault` may take 85 seconds**: 60 for the longest list, 15 that
   a node may add, and 10 for the engine's own work. `GET /api/vault` keeps 10
   seconds and `/api/vault/requests` its own limits.
6. The engine logs one warning, "request timed out", for each request that it
   cuts off, with the limit in seconds and nothing else.
7. A vault without a usable name shows as "Untitled vault". One without a
   valid ID, and a second one with the same ID, is dropped, and the list of
   vaults is `partial`.

## Consequences

- A larger vault can now cost more requests to 1Password each time its items
  are viewed, one per login until the 10 seconds are over.
- Dashlane's limit of 512 KiB of CLI output stays.
- Update nodes that read 1Password along with the engine. An older node keeps
  its old limits.
- Each request of **View items** can now take up to 85 seconds before it fails.
  The proxies in `deploy/` set no shorter limit; one of your own may.
- A wrong token, missing permissions or a used-up request limit still fail.
- **Not tried with a real 1Password account.**
