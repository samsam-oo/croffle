# croffle product context

This file is the single source for croffle's product scope, decided and open
items, and shared terms. Decisions themselves live in [docs/adr/](docs/adr/);
see [docs/README.md](docs/README.md) for the index.

## What croffle is

croffle is an open-source bot platform. It consists of:

- one **engine**, the only component the user talks to, and
- any number of **nodes**: computers that the engine controls through
  Computer Use.

Watching each bot's browser or screen live inside the app is the core
feature. The engine is designed for a single user; there are no usernames or
passwords, and devices join through a pairing link.

croffle is built from scratch. OpenMausBot serves only as a methodology
reference.

The commercial goal is to sell OLLO cloud VMs. The OLLO VM image, which comes
with the engine and a node preinstalled, is open source as well. A VM is not
tied to a single bot: one node holds separate sessions for several bots.

## Current status

- **Pre-alpha.** As of 2026-12-20 the code consists of the milestone M1
  skeleton, the M2 engine core, the M3 self-hosted node, the M4 app, the
  M5 services, the M6 AI rework, and the M7 sign-in from chat.
  M1, the foundation for the first demo:
  - engine: an axum service with only `GET`/`HEAD /healthz` (including a
    database check), a local-network address policy with an optional
    trusted-proxy key, environment configuration, a PostgreSQL pool with SQLx
    migrations at startup (the first one creates an empty private `croffle`
    schema; no product tables), and JSON logs;
  - node: a minimal offline Apache-2.0 binary with no capabilities
    (replaced in M3);
  - proto: a small protobuf schema (`Envelope` with `Hello`, `Ping`,
    `ChatMessage`) with Rust and TypeScript codegen and shared byte fixtures;
    nothing sends these messages yet;
  - web: a static three-column shell (bot roster, chat, screen panel) with
    placeholder content, light and dark themes, and the design-system lint
    from [0013](docs/adr/0013-design-system.md) (replaced by the M4 app);
  - deploy: a local Docker Compose stack (engine, PostgreSQL, Caddy serving
    plain HTTP on loopback by default or a chosen LAN address, plus an
    optional HTTPS profile with an internal CA);
  - one quality runner (`pnpm quality`) and a GitHub Actions workflow that
    runs it.
- M2, the engine core, with defaults in the proposed
  [0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md):
  - pairing links issued by the operator CLI, per-device keys, and
    operator-only device listing and revocation; since 2026-12-20 a
    pairing request names the expected kind, and a link of the other
    kind is refused without being spent (proposed
    [0020](docs/adr/0020-pairing-request-expected-kind.md));
  - one shared bot and session roster and one append-only event log per
    engine, readable by every active device over a WebSocket with
    resumable cursors;
  - chat through an AI adapter (`echo` by default; Codex or Claude Code
    CLIs when configured, with credentials sealed in PostgreSQL), replaced
    in M6;
  - `/run`, `/write`, and `/read` actions classified by risk, with
    approval of risky ones by any active device. In M2 no node existed,
    so each action ended with a "node unavailable" result.
- M3, self-hosted nodes, with defaults in the proposed
  [0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md):
  - `croffle-node pair` (pairing link on stdin) and `croffle-node run`, a
    foreground program the operator starts; it connects outbound to
    `/node` with an independent Apache-2.0 implementation of the node
    wire format and opens no listening port;
  - pending nodes approved per node with scopes `shell`, `files`, and
    `screen`, through `POST /api/nodes/{id}/scopes` from any active device
    or `croffle-engine grant`; the node limits itself further with
    `CROFFLE_NODE_SCOPES` (default `shell,files`);
  - `/run`, `/read`, `/write`, and `/computer` actions (optionally
    `@<node-id>`) sent as MCP `tools/call` tasks; shell commands in the
    node's root directory (not a sandbox), file access confined to that
    root, and six blind input actions through an operator-installed Cua
    Driver (off by default; every one needs approval);
  - a live screen relay `GET /api/nodes/{id}/screen` from a VNC server on
    the node's loopback, without an exposed VNC port;
  - `image/`: a SHA-256-checked node installer for Linux and macOS and an
    OLLO Linux VM image definition (cloud-init seed with the engine and
    node), tested offline only.
- M4, the app, with defaults in the proposed
  [0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md):
  - the engine serves the built web UI on its own origin (`/` and
    `/assets/`, from `CROFFLE_WEB_ROOT`), with a self-only content
    security policy;
  - a web client that pairs from the one-time link or a pasted token,
    shows each bot's conversation, shared by every paired device, with
    streamed replies and inline
    approvals, creates bots, approves and edits node scopes, lists and
    revokes devices, and shows a node's screen with a noVNC viewer
    (view-only preview or deliberate takeover);
  - `GET /api/devices` and `POST /api/devices/{id}/revoke` for any active
    device;
  - device keys that survive a restart (owner-directed, see
    [0007](docs/adr/0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys)):
    encrypted under a non-extractable Web Crypto key in IndexedDB when
    available, otherwise in `localStorage`; in the native shell only in the
    OS credential store; chat is not persisted;
  - `native/`: a Tauri v2 shell for one configured engine origin, with
    keychain commands as its only native capability; Android is a target
    platform, but the key store fails closed there until an Android
    Keystore implementation exists (owner-approved, 2026-12-20);
  - the app reads its key store before it redeems a pairing link, so a
    refused store (Android included) leaves the link unused; if saving
    the new key fails, it revokes the new device, and if that revoke
    fails (for example without network) the device stays active until
    it is revoked from another device or the CLI;
  - a browser end-to-end demo and the offline image tests in the quality
    runner.
- M5, optional services, with defaults in the proposed
  [0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md):
  - Slack (Socket Mode), Discord (Gateway), and Telegram (long polling)
    channels, each off unless its tokens and one linked room are set in
    the environment; received messages appear in the default bot's
    conversation, which every paired device sees, as untrusted `channel`
    events attributed to a sponsoring device and never reach the AI or
    trigger anything; `/say` and `/react` from the
    app reply to the linked room, with approval only for risky text and
    the room bound to the approval (since M6 only the AI agent sends
    these; see below);
  - a proposed OLLO login and push interface, off unless
    `CROFFLE_OLLO_URL` is set: a one-time code, a memory-only session,
    and a contentless push for each new approval request;
  - telemetry and crash reporting: one engine-wide choice, preselected on
    and asked on first paired use, changeable in settings; nothing is sent
    before the answer, after an opt-out, or without `CROFFLE_REPORT_URL`
    (unset by default, like every other M5 endpoint and token), and a
    report holds only the engine version and `app_open` or `app_crash`.
- M6, the AI rework, with defaults in the proposed
  [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  after the owner rejected the M2 AI design on 2026-12-20:
  - the Codex and Claude Code CLIs are installed into the operator's
    locally built engine image by default (`INSTALL_CODEX_CLI` and
    `INSTALL_CLAUDE_CLI` default to `1`, pinned and verified downloads);
    such an image is never pushed or published, and the VM image build
    still disables both;
  - the engine has outbound network access in the default Compose stack,
    with `deploy/compose.isolated.yaml` as the optional no-egress
    override;
  - login only through each CLI's own flow, started and finished in the
    app (sign-in URL and code shown only to the starting device, never
    stored); each account is its own random `0700` profile directory on
    the `ai-profiles` volume, any number per provider; the sealed
    `croffle.accounts` table, `CROFFLE_ACCOUNT_KEY`, and
    `croffle-engine import` are removed, and PostgreSQL holds account
    metadata only (provider, label, status, directory name, last check,
    optional account label);
  - per-bot provider, model, and ordered account fallback across
    accounts and providers, changed at runtime in Settings; signed-out
    accounts are skipped, an account that fails before any output or
    tool call (authentication, quota, rate limit, protocol) hands over to
    the next, and each fallback is recorded as an `ai_fallback` event;
    `CROFFLE_AI` only seeds the default for a fresh database;
  - one `croffle.settings` key/value table with a fixed registry for the
    default provider, per-bot AI choices, the telemetry preference
    (moved from its own table), and plain channel options; each change
    is a `settings_changed` event;
  - streamed replies as stored events (`ai_started`, coalesced
    `ai_delta`, `assistant_part`, `assistant`, `ai_cancelled`,
    `ai_failed`) seen live by every device and restored by replay; the
    sender-only `Delta` frame is retired; a Stop button cancels a turn;
    a 2-minute idle limit, 1 hour per account attempt, and 4 MiB per
    turn replace the 180 s and 16 KiB caps, with replies running
    concurrently across bots;
  - CLI tool calls through one `croffle` tool, classified by the M2 risk
    module and routed to nodes like chat actions, with approval only for
    risky ones (Codex reaches it through its code-mode dispatcher, which
    must stay on, and keeps a clock and a few message tools with
    sub-agents off, so this is not a hard sandbox; Codex threads started
    before that fix cannot call `croffle`, so use a new bot for them); a
    secret guard keeps credential-shaped text out of the database,
    events, and logs;
  - account removal deletes the profile directory before its row;
  - channel actions are agent commands, not user commands (owner
    direction, 2026-12-20; proposed
    [0023](docs/adr/0023-agent-channel-tools.md)): `/say` and `/react`
    typed in the app are plain chat for the AI; during a turn the agent
    can post, react, and read the last 10 received messages (`/recent`,
    marked untrusted) through its `croffle` tool or the `croffle channel`
    helper command, which reaches the engine over a private per-attempt
    socket with a one-attempt credential; risky posts wait for approval
    bound to the room, and channel approvals left pending from M5 are
    expired by migration;
  - node onboarding (owner direction, 2026-12-20; proposed
    [0022](docs/adr/0022-node-onboarding.md)): `croffle-node pair` and
    `run` use a per-user default state file when `CROFFLE_NODE_STATE` is
    unset, the pairing link stays off the command line (stdin or a
    prompt), and the app's "Add node" dialog requests a one-time node
    link (`POST /api/nodes/pair`) and shows install-and-pair lines per
    OS that read it from the clipboard.
- M7, AI sign-in from chat, after the owner found no way to connect an
  AI in M6 (owner direction, 2026-12-20; defaults in the proposed
  [0025](docs/adr/0025-m7-ai-sign-in-from-chat.md)):
  - a "Connect AI" card in a chat whose bot uses Echo or has no
    signed-in account of its own provider, with
    one-tap "Sign in with Claude" and "Sign in with ChatGPT (Codex)"
    that create an automatically named account ("Claude 1", "ChatGPT
    1"), renamed later with `POST /api/ai/rename`;
  - one sign-in dialog shared by chat and Settings (link button and
    selectable link, large selectable Codex code, Claude code field,
    polled status, cancel, retry, success), usable over plain HTTP
    without the clipboard API;
  - `start` takes the active bot (`bot_id`, optional for API clients);
    an unsuccessful end of a never-signed-in sign-in erases its profile
    directory before it is reported and keeps the account for a retry,
    and the dialog deletes an account it created when it is left
    before a successful sign-in; an existing account's files are never
    deleted on a cancel;
  - the first sign-in the engine ever records switches `ai.default`
    from the untouched Echo seed to that provider, only for a bot
    without its own choice and never after an explicit choice
    (`settings_changed`); it is a one-time chance;
  - an always-visible "AI for <Bot>" status in the chat header with a
    per-bot quick switch and "Add another account", a first-run
    "Getting started" hint, and a chat confirmation ("Claude is
    connected."), the last two local to the device;
  - login fixes for the pinned CLIs (Claude Code's
    `claude.ai/oauth/authorize` link; Codex's profile directory created
    before its login), and a manual script that starts and cancels the
    real logins in a locally built image.
- Not implemented: per-bot node sessions, channel messages forwarded to a
  bot on their own, more than one room per platform, a real OLLO service
  or telemetry collector, egress filtering inside the stack, and any
  release or signed app. Not verified: any real Codex or Claude Code CLI
  (completing a login, signed-in status, protocols, tool exposure, error
  texts used for fallback; the automated tests use fake executables
  only; M7's script built the engine image with both CLIs and passed
  once on 2026-12-20, but it only starts and cancels the pinned logins
  without signing in), the Compose stack with egress, the
  documented egress firewall rules, a real desktop, VNC server, or Cua
  Driver, Windows and macOS node runs (including the owner-only access
  list the node sets and checks on Windows), building or booting the VM image, any real
  Slack, Discord, Telegram, OLLO, or collector call (M5 is tested only
  against local mocks), bundling the native shell or running it on a real
  device or on macOS, Windows, iOS, or Android (a release build ran only
  on Linux under Xvfb, where it paired and stayed paired across a restart
  with a throwaway Secret Service; the quality runner only compiles and
  unit-tests it), real OS credential stores, and the web client in
  browsers other than the Chromium used by the end-to-end demo.
- Every "decided" item below is an agreed **plan**, not existing behavior,
  unless the list above says it exists. The M1 implementation defaults are
  recorded in the proposed [0014](docs/adr/0014-m1-workspace-and-tooling.md);
  the local network transport is in the proposed
  [0015](docs/adr/0015-local-network-transport-and-ingress.md); the M2
  defaults are in the proposed
  [0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md); the M3
  defaults are in the proposed
  [0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md); the M4
  defaults are in the proposed
  [0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md); the M5
  defaults are in the proposed
  [0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md); the M6
  defaults are in the proposed
  [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md); the
  M7 defaults are in the proposed
  [0025](docs/adr/0025-m7-ai-sign-in-from-chat.md); security
  boundaries of the code are in
  [docs/security.md](docs/security.md#implementation-boundaries).

## Decided

All of the following ADRs have status `accepted` (agreed direction, not
implemented). Proposed ADRs are listed under
[Undecided and proposed](#undecided-and-proposed) instead.

| ADR | Summary |
|---|---|
| [0001](docs/adr/0001-product-scope-and-architecture.md) | The engine is the brain (bots, chat, memory, routines, channels, serves the web UI); nodes are the hands (screen, browser, shell, files). Nodes connect outbound to the engine and expose Computer Use as an MCP server. Only the engine port is exposed; port forwarding is required and there is no relay tunnel. |
| [0002](docs/adr/0002-engine-runtime.md) | The engine runs with Docker Compose, preferably in Rust (axum). Claude and Codex CLIs run inside the engine image with their auth on volumes; the Claude CLI is installed through its official install path, not bundled. Subscription login is the default, with multi-account fallback and per-bot accounts. The owner's 2026-12-19 refinement (credentials sealed in PostgreSQL, CLIs only through opt-in build arguments) was withdrawn on 2026-12-20: the proposed [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) keeps CLI auth in per-account volume directories and installs the CLIs into the operator's unpublished image by default. |
| [0003](docs/adr/0003-transport-and-wire-format.md) | WebSocket with binary frames carrying protobuf messages. State is an append-only event log streamed with resumable cursors; the app is a view of the log. A single writer appends events, and token deltas are coalesced before storage (drafted in M6 as stored `ai_delta` events, [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). |
| [0004](docs/adr/0004-database.md) | PostgreSQL as a Compose container, no Redis. Live fan-out is an in-process broadcast; the database serves replay by cursor. SQLite was rejected because it cannot support rolling updates. |
| [0005](docs/adr/0005-client-app-and-ui-stack.md) | One codebase: a Tauri v2 shell plus the engine-served web UI, built with React and Vite. Liquid Glass starts as a CSS approximation. Goal: very light and web-optimized. A validation spike is still open. |
| [0006](docs/adr/0006-reverse-proxy-and-tls.md) | Caddy as reverse proxy with automatic certificates. How certificates are obtained with a single exposed port is still open. On 2026-12-19 the owner replaced the TLS requirement for local and local-network use (see [0015](docs/adr/0015-local-network-transport-and-ingress.md), proposed). |
| [0007](docs/adr/0007-pairing-and-authentication.md) | Pairing by URL plus a random single-use, short-lived token, followed by a per-device key. Nodes pair the same way and are approved in the app with per-node scopes. Optional OLLO account login for push and cloud only. Open permissions by default; only risky actions need approval. Clarified by the owner on 2026-12-19: device keys survive a browser or app restart, in an encrypted IndexedDB store or else `localStorage` on the web and only the OS keychain in the native app; no chat is persisted, and same-origin script and plain-HTTP attackers can still read the key. |
| [0008](docs/adr/0008-screen-control-and-viewing.md) | Screen control through cua-driver; viewing in the OLLO Linux VM image through VNC with a noVNC client. macOS and Windows nodes without a screen capability start in command/file-only mode. |
| [0009](docs/adr/0009-channels-and-push.md) | Slack, Discord, and Telegram channels with minimal libraries, focused on receiving events; extra features exposed as command-style adapters. Push notifications come from a closed OLLO-hosted server. |
| [0010](docs/adr/0010-licensing-and-contributions.md) | Engine under AGPL-3.0; node and VM image under Apache-2.0; trademark handled separately. No CLA; no external contributions at first; DCO sign-off once contributions open. Clarified by the owner on 2026-12-19: AGPL-3.0-or-later for the root, engine, `proto/`, and `web/`; the Apache-2.0 node links no root-licensed code. |
| [0011](docs/adr/0011-telemetry-and-crash-reports.md) | Telemetry and crash reports enabled by default, with an explicit opt-out question at first start. No secrets or content in reports. |
| [0012](docs/adr/0012-security-principles.md) | Public repository hygiene; authentication, input validation, and permission boundaries designed from the start; account tokens encrypted at rest with a key supplied from outside the disk. Since the owner's 2026-12-20 direction, AI credentials live only in the CLIs' own profile directories, not encrypted with an external key; how this principle applies to them is open. |

## Undecided and proposed

These items are not decided. Do not treat any of them as a requirement.

| Item | State | Notes |
|---|---|---|
| First release scope | open | Ship macOS/Windows/Linux nodes first, or the OLLO Linux VM image first. |
| Tauri spike | open | Validate chat, the noVNC viewer, and CSS glass on a real iOS device ([0005](docs/adr/0005-client-app-and-ui-stack.md)). Not started: M4 adds the shell and its mobile build definition ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)), but it has not been built or run on any device. |
| Windows support in cua-driver | open | Cua Driver itself is MIT-licensed (its optional `cua-perception` extension is not and is not used), and its documentation describes Windows 10/11, macOS 14+, and 64-bit Linux (with limits); croffle has not verified any of them on a real desktop ([0008](docs/adr/0008-screen-control-and-viewing.md), [0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)). |
| Codex CLI license | owner-directed (2026-12-20) | The Codex CLI is Apache-2.0 with bundled third-party components (for example LGPL libraries); Claude Code is proprietary. The owner directed on 2026-12-20 that both CLIs are present by default and that licensing stays clean by not redistributing them: the engine image built on the operator's machine installs both (`INSTALL_CODEX_CLI` and `INSTALL_CLAUDE_CLI` default to `1`) and is never pushed or published; the VM image build disables both ([0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 1, superseding the 2026-12-19 opt-in of [0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md) item 8). Install at build time is a drafted default; first-run download is the open alternative. Whether a redistributed image could carry Codex was not evaluated. |
| Subscription login terms | open (risk) | Using subscription logins carries a terms-of-service risk, accepted at the same level as OpenMausBot. |
| Certificate provisioning | open | For public exposure: DNS-01 or provisioning by the OLLO platform, since HTTP-01 needs ports 80/443 ([0006](docs/adr/0006-reverse-proxy-and-tls.md)). |
| Local network transport | proposed | Directed by the owner on 2026-12-19 ([0015](docs/adr/0015-local-network-transport-and-ingress.md)): Compose serves plain HTTP (`ws://` for clients) on `127.0.0.1:8080` or a LAN address from `CROFFLE_BIND_ADDR`, HTTPS only as the `https` profile; the engine admits only loopback, private, ULA, and link-local addresses unless `CROFFLE_ALLOW_PUBLIC=1`, and trusts `X-Forwarded-For` only with the Caddy proxy key. Not safe on a hostile LAN. Open: DNS-rebinding checks, iOS connection by IP or `.local` name. |
| First demo target | proposed | "Chat with a bot in the app and run a command on the VM", in about two weeks. |
| Design system | proposed | shadcn/ui on Tailwind v4 with CSS-variable tokens, enforced by real ESLint rules so a violation fails lint, the quality gate, and CI (`lint:design`, implemented in M1; see [docs/quality.md](docs/quality.md)). Decided by the owner on 2026-12-19: a light theme (main) and a dark theme as token sets over the same layout, tweakcn used once only to generate the initial tokens, and the layout structure (bot roster left, chat center, right panel for the bot's screen with status/preview/takeover, routines list whose position is not decided). The ESLint plugin (`eslint-plugin-better-tailwindcss`), the spacing scale (4px grid with a fixed step list), and the other token scales and lint rules are no longer open: owner-delegated decisions on 2026-12-19, made by the assistant on the owner's explicit delegation. On 2026-12-20 the owner replaced the thin-line visual direction ([0024](docs/adr/0024-tonal-chat-app-design.md)): a calm chat-app look with regions separated by background tone, not borders, in both themes. Drafted in 0024: tonal color roles, radius steps `xl` and `2xl`, and times shown only for live messages. Remaining: owner acceptance of [0013](docs/adr/0013-design-system.md) as a whole and of [0024](docs/adr/0024-tonal-chat-app-design.md). |
| M1 workspace and tooling | proposed | Defaults used by the M1 code ([0014](docs/adr/0014-m1-workspace-and-tooling.md)): one Cargo workspace plus a pnpm `web/` package; SQLx migrations; offline codegen (Prost with vendored `protoc`, local Buf with Protobuf-ES); strict wire validation; ephemeral Unix-socket PostgreSQL for tests; loopback-only Caddy with an internal CA; web shell served by Vite, not the engine; no stylelint, an empty inline `style` allowlist, and a zero disable budget. The owner approved these as M1 defaults on 2026-12-19 and confirmed the licensing items (AGPL-3.0-or-later for the root, engine, `proto/`, and `web/`; no shared code linked into the Apache-2.0 node); the ADR itself is not accepted. |
| Routines list placement | open | Not placed in the M1 web shell ([0013](docs/adr/0013-design-system.md)). |
| M2 engine core | proposed | Defaults used by the M2 code ([0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md)). Directed by the owner on 2026-12-19: one shared conversation (bots, sessions, events) per engine for all active devices, with the acting device recorded on every event; any active device may decide a pending approval, first decision wins; only risk-classified actions need approval, not every shell command or write. The owner's 2026-12-19 approval of AI credentials sealed in PostgreSQL and of AI CLIs only through opt-in build arguments was withdrawn on 2026-12-20 and replaced by [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md). Pairing details, the socket protocol, and the rest of the AI adapters are drafted defaults; the ADR is not accepted. |
| M3 self-hosted nodes | proposed | Defaults used by the M3 code ([0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)). Approved by the owner on 2026-12-19 as defaults: nodes pair pending and are approved in the app (all scopes preselected) or by the CLI; the node offers shell and files by default and screen only when configured; scope checks and the rooted file API are independent of action approval, which never overrides them; shell access is the OS user's authority, not a sandbox; one outbound link with an independent Apache-2.0 codec carries MCP and RFB, with no inbound node ports; one authenticated viewer per node is relayed to a configured local VNC port; VNC credentials and screen-driver setup stay with the operator. Drafted, not approved: Cua Driver as the only Computer Use backend (no AGPL `cua-perception` or SoM package, no Cua Spaces or `cuabot`), the action set and limits, and the installer and VM image definition. The ADR is not accepted. |
| Viewing on macOS and Windows nodes | open | The relay needs a VNC server on the node's loopback; how macOS and Windows nodes provide one is not decided ([0008](docs/adr/0008-screen-control-and-viewing.md)). |
| Node key rotation | open | A node key lives in a 0600 state file until the node is revoked; there is no rotation ([0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)). |
| Risky actions | proposed | Classification in [0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md) item 6: destructive deletion, credential and key access, system path writes, external transfers, privilege elevation, and opaque execution. It is a heuristic, not a sandbox ([docs/security.md](docs/security.md#m2-risky-actions)). Completeness is open. |
| M4 app | proposed | Defaults used by the M4 code ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)): the engine serves the web UI on one origin; the web client pairs, chats, approves, grants node scopes, views screens, and manages devices; the Tauri shell opens one configured engine origin. Directed by the owner on 2026-12-19: persistent device key storage as recorded in [0007](docs/adr/0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys). The rest is drafted; the ADR is not accepted. |
| Device management in the app | proposed | Implemented in M4 as a default ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)): any active device lists devices and revokes any of them, itself included. Whether every device should hold that power is open. |
| Android native shell | owner-approved (2026-12-20) | Android is a target platform of the native shell. In M4 its key commands fail closed on Android (no plaintext or web storage fallback), so the app refuses to pair there and leaves the pairing link unused; an Android Keystore implementation is remaining roadmap work ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)). |
| Pairing request kind | proposed | `POST /api/pair` takes exactly `{"token","kind"}` with `kind` `device` or `node`, mandatory, no aliases or compatibility mode. A token of the other kind gets the same `401` as an invalid one, counts against the rate limits, stays unused, and creates no credential; clients still check the returned kind ([0020](docs/adr/0020-pairing-request-expected-kind.md)). Pre-release breaking change shipped with every client at once; awaiting owner acceptance. |
| Stored device key lifetime | open | Device keys persist until revoked; expiry, rotation, or a local unlock before use are not decided ([0007](docs/adr/0007-pairing-and-authentication.md)). |
| M5 services | proposed | Defaults used by the M5 code ([0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md)). Directed by the owner on 2026-12-20: no inbound webhooks or history polling (Slack Socket Mode, Discord Gateway, Telegram long polling, bounded reconnects); replies and reactions to the linked room allowed by default, approval only for risky text; unknown targets fail closed; channel text never causes actions, messages, or AI instructions; one linked room per platform, with a risky approval bound to that room across restarts and room changes. Approved as defaults: the optional OLLO login and generic approval push, and telemetry preselected on with nothing sent before the first answer or without an operator-set endpoint. Since 2026-12-20 replies and reactions are sent only by the AI agent ([0023](docs/adr/0023-agent-channel-tools.md)), and the default egress, telemetry storage, and channel settings of [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) apply. The ADR is not accepted. |
| Channel bot tokens at rest | open | M5 reads channel tokens only from the environment and never stores them; whether they count as account tokens to be sealed is not decided ([0009](docs/adr/0009-channels-and-push.md), [0012](docs/adr/0012-security-principles.md)). |
| OLLO service interface | proposed | The login, push, and logout requests of [0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md) item 6 are a proposal tested against a mock; no OLLO service, host, or phone delivery exists. |
| Telemetry collection | open | Collector, retention, and separate switches for usage and crash reports are not decided ([0011](docs/adr/0011-telemetry-and-crash-reports.md)); M5 sends only to an operator-set `CROFFLE_REPORT_URL`. |
| Channel messages to bots | proposed | M5 stored channel messages as untrusted events only. Proposed in [0023](docs/adr/0023-agent-channel-tools.md): during a turn the agent may pull the last 10 messages of its own bot's session with `/recent`, marked as untrusted data, never forwarded on their own and never authorizing anything. Prompt-injection defenses beyond the risk classifier and approvals are open. |
| Agent channel tools | proposed | Directed by the owner on 2026-12-20: channel actions are commands the AI agent calls, not slash commands typed by the user; the user `/say` and `/react` path is removed ([0023](docs/adr/0023-agent-channel-tools.md)). Drafted defaults: the `croffle` tool actions and the `croffle channel` helper command over a per-attempt socket and credential, `/recent`, and the gating details. The ADR is not accepted. |
| Node onboarding | proposed | Directed by the owner on 2026-12-20 ([0022](docs/adr/0022-node-onboarding.md)): a per-user default node state file when `CROFFLE_NODE_STATE` is unset, the pairing token never on the command line, and ready-to-copy install-and-pair lines per OS in the app, with an end-to-end run without the variable. The rest is drafted; the ADR is not accepted. |
| M6 AI engines | proposed | Defaults used by the M6 code ([0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). Directed by the owner on 2026-12-20: both CLIs present by default without redistributing them; outbound network by default; no credential import, login and all vendor traffic through the CLIs; streaming replies with resumed sessions; provider stored in the database per bot and changeable at runtime; no token or other secret in PostgreSQL, ever (the sealed `croffle.accounts` table and `CROFFLE_ACCOUNT_KEY` removed); any number of accounts per provider in separate profile directories with ordered per-bot fallback across accounts and providers, a recorded fallback event, and removal without leftover credential files; one settings table instead of a table per setting. Drafted, not approved: the exact limits (2-minute idle, 1 hour per account attempt, 4 MiB per turn, 16 KiB delta events), fallback rules (first account matches the bot's provider, empty list means all accounts of that provider, protocol failures also fall back, no retry after output or a tool call), login phases and 10-minute lifetime, the `croffle` tool, the settings registry and its keys, and the secret guard's patterns. Real CLIs are unverified. The ADR is not accepted. |
| CLI install timing | open | Build-time install into the operator's image is the M6 default; first-run download into the AI volume is the alternative the owner allowed ([0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). |
| AI credentials at rest | open | CLI login files live in clear in per-account `0700` directories on the `ai-profiles` volume, not encrypted with an external key as [0012](docs/adr/0012-security-principles.md) states for account tokens. Whether 0012 is amended for CLI-owned credentials or the volume must be encrypted is not decided. |
| Engine egress filtering | open | The engine and the CLIs have unfiltered outbound access by default, including the host's LAN; a host firewall rule is documented, not applied ([docs/security.md](docs/security.md#m6-engine-egress)). |
| M7 AI sign-in from chat | proposed | Directed by the owner on 2026-12-20 ([0025](docs/adr/0025-m7-ai-sign-in-from-chat.md)): a "Connect AI" card in chat with one-tap Claude and ChatGPT (Codex) sign-in, an inline mobile-friendly login dialog, a switch of `ai.default` from Echo after the first successful login without ever overriding an explicit choice, an always-visible AI status with quick switch, a first-run hint, and a check that the real logins start. Drafted defaults: the exact switch conditions (first sign-in ever, bot without its own choice, untouched seed, a one-time chance), erasing a new account's directory on an unsuccessful end, the dialog deleting an account it created, automatic labels with `POST /api/ai/rename`, and the Claude link allowlist. Open: whether the switch should set the bot's own choice instead, and completing a real sign-in, which nothing has verified. |
| AI delta retention | open | Every coalesced `ai_delta` event stays in the append-only log; retention or compaction is not decided ([0003](docs/adr/0003-transport-and-wire-format.md), [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). |

## Out of scope

- **Backups.** Backing up engine data and VMs is the OLLO platform's concern,
  not croffle's.
- **Multi-user or multi-tenant engines.** One engine serves one user.
- **Relay tunnels.** The engine is reached directly through its exposed port.

## Glossary

- **engine**: The single central service. It owns bots, chat, memory,
  routines, and channels, stores the event log, and serves the web UI. The
  user interacts only with the engine.
- **node**: A computer (physical machine or VM) that the engine controls. It
  provides screen, browser, shell, and file capabilities and connects
  outbound to the engine. In M3 it is the `croffle-node` program, started
  by the operator, acting as the OS user that runs it.
- **scope**: A capability granted to one node: `shell`, `files`, or
  `screen`. A node can use only scopes that are both granted in the engine
  and offered in its own configuration. A **pending** node has no granted
  scopes yet.
- **node root**: The directory (`CROFFLE_NODE_ROOT`) where a node runs shell
  commands and below which its file access is confined.
- **bot**: An agent configured in the engine, with its own chat, memory,
  routines, and its own AI provider, model, and account order (M6).
- **provider**: The AI engine a bot uses: `codex` (Codex CLI), `claude`
  (Claude Code CLI), or `echo` (a built-in test provider that repeats
  the message).
- **AI account**: One login to a provider through its CLI. The engine
  stores only its metadata; the login itself lives in the account's
  **profile directory**, a randomly named `0700` directory on the AI
  volume that the CLI uses as `CODEX_HOME` or `CLAUDE_CONFIG_DIR`.
- **Connect AI**: The chat card, shown while a bot has no signed-in
  account of its provider, that creates and signs in a new AI account
  with one tap (M7).
- **first sign-in**: The first time the engine records any AI account
  signed in; the only moment `ai.default` may switch from Echo on its
  own (M7).
- **account order**: A bot's ordered fallback list of AI accounts. A run
  skips signed-out accounts and moves to the next account when one fails
  before any output or tool call, recording an `ai_fallback` event.
- **turn**: One AI reply to one chat message, from its `ai_started`
  event to `assistant`, `ai_cancelled`, or `ai_failed`; the cursor of
  `ai_started` identifies it.
- **setting**: One key in the engine's settings table (for example
  `telemetry`, `ai.default`, `bot.<id>.ai`, `channels`), validated
  against a fixed registry; each change is a `settings_changed` event.
- **session**: A per-bot workspace on a node. One node can hold sessions for
  several bots, each with its own browser or screen state.
- **pairing**: Joining a device or node to an engine with a pairing link
  (engine URL plus a random single-use token), after which a per-device key
  is issued.
- **device**: A client (app or browser) paired with the engine. Any active
  device can list and revoke devices in the app (M4); the operator CLI can
  too. A device keeps its key across restarts until it is revoked or
  disconnected. All active devices share the same bots and every bot's
  conversation.
- **actor**: The device that caused an event, recorded by the engine as the
  event's `actor_id`.
- **approval**: A pending decision on a risky action. Any active device can
  approve or deny it; the first decision wins.
- **action**: A `/run`, `/write`, `/read`, or `/computer` chat command meant
  for a node, as opposed to chat for the AI.
- **event log**: The append-only record of everything that happens in the
  engine. Clients read it as a stream from a cursor and can resume where they
  stopped.
- **Computer Use**: The ability of an LLM agent to operate a computer through
  screen, mouse, keyboard, browser, shell, and file actions. Nodes expose it
  to the engine as an MCP server; in M3 screen input goes through Cua
  Driver.
- **channel**: An external chat service (Slack, Discord, Telegram) through
  which bots receive events and reply. In M5 each enabled platform has one
  **linked room** (a Slack or Discord channel, or a Telegram chat), set
  by the operator; it is the only place messages are read from and sent
  to.
- **channel event**: A message received from a linked room, stored in the
  default bot's conversation as an event of kind `channel`. It is untrusted
  external text: never a command or an approval, and never forwarded to
  the AI on its own; since M6 the agent can pull recent ones as untrusted
  data.
- **channel tools**: `/say`, `/react`, and `/recent`, which only the AI
  agent calls during a turn (through its `croffle` tool or the `croffle
  channel` helper command), never a user (M6).
- **sponsoring device**: The active paired device named by
  `CROFFLE_CHANNEL_DEVICE` that channel events are attributed to; channels
  stop accepting and sending while it is not active.
- **routine**: A scheduled or triggered task that a bot runs without a direct
  user message.
- **proxy key**: The random `CROFFLE_PROXY_KEY` shared by Caddy and the
  engine. Caddy sends it with each request to prove that the forwarded
  client address came from Caddy.
- **OLLO**: The commercial cloud brand that sells VMs running the OLLO VM
  image (engine and node preinstalled).
- **native shell**: The Tauri v2 app in `native/` that opens the
  engine-served web UI of one configured engine origin and keeps the
  device key in the operating system's credential store.
- **takeover**: The interactive mode of the screen panel, in which the
  user's mouse and keyboard reach the node's screen; the default preview
  is view-only.
- **telemetry preference**: The engine-wide choice whether the app may
  send usage and crash reports, stored as the `telemetry` setting. It
  starts enabled and unanswered; nothing is sent until a device answers.
