# 0117 — Choose which bots may use a node

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Suggested by the user on 2026-12-22 (summarized from Korean): for each
  node, one can choose the bots that may use it.
- Drafted for this change and not approved: everything else below, namely
  "every bot" as the default, the form shared with MCP servers, where the
  choice is checked, what stays outside it, fault codes, the field in the
  API, storage, and labels.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) items
    3 and 4: a grant names bots besides scopes;
  - [0039](0039-agent-history-task-skill-and-node-tools.md): `/nodes`
    shows a bot only the nodes it may use;
  - [0071](0071-nodes-in-settings-and-a-floating-screen.md) item 1: a node
    is no longer always shared by every bot, and its bots are chosen where
    its scopes are;
  - [0079](0079-browser-for-bots-on-a-node.md): `/browser@<node>` and the
    view of a bot's browser on a node need that bot to be allowed there;
  - [0099](0099-mcp-servers-called-from-a-node.md) items 4 and 6: a server
    called by a node also needs the bot to be allowed on that node;
  - [0104](0104-the-ai-manages-croffle-itself.md) item 2: `node_scopes`
    takes the bots too.
- Answers in part an open question of
  [0035](0035-screen-with-the-open-conversation.md), whether bots should be
  bound to nodes. A screen of its own for each bot stays open.
- Decided since by the owner:
  [0143](0143-nodes-with-everything-on-by-default.md) (accepted) makes every
  bot, later ones included, the default for newly paired nodes, also in the
  desktop app's own setup. That answers the second open question; the rest of
  this ADR stays proposed.
- Unchanged: the scopes themselves, approvals per bot
  ([0053](0053-approval-settings-per-bot.md)), the default browser, which is
  not a node, and what paired devices may do.
- Note (2026-12-24, drafted with the dialogs of
  [0071](0071-nodes-in-settings-and-a-floating-screen.md)): the approval of
  item 6 opens with "Review", and it and "Edit access" are dialogs, on a
  phone sheets from the bottom, instead of forms in the list. One button
  still saves scopes and bots together. The text below is unchanged.
- Superseded in part by:
  [0145](0145-one-all-checkbox-for-bot-access.md) (proposed; user direction
  of 2026-12-24), only in item 6: "Bot access" is an "All" checkbox over one
  checkbox per bot instead of two choices. It is still saved with the scopes.
  The text below is unchanged.

## Context

A node's scopes hold for the whole engine. Once a node has `shell`, every
bot can use it, a bot made only to answer in a Discord channel included.
Approvals are set per bot, but they decide whether a bot asks first, not
where it may act, and they are automatic by default.

Forces:

- MCP servers ([0062](0062-mcp-servers-assigned-to-bots.md)) and connected
  accounts are already assigned to chosen bots, to all bots, or to none. A
  second way to choose bots would have to be learned separately.
- Existing nodes must keep working after an update.
- Apps, engines, and the operator's command line are not updated together. A
  change of scopes by one that does not know the list must not open the node
  to every bot.
- Bots on one node act as the same OS user.

## Decision

1. **Each node has its bots.** Besides its scopes, a grant says which bots
   may use the node: every bot, later ones included; chosen bots; or none.
   Every bot is the default, for existing nodes and for new ones, so nothing
   changes until someone chooses. The choice holds for all of the node's
   scopes together. A bot can use a scope only if the node has it and the bot
   is allowed there.

2. **Stored with the grant.** Migration `0067` adds the nullable
   `croffle.node_grants.bot_ids` (`bigint[]`): `NULL` is every bot, an empty
   list none, else at most 128 distinct IDs of existing bots in ascending
   order. It is deleted with its node.

3. **API.** Answers of `GET /api/nodes`, `POST /api/nodes/{id}/scopes`, and
   `POST /api/nodes/{id}/name` always carry `bot_ids`, a list or `null`,
   whatever `X-Croffle-Scopes` says; that header stays for the `mcp` bit
   only. `POST /api/nodes/{id}/scopes` takes `bot_ids` beside `scopes`:

   | `bot_ids` | Effect |
   |---|---|
   | left out | the stored choice stays |
   | `null` | every bot, later ones included |
   | `[]` | no bot |
   | `[1,3]` | these bots |

   Both are stored together or not at all. An unknown, repeated, or
   non-positive ID or a 129th one is `invalid`. Withdrawing all scopes and
   `croffle-engine grant` keep the choice.

4. **The bot that acts counts.** For the agent's tools that is the bot
   running the turn, also in group chats and in scheduled and automatic
   turns. For a typed command it is the bot it is addressed to, as for its
   approvals (0053). The engine enforces it:
   - An action without a node ID considers only nodes the bot may use; if
     there is none, the answer is `unavailable`, and with several `conflict`,
     as before. Naming a node the bot may not use is `forbidden`.
   - `/nodes list` leaves such a node out, and `capabilities` answers
     `invalid`, as for an unknown one.
   - `/mcp` leaves out a server that such a node calls, and its ID is
     `invalid`, as for a server not assigned to the bot. The bot has to be
     allowed on both.
   - The check is repeated wherever the grant is: after an approval, before
     something is sent, and before a screen observation, a browser answer, or
     an MCP answer is released. A bot removed in the meantime gets `forbidden`.
     What a node already did is not undone.

   An approval never replaces this check, and being allowed never replaces an
   approval.

5. **People are not limited by it.** Every active paired device still lists
   and manages every node, registers MCP servers with it, and watches or
   takes over its desktop, which belongs to no bot. The view of one bot's
   browser on a node does belong to a bot, and is refused or ended when that
   bot may not use the node. The default browser has no list; every bot has
   it as before.

6. **In the app.** In Settings → Connections → Nodes, the approval of a node
   and "Edit access", formerly "Edit scopes", have "Bot access" below the
   scopes: "Selected bots" or "All bots", as for MCP servers. One button
   saves both. An approved node shows "All bots, including new ones", the
   number of its bots, or "No bots". With an engine that does not send
   `bot_ids`, the app shows no choice of bots.

7. **The AI.** `/manage` `node_scopes` takes the same optional `bot_ids`.
   Like every `/manage` request, it needs an approval on a paired device,
   which shows the exact list.

## Alternatives considered

- **Bots for each scope** ("this bot may use files, that one shell"). Not
  evaluated in depth: a table of bots by scopes for every node is harder to
  read at a glance.
- **Choosing nodes on each bot's page.** Not evaluated in depth. The same
  data could be shown there later; two places to edit it are not needed for
  the first version.
- **No bot until chosen.** Not chosen as the default: every existing node
  would stop working with the update.
- **Using approvals for it.** Not chosen: Manual asks each time but still
  lets the bot use every node once approved.
- **A sandbox or an OS user per bot on the node.** Not part of this change;
  see below.

## Consequences

- A bot for a public channel can be kept away from a personal computer
  without withdrawing scopes from the others.
- **It is not a sandbox.** It decides whose requests the engine sends to a
  node. Bots allowed on the same node share its files, processes, and
  desktop. A bot with `shell` on one node can reach whatever that computer
  can, possibly another node's computer.
- **Bots can still ask each other.** With work between bots
  ([0045](0045-check-back-reminders-and-work-between-bots.md)), a bot without
  access can hand a task to one that has it, which then acts with its own
  access and approvals. "Bot handoffs" on Manual for the first bot puts a
  person in between.
- **It limits bots, not devices.** Any active device can change the list.
- Sign-ins and files a bot left on a node stay there after it loses access.
- With chosen bots, a new bot has no access until it is added.

## Open questions

- Whether this ADR is accepted.
- Whether "every bot" is the right default for newly paired nodes.
- Whether scopes should differ between the bots of one node.
- Whether a bot's page in Settings should show the nodes it may use.
- Whether a handoff to a bot with more access should say so in its approval.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
