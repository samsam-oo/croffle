# 0145 — One "All" checkbox for bot access

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24 (summarized from Korean), after seeing the
  question "Allow all bots" for an MCP server: do not ask for confirmation
  there, and replace the buttons "Selected bots" and "All bots" with plain
  checkboxes, one of them "All".
- Drafted, not agreed individually: using the same list for connected
  accounts and nodes, what clearing "All" or one bot does, that checking
  every bot is not "All", and the limit in item 4.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Supersedes, in part (their texts are not changed beyond a note):
  - [0062](0062-mcp-servers-assigned-to-bots.md) item 10: the access choice,
    and asking before a server is given to all bots;
  - [0070](0070-optional-integration-providers.md) item 3: only that giving
    an account to all bots asks first;
  - [0117](0117-choose-which-bots-may-use-a-node.md) item 6: the two choices
    under "Bot access".
- Unchanged: the meaning and storage of `bot_ids`, routes, checks in the
  engine, and defaults, those of
  [0143](0143-nodes-with-everything-on-by-default.md) included. The Node
  panel of the desktop app keeps its own choice of bots.
- Note (2026-12-24): the proposed
  [0146](0146-desktop-node-uses-the-home-folder-and-the-web-ui.md) replaces
  that last point: the desktop app's node uses this list too.
- Note (2026-12-30): the proposed [0334](0334-all-bots-for-the-vault.md) uses
  this list for Vault connections and saved items too.

## Context

Bot access for MCP servers, connected accounts, and nodes was chosen with two
buttons, "Selected bots" and "All bots", and the list of bots appeared only
for the first. For an existing server or account, "All bots" also asked for
confirmation, although the choice is made on purpose and can be undone in the
same place.

"All" and "every bot there is now" are different: only the first includes bots
created later. A list of checkboxes must not blur that.

## Decision

1. **One list.** Bot access is an "All" checkbox above one checkbox per bot,
   which are always shown. "All" says that it includes bots created later.
2. **What a change does.**

   | Action | Result | `bot_ids` |
   |---|---|---|
   | Check "All" | every bot, later ones included; all boxes are checked | `null` |
   | Clear "All" | no bot | `[]` |
   | Clear one bot while "All" is checked | the other bots that exist now; "All" is cleared | their IDs |
   | Check or clear a bot otherwise | exactly the checked bots | their IDs |

   Checking every bot one by one does not check "All": bots created later
   stay without access.
3. **No question for all bots.** Checking "All" never asks for confirmation.
   When a change takes effect stays as it was:
   - an existing MCP server or connected account: at once;
   - a new server or account: when it is added;
   - a node: with "Approve node" or "Save access".
4. **Nothing is dropped silently.** A list holds at most 128 bots. If more
   would remain after clearing one while "All" is checked, that is not
   possible; the app says to clear "All" first and then choose.
5. **Other questions stay.** Removing a server, disconnecting or forgetting an
   account, withdrawing or revoking a node, sign-ins, and the approval of
   every `/manage` request
   ([0104](0104-the-ai-manages-croffle-itself.md)) are unchanged.

## Alternatives considered

- **Two buttons and a question for all bots**, as before: replaced by the
  user's direction.
- **"All" checked as soon as every bot is checked.** Not chosen: it would
  give bots created later access that nobody chose.

## Consequences

- One press gives an existing server or account to every bot, later ones
  included, at once. Clearing "All" takes it from all of them; an earlier
  selection is not restored.
- A call already sent when access is taken away is not undone.
- Access summaries still say "All bots" when "All" is checked.

## Open questions

- Whether this ADR is accepted.
