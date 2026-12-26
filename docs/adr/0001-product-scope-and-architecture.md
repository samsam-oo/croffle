# 0001 — Product scope and architecture

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner
- Note (2026-12-26): [0159](0159-independent-accounts.md) (proposed)
  revisits the multiple engines alternative only for shared rooms between
  installations. Each installation still has one engine and one owner.
  Each person uses their own engine, not a device paired to a friend's.
- Superseded in part by [0163](0163-local-accounts-and-friends.md)
  (proposed): one engine may have several local users, each with a private
  workspace. There is still one installation owner.

## Context

croffle is an open-source bot platform. A user runs bots that act on real
computers: they browse, operate desktop applications, run shell commands, and
work with files. Watching what each bot is doing on its browser or screen,
from inside the app, is the core feature of the product.

The commercial goal is to sell OLLO cloud VMs. The OLLO VM image, which ships
with croffle preinstalled, is open source as well. VMs are not allocated per
bot; a single machine hosts sessions for several bots.

The product targets a single user running a single engine. OpenMausBot is used
only as a methodology reference; croffle is written from scratch and shares no
code with it. Backups are handled by the OLLO platform and are out of scope.

Nothing described here is implemented yet.

## Decision

croffle is split into two components:

- **Engine** (the brain): owns bots, chat, memory, routines, and channels, and
  serves the web UI. The user talks only to the engine; there is exactly one
  engine per installation.
- **Node** (the hands): a computer the engine controls via Computer Use. A node
  provides screen, browser, shell, and file capabilities and holds per-bot
  sessions.

Connectivity rules:

- Nodes connect **outbound** to the engine. The engine never dials into nodes.
- Each node exposes its Computer Use capabilities to the engine as an
  **MCP server** over that connection.
- Only the engine port is exposed to the network. Reaching the engine from
  outside requires port forwarding; there is no relay tunnel.

## Alternatives considered

- Multiple engines or multi-tenant accounts: not pursued; the product is
  single-user oriented (see [0007](0007-pairing-and-authentication.md)).
- One VM per bot: rejected in favor of per-bot sessions on a shared node.
- A relay tunnel for reachability: rejected; port forwarding is required.
- Engine-initiated connections to nodes: not evaluated in depth; implicitly
  rejected by the outbound-only rule.

## Consequences

- Nodes can sit behind NAT or firewalls without inbound rules, since they dial
  out to the engine.
- Self-hosters must make one engine port reachable themselves (port
  forwarding). Whether OLLO cloud VMs handle this for the user is not decided.
- The engine is a single point of control and failure for all bots.
- Likely implication (not decided): a node isolates per-bot sessions from each
  other. How strong that isolation must be is an open question.
- Using MCP for node capabilities keeps the engine-to-node contract explicit
  and tool-shaped, which also constrains how node features are designed.
- Wire format, runtime, storage, and UI are decided separately in
  [0002](0002-engine-runtime.md) through
  [0005](0005-client-app-and-ui-stack.md).

## Open questions

- First-release scope: macOS/Windows/Linux nodes versus the OLLO Linux VM image
  first. Tracked in [CONTEXT.md](../../CONTEXT.md).
- First demo target ("chat with a bot in the app and run a command on the VM").
  Tracked in [CONTEXT.md](../../CONTEXT.md).
- Required isolation between per-bot sessions on one node.
- Whether OLLO cloud VMs set up engine reachability on the user's behalf.
