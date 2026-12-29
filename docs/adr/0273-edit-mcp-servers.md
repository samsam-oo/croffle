# 0273 — Edit a registered MCP server

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner request, 2026-12-29 (summarized from Korean): there is no way to edit
  an MCP server.
- Only that request is the owner's. Everything else below is drafted for this
  change and not approved individually: what can be edited, the operation and
  its checks, when the sign-in ends, that a bot's edit always asks, and the
  form.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0062](0062-mcp-servers-assigned-to-bots.md) item 2, only that name and
    URL cannot be changed; item 5, whose route takes one more operation; and
    item 10, only that name and endpoint cannot be changed later;
  - [0099](0099-mcp-servers-called-from-a-node.md) item 1, only that the
    choice of the caller is fixed;
  - [0102](0102-stdio-commands-entered-in-the-app.md) item 1, only that the
    command never changes.
- Amends, in part:
  - [0104](0104-the-ai-manages-croffle-itself.md) item 2: `change_mcp` also
    takes `update`;
  - [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
    item 3: `update` is not among the requests that Auto covers.
- Builds on: [0068](0068-oauth-sign-in-for-mcp-servers.md) item 10. An edit
  that changes where a server is, or who calls it, forgets the sign-in as a
  removal does. [0279](0279-channel-messages-with-the-apps-permissions.md)
  (proposed) decides whose message on Discord or Slack can cause a `/manage`
  request; `update` is one of them.
- Unchanged: a server's ID, who may change servers, `assign`, and how calls
  are approved.

## Context

A registered server's name, address or command, and caller were fixed; only
its bots could change. Correcting a typing mistake, following a server to a
new address, or moving it from the engine to a node meant removing it and
adding it again. That gives it a new ID, moves it to the end of the list, and
means choosing its bots again.

Forces:

- A sign-in belongs to the address it was made for. Its token must never be
  sent to another one.
- Bots go on using a server after an edit, under a name that people and bots
  already trust.
- A node can be revoked or lose a scope, and the operator can take a URL off
  `CROFFLE_MCP_ENDPOINTS`, while the server stays listed. Its name should
  still be correctable.

## Decision

1. **One more operation.** `POST /api/mcp` also takes

   ```text
   {"op":"update","id":"…","name":"…","url":"…","node_id"?:n}
   {"op":"update","id":"…","name":"…","stdio":{"command":"…","args"?:["…"]},"node_id":n}
   ```

   and answers the updated list like the other operations. It replaces the
   name, the target (exactly one of `url` and `stdio`), and the caller
   together; without `node_id` the engine calls. ID, place in the list, and
   bots stay. `bot_ids` in the body is `invalid`: `assign` still sets the
   bots. An unknown ID is `invalid`. Like every other change it appends one
   `settings_changed` event `mcp`. There is no migration.

2. **Checks.** The name follows the rules of `add` and must be unique among
   the other servers, ignoring case (`conflict`); changing only the case of a
   server's own name is allowed. A new target or caller gets exactly the
   checks and faults of `add`. If both are exactly what is stored, only the
   name is checked. So a server can still be renamed when its node was
   revoked or lost a scope, or when the operator no longer lists its URL.
   Renaming does not make it usable again.

3. **A new target or caller ends the sign-in.** The server's OAuth sign-in and
   every sign-in still under way, from any device, are forgotten in the same
   transaction, as when a server is removed. A pure rename keeps them. Any
   difference in the URL counts, also one in the path alone: a sign-in is
   bound to the exact URL (0068), and another path can be another service of
   somebody else. croffle does not revoke the sign-in at the provider, as
   with disconnecting.

4. **In Settings.** A server's dialog has a section "Edit" beside "Bot access"
   and, for servers the engine calls, "Sign-in". It has the fields of "Add
   MCP server" without the bots, filled with what is stored. When saving would
   end a sign-in, finished or under way, the form says so in one line. Nothing
   is stored until the user presses "Save".

5. **A bot's edit always asks.** With "Manage Croffle", a bot may send
   `/manage {"op":"change_mcp","body":{"op":"update",…}}` in answer to the
   user's own message in the app, or to a person on Discord or Slack
   ([0279](0279-channel-messages-with-the-apps-permissions.md)). It waits for
   an approval on a paired device also with "MCP setup" on Auto, a rename
   included, and then answers `{"ok":true}`. A request from Discord or Slack
   waits under "Channel approvals". The card shows the request, but does not
   say that a new address or caller ends the sign-in.
   Auto lets a bot add a server, which is a new entry.
   An edit changes one that is already trusted: it could send what every
   assigned bot passes on to another address under the old name, and it ends a
   sign-in that only a person can make again.

## Alternatives considered

- **Only renaming.** Not chosen: a server that moves, or a mistake in its
  address, would still need removing and adding.
- **Keeping remove and add.** Not chosen: it loses the ID, the place in the
  list, and the bots, and it is what the owner reported as missing.
- **Keeping the sign-in when the new URL has the same origin.** Not chosen:
  one host can serve different people's servers under different paths, and a
  token would reach an address that nobody agreed to. Signing in again is one
  step.
- **Changing single fields.** Not evaluated in depth. A full replacement keeps
  target and caller consistent, and has the same shape as `add`.
- **Auto for a rename by a bot.** Not evaluated in depth. The name is what
  people see on a sign-in card and what bots choose a service by.

## Consequences

- A server can be corrected or moved without choosing its bots again. After a
  new address or caller the user has to sign in again where the server wants
  it.
- **An edit applies to the next request.** A call, or a manual approval of
  one, that waits while the server is edited is refused as `forbidden`,
  because the server no longer matches what was asked for. That holds for a
  rename too. A call that was already sent is not undone.
- A bot's request to sign in that waits during an edit is not refused. It names
  only the server's ID, so the sign-in starts at the address stored when it is
  approved. The card therefore reads the server again when the user approves.
  If its name or address is no longer the one shown, nothing is approved yet:
  the card shows the new ones and asks again.
- Everyone a bot answers on Discord or Slack can make a request to edit a
  server appear on the user's devices. What the card shows is what the user
  has to check: approving it moves the server for every bot that uses it.
- **The last writer wins.** There is no revision. If two devices edit the same
  server, the later save replaces the earlier one whole.
- Any paired device can point a trusted server at another address, and its
  bots then send data there. A device could already do that by removing and
  adding it.
- A bot has to send name, target, and caller together, so it reads the list
  first.
- An engine from before this change refuses `update` as `invalid`.
- Not run against a real MCP server or authorization server, or with a real
  AI CLI.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether two devices editing at once need a revision check.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
