# 0334 — "All" bots for the Vault

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending)
- User direction, 2026-12-30 (in chat, summarized from Korean): asked why
  Bot access in Vault has no "All", and chose an "All" that includes bots
  created later over a button that only selects the current ones.
- Drafted, not agreed individually: "All" for saved items as well as
  connections, and the rule for items in item 4.
- Extends [0145](0145-one-all-checkbox-for-bot-access.md) (proposed) to Vault.
- Amends in part, for bot grants only: [0237](0237-vault-and-secure-forms.md)
  items 2 and 4, [0243](0243-onepassword-connection-grants.md) items 2 and 3 and
  [0245](0245-live-dashlane-logins.md) item 2 (all proposed).

## Context

MCP servers, connected accounts and nodes can be given to every bot, later
ones included. A Vault connection or saved item takes only a list of bots, so
each new bot has to be added to each of them by hand.

## Decision

1. **Connections and saved items offer "All"** under Bot access, with the
   checkboxes of 0145. A change takes effect when the entry is saved.
2. **`bots` has the meaning of `bot_ids` there.** The key stays required: an
   answer or request without it is an error, never "All".

   | `bots` | Who has access |
   | --- | --- |
   | `null` | Every bot of the workspace, later ones included |
   | `[]` | No bot |
   | A list | Exactly these bots, at most 128, in ascending order |

3. **Nothing changes by itself.** Stored lists stay as they are, without a
   migration. New entries start with no access.
4. **An item never reaches further than its connection.** An item that takes
   its values from a connection other than 1Password can be on "All" only if
   that connection is, and a list must be within the connection's. Saving
   anything else is refused. An item with values of its own has no such limit.
5. **Items linked to 1Password** keep taking the connection's current grant,
   "All" included. Without a website and without desktop typing they still
   grant no bot access.
6. Everything else stays: automatic use needs access for at least one bot or
   "All", and approvals, the lock, expiry, a node's own bots, trusted sites
   and protected browsers work as before.

## Alternatives considered

- **A button that selects all current bots.** Not chosen by the user: the
  next bot would again be missing.
- **"All" turning on by itself once every bot is checked.** Not chosen, as in
  0145: it would give bots created later access that nobody chose.

## Consequences

- **A bot created later has access at once, without another question.** On a
  1Password or Dashlane connection it can see account metadata and use matching
  logins. With Computer use on Auto, the default, it can do so without asking.
- **For 1Password this covers every linked item** with a website or desktop
  typing, since those take the connection's grant.
- **For Dashlane it covers the whole dedicated account.** The service device
  keys contain its master password, and there are no grants per login.
- Choosing fewer bots takes effect as it does today. It can't recall values
  already sent or end a session at a site. A connection's items aren't
  rewritten: both grants count at each use, so an item still on "All" reaches
  only the connection's bots, and all of them again if the connection goes
  back to "All".
- **An engine from before this change can't read an entry saved with "All".**
  It gives no bot access because of it, but `/api/vault` answers `503`
  `unavailable` and Settings can't load Vault at all, so the entry can't be
  changed there either. Change "All" to a list before going back.
- A page still open from before the update expects a list and can fail on
  Vault until it is reloaded. Installed apps show the engine's page and have
  no copy of their own.

## Open questions

- Whether this ADR is accepted.
