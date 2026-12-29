# 0099 — MCP servers called by the engine or by a chosen node

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner request, 2026-12-22 (summarized from Korean): when an MCP server is
  registered, the user chooses who calls it, the engine or a paired croffle
  node, so that stdio servers and local HTTP servers such as Figma's
  desktop server work.
- Drafted for this change and not approved by the owner: everything else
  below, namely a scope of its own that is off by default, the operator's
  lists on the node, the URL forms, the routes, the messages on the node
  link, limits, and labels.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0062](0062-mcp-servers-assigned-to-bots.md) items 1, 2, 5, 6, and 7:
    a registration may name a node, which then is the MCP client and may
    use loopback HTTP or a stdio server. The alternative "local (stdio)
    servers started from a command" stays rejected for the engine;
  - [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) items 3
    and 4: a fifth scope, three request methods, and the kind `mcp_result`.
  - [0071](0071-nodes-in-settings-and-a-floating-screen.md) item 1: MCP is
    not preselected when a node is approved.
- Amended in part by: [0102](0102-stdio-commands-entered-in-the-app.md)
  (proposed; the owner asked on 2026-12-22 to enter stdio servers in the
  app instead of an environment variable): items 2, 3, 4, 6, and 7, and the
  alternative "Type the command in the app". A registration may hold a
  command, which needs `shell` as well as `mcp`; listing its tools follows
  the bot's approval too; and a node offers `mcp` unless
  `CROFFLE_NODE_SCOPES` is set without it. HTTP servers and the names in
  `CROFFLE_NODE_MCP_STDIO` stay as below.
- Amended in part by: [0117](0117-choose-which-bots-may-use-a-node.md)
  (proposed), only items 4 and 6: a bot also has to be allowed on the node
  that calls the server.
- Superseded in part by:
  [0143](0143-nodes-with-everything-on-by-default.md) (accepted), only in
  item 2: MCP is preselected when a node is approved. Existing grants still
  do not gain it.
- Superseded in part by: [0104](0104-the-ai-manages-croffle-itself.md)
  (proposed), only in item 6: the agent can propose a registration with a
  node and an address, which a person approves. In `/mcp` it still chooses
  neither.
- Superseded in part by: [0273](0273-edit-mcp-servers.md) (proposed), only in
  item 1: the caller of a registered server can be changed. Neither side
  stands in for the other, as before.
- Unchanged: servers the engine calls, `CROFFLE_MCP_ENDPOINTS`, and OAuth
  sign-in ([0068](0068-oauth-sign-in-for-mcp-servers.md)).

## Context

The engine is the only MCP client under 0062. It usually runs in a
container, often on another computer than the user's apps. It cannot reach
a server that listens on the loopback address of the user's computer, and
it starts no programs for MCP, so stdio servers are out of reach.

Forces:

- A paired node already runs where those servers are and connects outbound
  to the engine, so nothing has to listen on the network.
- Any active device may register servers. If a registration could carry a
  command, every device could run any program on the node.
- A loopback address on a node can lead to services that trust everything
  on that computer.
- Bots are assigned to servers one by one, and calls follow each bot's
  approval settings. Where a call runs must not change that.

## Decision

1. **The registration says who calls (owner-directed).** An entry without
   `node_id` is called by the engine, exactly as before. An entry with
   `node_id` is called only by that node. The choice is fixed, like name
   and URL: remove the server and add it again to change it. Neither side
   ever stands in for the other, and no other node does.

2. **A scope of its own.** `mcp` is bit 16 and is granted per node like the
   others. It neither needs nor implies `shell`. The node offers it only
   when the operator lists `mcp` in `CROFFLE_NODE_SCOPES`, it is never
   preselected, and no existing grant gains it (migration `0060` only
   allows the new bit). A node offers it only to an engine that announces
   support with `x-croffle-node-mcp: 1` in its `/node` upgrade response, so
   older engines and nodes keep working without it. In the same way the
   engine shows the bit only to an app that sends `X-Croffle-Scopes: 31`,
   and a change of scopes by an older app keeps a stored `mcp` grant unless
   it withdraws everything.

3. **What a node may call is decided on the node.** For a node entry, `url`
   is one of:
   - `http://` or `https://` on `localhost` or a literal loopback address,
     any port and path, such as `http://127.0.0.1:3845/mcp`. The `mcp`
     scope alone allows it. `localhost` means 127.0.0.1, then ::1, without a
     name lookup;
   - any other HTTP(S) URL listed exactly in the node's
     `CROFFLE_NODE_MCP_ENDPOINTS` (comma-separated canonical URLs);
   - `stdio://<alias>`, where the operator's `CROFFLE_NODE_MCP_STDIO` maps
     the alias (`[a-z0-9][a-z0-9_-]{0,63}`, at most 32) to
     `{"command":"/absolute/path","args":["optional"]}`.

   URLs have no user information, query, or fragment. The node follows no
   redirects, uses no proxy, and sends no credentials. A stdio program is
   started without a shell, once per operation, in the node's root and with
   a cleared environment but for a basic `PATH`. Only aliases cross
   the link; commands and arguments stay on the node. The engine checks the
   syntax and grant when a server is added; the node checks its lists at
   every call.

4. **Route.** `GET` and `POST /api/mcp` keep their shapes. `add` takes an
   optional positive integer `node_id`, and only entries with a node carry
   it in answers. Adding needs an active node granted `mcp`; the node need
   not be online. `GET /api/mcp/nodes/{id}` (active device key) answers
   `{"stdio":["alias",…]}` from the connected node, for the form. An entry
   whose node is revoked or loses the scope stays listed and fails until
   it is removed or the scope is granted again.

5. **No sign-in through a node.** Node entries are never signed in with
   OAuth, and the engine sends no token to a node. A server that asks for
   authentication is `unauthorized`.

6. **Same bots, approvals, and answers.** Assignment, the "Commands and
   files" approval, the checks before each request, the filtering of
   answers, and `/mcp` itself stay as in 0062. A manual approval also names
   the node. The agent cannot choose a node or an address, and there is no
   general tool for calling MCP through a node.

7. **On the node link.** The engine sends JSON-RPC 2.0 requests in `task`
   frames, which the node answers under the same task number:

   | Method | `params` | `result` |
   |---|---|---|
   | `croffle/mcp.list` | `{}` | `{"stdio":["alias",…]}` |
   | `croffle/mcp.open` | `{"url"}` | `{}` once the MCP handshake is done |
   | `croffle/mcp.request` | `{"session","method","params"}` | the server's own result object |

   `session` is the task number of the `open`. `method` is only
   `tools/list` or `tools/call`. A session belongs to its link, serves one
   request, and ends if none follows within 10 seconds; a node holds at
   most 4. The engine keeps at most 8 of these tasks in flight per node,
   counted apart from its other tasks, so a long call does not block shell,
   screen, or browser. The engine repeats its checks between `open` and `request`, so
   nothing is called after an assignment or turn has ended. The handshake
   may take 25 seconds, `tools/list` 60, and `tools/call` 300.

   Answers use the kind `result` up to 32768 bytes. Only the final answer
   to `croffle/mcp.request` may use the new kind `mcp_result`, up to
   1 MiB + 1024 bytes. Both sides check this, and the engine refuses an
   oversized `result`. Errors are JSON-RPC errors with fixed messages:
   `-32602` invalid, `-32001` forbidden, `-32002` limited, `-32003`
   unauthorized, `-32000` unavailable. The node implements the wire format
   independently, as 0017 item 1 requires.

## Alternatives considered

- **Try the engine first, then a node, or the reverse.** Not chosen: the
  same URL can mean another server on another computer, and a call with
  side effects could run twice.
- **Type the command in the app.** Not chosen: any device could run any
  program on the node, without the `shell` scope.
- **Reuse `shell`.** Not chosen: it gives far more than one MCP server
  needs, and a node could not offer Figma without it.
- **stdio servers in the engine.** Not chosen: programs would run beside
  the AI sign-ins and secrets of the engine.
- **Expose the local server to the engine over the network.** Works today
  through `CROFFLE_MCP_ENDPOINTS`, but opens a server to the LAN that is
  meant for one computer.
- **OAuth through a node.** Not chosen for now: tokens would have to cross
  the link or be stored on the node.

## Consequences

- Local HTTP servers and stdio servers work without opening a port.
- **`mcp` opens the node's whole loopback for HTTP MCP.** A device can
  register any loopback URL there. The node speaks only MCP to it, but a
  service that trusts local requests still receives them.
- **A stdio server is a program with the rights of the node's user.** It is
  not confined to `CROFFLE_NODE_ROOT`, and what its tools do is up to it.
- A stdio server that needs `HOME` or other variables needs a script of the
  operator's that sets them. One that keeps state between calls only in its
  memory does not work, since each call starts it anew.
- The computer has to be on with the node running, and Figma's app open.
- An engine from before this change cannot read a registry with node
  entries. Remove them before going back to one.
- Not run against the real Figma app or another real MCP server.

## Open questions

- Whether this ADR is accepted.
- Whether loopback URLs should also need an entry in the node's list.
- Whether a node should be able to hold sign-ins or secrets for servers.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
