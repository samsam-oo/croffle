# 0017 — M3 self-hosted nodes, Computer Use, and the licensing boundary

- Status: proposed
- Date: 2026-12-19
- Deciders: project owner
- Superseded in part by [0233](0233-node-home-and-bot-import.md)
  (proposed): in item 6 the node user's home replaces the configurable root.
- Note (2026-12-27): under [0227](0227-first-run-ai-clis.md) (proposed),
  the offline VM disables both CLI downloads at runtime rather than
  at image build. The bundle still carries neither CLI.
- [0212](0212-windows-desktop-and-screen.md) (proposed) amends item 7
  on Windows only: local consent and built-in viewing when no VNC port
  is set. The standalone node's default scopes do not change.
- Note: on 2026-12-19 the project owner approved as M3 defaults the node
  trust model (items 4 to 6: a paired node stays pending until it is
  approved in the app per [0007](0007-pairing-and-authentication.md), all
  scopes preselected there, the operator CLI as an alternative, shell and
  files offered locally by default and screen only when configured, scope
  checks and the rooted file API independent of action approval, shell
  access as the OS user's authority, not a sandbox) and the transport and
  viewing model (items 3 and 7: one outbound link with an independent
  Apache-2.0 codec carrying MCP and RFB, no inbound node ports, one
  authenticated live viewer per node relayed to a configured local VNC
  port, VNC credentials and screen-driver setup left to the operator).
  That approval does not accept this ADR as a whole; items 1, 2, 8, and 9
  are drafted defaults. This is not legal advice.
- Amended in part by: [0046](0046-automatic-approval-by-default.md)
  (proposed), only where item 5 makes every `/computer` action wait for
  approval: that holds with `CROFFLE_APPROVAL_MODE=manual`; in the
  default `auto` mode it runs like an allowed action. Scopes and node
  checks are unchanged. The rest of this ADR stands.
- Amended in part by: [0051](0051-built-in-screen-on-macos-nodes.md)
  (proposed; direction owner-approved 2026-12-20), on macOS only: item 7,
  where without `CROFFLE_VNC_PORT` the node serves the relayed RFB stream
  itself from ScreenCaptureKit and `CGEvent` (a valid port still selects
  the loopback VNC server; an invalid one refuses every stream), and
  item 4, where an unset `CROFFLE_NODE_SCOPES` also offers `screen`. The
  wire, the relay, the grant, and Cua Driver for `/computer` are
  unchanged. The rest of this ADR stands.
- Amended in part by: [0072](0072-node-names.md) (proposed), only item 3:
  `NodeFrame` gains `hostname` 6, which `auth` carries when the engine
  announces that it takes it. The rest of this ADR stands.
- Amended in part by: [0079](0079-browser-for-bots-on-a-node.md)
  (proposed): item 2 gains the MCP tool `browser`; in items 3 and 4 a
  fourth scope, 8 `browser`, never offered by default, and an image in a
  `result` that answers it. The rest of this ADR stands.
- Amended in part by: [0099](0099-mcp-servers-called-from-a-node.md)
  (proposed): in items 3 and 4 a fifth scope, 16 `mcp`, never offered or
  preselected by default, the task methods `croffle/mcp.list`, `.open`, and
  `.request` with their own time limits, and the kind `mcp_result` of at
  most 1 MiB + 1024 bytes for the last one's answer. The rest of this ADR
  stands.
- Amended in part by: [0102](0102-stdio-commands-entered-in-the-app.md)
  (proposed): in item 4 an unset `CROFFLE_NODE_SCOPES` also offers `mcp`,
  which is still never preselected.
- Amended in part by: [0117](0117-choose-which-bots-may-use-a-node.md)
  (proposed): in items 3 and 4 a grant also says which bots may use the
  node, every bot unless chosen otherwise.
- Amended in part by:
  [0143](0143-nodes-with-everything-on-by-default.md) (accepted): "every
  scope preselected" in item 4 covers `browser` and `mcp` too. What an unset
  `CROFFLE_NODE_SCOPES` offers is unchanged.
- Superseded in part by: [0058](0058-ai-screen-observation-through-cua-driver.md)
  (proposed; the owner asked on 2026-12-20 for the agent to see the
  screen through Cua Driver): item 2's "no screen capture", dropped
  images, `--text-only` for every call, and screen-pixel coordinates;
  item 3's 131072-byte limit for a `result` that carries an image; and
  the consequence "Actions are blind". The agent gets a separate
  `computer_observe` tool with screenshots, windows, accessibility
  trees, and zoom. The rest of this ADR stands.
- Amended in part by: [0086](0086-continue-work-in-the-same-window-and-tab.md)
  (proposed), only item 2: `click`, `scroll`, `type`, `key`, and `hotkey`
  may name one window and then act on it in the background. The rest of
  this ADR stands.
- Superseded in part by: [0069](0069-cua-driver-bundled-with-the-macos-node.md)
  (proposed; the owner directed on 2026-12-20 to ship Cua Driver with
  Mac nodes if its licence allows), on macOS only: item 2's "The
  operator installs it; croffle does not bundle, download, or update
  it" and `CROFFLE_CUA_DRIVER` as the only switch, and the consequence
  that screen control depends on an operator-installed program. The
  Mac node package and `node/install-macos.sh` bring the pinned,
  unmodified, signature-checked Cua Driver 0.78.0 app with its licence
  notices (since the proposed
  [0080](0080-ready-to-run-mac-bundle-with-cua-driver.md) the package is
  a ready-to-run bundle), and `croffle-node run --computer-use` uses it.
  Linux and Windows, the driver protocol, and the rest of this ADR stand.

## Context

M2 ([0016](0016-m2-core-pairing-events-chat-approvals.md)) classifies
`/run`, `/write`, and `/read` actions and decides approvals, but no node
exists, so nothing is executed. M3 adds self-hosted nodes: computers the
operator owns, pairs explicitly, and runs the node program on by hand.

Four earlier decisions constrain it:

- Nodes pair like devices and are approved in the app with per-node
  scopes `shell`, `files`, and `screen`
  ([0007](0007-pairing-and-authentication.md)). Nodes connect outbound and
  expose Computer Use as an MCP server
  ([0001](0001-product-scope-and-architecture.md)).
- Screen control uses cua-driver; viewing in the OLLO Linux VM image uses
  VNC ([0008](0008-screen-control-and-viewing.md)).
- The engine, `proto/`, and `web/` are AGPL-3.0-or-later; `node/` and
  `image/` are Apache-2.0 ([0010](0010-licensing-and-contributions.md)),
  and the node links no root-licensed code
  ([0014](0014-m1-workspace-and-tooling.md) item 12). The node therefore
  cannot use `croffle-proto` to talk to the engine.
- The Cua project ships several components under different licenses. As
  of 2026-12-19 its
  [licensing overview](https://github.com/trycua/cua/blob/main/legal/LICENSING.md)
  lists Cua Driver releases as MIT, Cua Spaces as source-available
  FSL-1.1-MIT, the Python SoM package (`libs/python/som`) as
  AGPL-3.0-or-later, and the optional `cua-perception` extension of Cua
  Driver as carrying an AGPL-3.0-only icon detector model
  ([Cua Driver README](https://github.com/trycua/cua/blob/main/libs/cua-driver/README.md)).
  Upstream licensing can change; it was read, not reviewed by a lawyer.

## Decision

Defaults for M3 until the owner accepts or replaces them.

1. **Licensing boundary of the node.** `node/` stays Apache-2.0 and links
   no root-licensed code: no dependency on `croffle-proto`,
   `croffle-engine`, or any file under `proto/`, `engine/`, or `web/`, at
   build time or at run time. The node-to-engine wire format is written
   down in `proto/croffle/v1/node.proto` (AGPL, used by the engine through
   codegen as `NodeFrame`) and in this ADR; the node implements it
   independently by hand in `node/src/wire.rs` with its own Prost
   annotations. Compatibility is proved by byte fixtures written as
   literals in each side's tests, not by sharing files. Moving code
   between the engine and the node needs a license check first
   ([0010](0010-licensing-and-contributions.md)).
2. **Computer Use backend: Cua Driver only.** The node drives the screen
   only through Cua Driver (`cua-driver`, MIT; the license of its Rust
   workspace was checked at version 0.78.0), started as a separate program
   through its documented stdio MCP interface, never linked. The operator
   installs it; croffle does not bundle, download, or update it. The
   backend is off by default; `CROFFLE_CUA_DRIVER` set to the absolute path
   of the `cua-driver` executable turns it on. For each action the node
   starts `<path> mcp --text-only`, sends `initialize` (MCP `2025-06-18`)
   and one `tools/call`, then closes stdin; the call has a 15-second limit,
   stderr is discarded, `CROFFLE_*` variables are removed from the child's
   environment, and any image the driver returns is dropped. The node
   exposes only six input actions and no screen capture: `click`
   `{x, y, button?, count?}`, `move` `{x, y}`, `scroll`
   `{x, y, direction, amount?}`, `type` `{text}`, `key` `{key}`, and
   `hotkey` `{keys}`, mapped to the driver tools `click`, `move_cursor`,
   `scroll`, `type_text`, `press_key`, and `hotkey` on the whole desktop.
   Not used, linked, installed, or required: the `cua-perception`
   extension, the AGPL SoM package (`cua-som`), Cua Spaces and its
   daemons, and `cuabot`. A Cua Driver install that carries the perception
   extension is the operator's choice and outside what croffle documents
   or tests.
3. **Wire contract.** `/node` is a WebSocket carrying binary protobuf
   `Frame` messages (fields `kind` 1, `id` 2, `text` 3, `data` 4,
   `scopes` 5) of at most 131072 bytes, validated on both sides:
   canonical encoding, no unknown fields, and unused fields empty or zero.
   Kinds: `auth` (node key as 64 hex characters plus the scopes the node
   offers), `ready` (effective scopes; 0 means pending), `task` and
   `result` (a JSON-RPC 2.0 MCP request or response, at most 32768 bytes,
   `id` equal to the JSON-RPC numeric ID), `open`, `opened`, and `close`
   (screen stream control, `id` > 0 only), and `rfb` (1 to 65536 bytes of
   raw RFB data for stream `id`). Scope bits: `shell` = 1, `files` = 2,
   `screen` = 4. Keepalive uses WebSocket ping and pong. The node key is
   never logged.
4. **Pairing, approval, and scopes.** The operator issues a node link with
   `croffle-engine pair node <base-url>`; `croffle-node pair` reads that
   link from stdin (never from arguments), redeems it at `POST /api/pair`,
   and stores the engine URL and node key in a state file outside the
   node's file root. A paired node has scope 0 and is pending: it can
   connect, but no task or screen stream reaches it. Scopes are granted
   per node in the app, through `POST /api/nodes/{id}/scopes` with
   `{"scopes": 0..7}` from any active paired device (the approval screen,
   with every scope preselected, is M4 UI), or with
   `croffle-engine grant <id> shell,files,screen|none` by the operator;
   0 withdraws every scope. The grant may come before the node first
   connects or while it waits. The node also limits itself: it offers
   only the scopes listed in its local configuration, and the effective
   scope set is the intersection of the grant and the local list. A grant
   change or revocation closes the node's connection; the node reconnects
   and authenticates again. Approving a risky action never widens a
   node's scopes, file root, or configured backends. The node offers
   `shell` and `files` by default (`CROFFLE_NODE_SCOPES`); `screen` only
   when the operator lists it there, and it is useful only with a
   configured Cua Driver or VNC port.
5. **Action routing.** `/run`, `/read`, `/write`, and `/computer <JSON>`
   chat actions go to a node: to `@<node-id>` when given, otherwise to the
   only eligible online node. The M2 risk classifier runs first, on the
   action without the node selector; every `/computer` action is an input
   action and needs approval. Before dispatch the engine checks the
   invoking device and the node's current scopes again; the node checks
   its own effective scopes again for each call. Each action becomes one
   MCP `tools/call` with the tools `shell` `{command}`, `read_file`
   `{path}`, `write_file`
   `{path, content}`, or `computer` `{action}`; the bounded text result or
   a fixed failure is appended to the event log with the acting device.
6. **Shell and files are trusted access, not a sandbox.** `shell` runs a
   command with the operator's user rights in the node's file root
   (`CROFFLE_NODE_ROOT`), with stdin closed, a cleared environment and a
   minimal `PATH`, a 10-second limit that ends the whole process group or
   job, and at most 12 KiB of combined output. `files` reads and writes
   UTF-8 files of at most 12 KiB below that root only: absolute paths,
   `..`, symbolic links, and special files are refused.
7. **Screen viewing through the engine.** The `screen` scope gates both
   control and viewing. A device opens `GET /api/nodes/{id}/screen` (a
   WebSocket with the same device authentication as `/ws`); the engine
   asks the node to open one stream to the VNC server at loopback port
   `CROFFLE_VNC_PORT` on the node and relays raw RFB bytes, one stream per
   node at a time. No VNC port is exposed and no remote target can be
   chosen. VNC authentication, if any, happens between the viewer and the
   VNC server inside the relayed stream; croffle stores no VNC password.
   Device and node scope are checked again during the stream. The noVNC
   viewer in the app is M4.
8. **Platform claims.** Code paths exist for Linux, macOS, and Windows
   where they differ (process groups versus job objects). Only what the
   quality runner executes on its host counts as verified. Real desktops,
   real VNC servers, and a real Cua Driver are not exercised by tests;
   tests use loopback mocks and a fake driver executable. Cua Driver's own
   platform support is not verified by croffle. Its documentation
   describes macOS 14 or later (Accessibility and Screen Recording granted
   to `CuaDriver.app`), Windows 10 and 11 with a signed-in desktop, and
   64-bit Linux with limits (X11 or XWayland with AT-SPI 2; on native
   Wayland some actions, such as right and middle clicks, are
   unsupported).
9. **Installation and the VM image (`image/`, Apache-2.0).** There is no
   published release. `image/install.sh` installs one `croffle-node`
   binary on Linux or macOS from a local file or an `https` URL and
   requires the expected SHA-256 from a source the operator trusts; it
   never pairs, starts, or registers the node as a service. The OLLO Linux
   VM image definition is a cloud-init NoCloud seed for a Debian 13 cloud
   image, built by `image/build.sh` from one clean git commit: the node
   binary, the default engine image (no AI CLIs), PostgreSQL and Caddy
   images pinned by operator-reviewed digests, and the corresponding
   source of that commit, all listed in a `SHA256SUMS` manifest whose hash
   the seed pins. First boot verifies the bundle, starts the engine stack
   on loopback, and installs the node as an unprivileged user without
   pairing or starting it, and without a screen backend or VNC server.
   Shipping the AGPL engine binaries with their corresponding source is
   how the image meets the AGPL's source obligations; this is a reading of
   the license, not legal advice.

## Alternatives considered

- Link `croffle-proto` into the node: rejected by
  [0014](0014-m1-workspace-and-tooling.md) item 12; it would put AGPL code
  into the Apache-2.0 node.
- Relicense `proto/` or add a schema exception: not chosen by the owner
  ([0014](0014-m1-workspace-and-tooling.md)); not evaluated further here.
- Visual grounding with `cua-perception` or the SoM package: rejected for
  licensing (AGPL components) and scope.
- Cua Spaces or `cuabot` as the node runtime: rejected; separate products
  with their own services and, for Cua Spaces, a source-available license.
- Native screen input on every platform: rejected by
  [0008](0008-screen-control-and-viewing.md).
- Exposing VNC on its own port: rejected; only the engine port is exposed
  ([0001](0001-product-scope-and-architecture.md)).
- Approval by the operator CLI only: replaced by the owner; nodes are
  approved in the app, the CLI is an extra path.
- Shipping the Codex or Claude Code CLIs in the VM image: rejected by the
  owner; they are only an opt-in for a private operator build
  ([0016](0016-m2-core-pairing-events-chat-approvals.md) item 8). Since
  M6 ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md),
  proposed) the operator's own image installs them by default, and the
  VM image build still disables both explicitly.
- A `curl … | sh` installer with a built-in download location: not chosen;
  there is no release to download, and a piped script runs whatever the
  server sends.

## Consequences

- Wire changes must be made twice, in `proto/croffle/v1/node.proto` and in
  `node/src/wire.rs`, and kept in step by the fixtures.
- A granted `shell` scope lets the engine, and anyone holding an active
  device key, run arbitrary commands as the node user in its root. The
  risk classifier and approvals reduce, but do not remove, that risk
  ([security.md](../security.md#m3-nodes)).
- Screen control depends on an operator-installed, separately licensed
  program whose interface may change; the node keeps it behind one narrow
  module. Actions are blind: the node returns no screenshots, so the agent
  relies on the live viewer or on text results.
- [0008](0008-screen-control-and-viewing.md)'s open question on which
  scope gates viewing is answered by default here: `screen` gates both.
- Not part of M3: a web UI for pairing, approving nodes, or viewing
  screens; per-bot node sessions; automatic node start or service
  installation; release artifacts; a screen backend or VNC server in the
  VM image. The image build, a real boot, and the installer's download
  path are not covered by tests; the offline image tests cover the
  installer, the seed, and the bundle verification.

## Open questions

- Whether this ADR is accepted, and whether the owner wants a legal review
  of the node/engine boundary and of the VM image's distribution of AGPL
  binaries.
- Viewing on macOS and Windows nodes, and how a node gets a loopback VNC
  server there ([0008](0008-screen-control-and-viewing.md)).
- Cua Driver's Windows and Linux maturity, whether croffle should pin its
  permission mode (upstream default `standard`, promptless), and its
  default-on telemetry, which the operator turns off with
  `cua-driver telemetry disable`.
- Per-bot sessions on one node ([0001](0001-product-scope-and-architecture.md)).
- Whether the node should run as a service, and key rotation for node
  keys.
