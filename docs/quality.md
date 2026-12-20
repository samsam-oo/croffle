# Quality contract

- Status: proposed
- Date: 2026-12-20

The gates below are implemented for the milestone M1 skeleton, the M2
engine core, the M3 self-hosted node, the M4 app, the M5 services, and
the M6 AI rework by one root runner and a GitHub Actions workflow. The contract
stays proposed and becomes binding once the project owner accepts it. The
tooling choices behind it are proposed defaults in
[ADR 0014](adr/0014-m1-workspace-and-tooling.md). A
command listed here is not evidence that it passes; see
[Reporting rule](#reporting-rule).

## One standard for all apps

The same kinds of gates apply to every app. No app gets a weaker setup than
the others.

| App | Language / stack | Planned in |
|---|---|---|
| engine | Rust (axum) | [ADR 0002](adr/0002-engine-runtime.md) |
| node | Rust since M1 (language not decided by an ADR) | [ADR 0001](adr/0001-product-scope-and-architecture.md), [ADR 0014](adr/0014-m1-workspace-and-tooling.md), [ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md) |
| image (installer, VM seed) | POSIX `sh` and Bash scripts | [ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md) |
| proto (shared schema) | protobuf, Prost (Rust) and Protobuf-ES (TypeScript) | [ADR 0003](adr/0003-transport-and-wire-format.md), [ADR 0014](adr/0014-m1-workspace-and-tooling.md) |
| web UI | React + Vite + TypeScript | [ADR 0005](adr/0005-client-app-and-ui-stack.md), [ADR 0018](adr/0018-m4-app-client-shell-and-device-credentials.md) |
| native shell (`native/`) | Rust, Tauri v2 | [ADR 0005](adr/0005-client-app-and-ui-stack.md), [ADR 0018](adr/0018-m4-app-client-shell-and-device-credentials.md) |

Every app must have:

- **Format check** that runs without modifying files.
- **Lint** with warnings treated as errors.
- **Type check** (compiler or type checker, strict settings).
- **Tests**: unit tests, plus integration tests where the app touches
  PostgreSQL, the wire protocol, or another component.
- **Build** of the real release artifact.

Exceptions (suppressions, skipped tests, relaxed settings) need a written
reason, a narrow scope, an owner, and a removal condition, and must be
approved by the project owner.

## Gate commands

Run every gate from the repository root:

```sh
pnpm quality    # runs bash scripts/quality.sh
```

Requirements: Rust 1.99.1 with `rustfmt` and `clippy`, Node 24, pnpm
12.14.0, and PostgreSQL server binaries (`initdb`, `pg_ctl`, `createdb`).
The runner looks for them in `$PG_BINDIR`, then `pg_config --bindir`, then
`initdb` on `PATH`, then the newest `/usr/lib/postgresql/*/bin`. It must run
as a non-root user. It unsets `DATABASE_URL` and the libpq `PG*` variables
(except `PG_BINDIR`) at start. Since M4 it also needs:

- the system libraries of the Tauri shell, which is a workspace member:
  on Debian or Ubuntu `pkg-config`, `libwebkit2gtk-4.1-dev`, and
  `libdbus-1-dev` (the packages CI installs); other platforms need Tauri's
  documented prerequisites;
- the Playwright Chromium headless shell for the current user, installed
  once after `pnpm install` with
  `pnpm --dir web exec playwright install --only-shell chromium` (into
  `PLAYWRIGHT_BROWSERS_PATH` or the user cache; a missing browser fails
  gate 15). The runner installs nothing itself.

The runner stops at the first failing gate with a non-zero exit code and
prints a summary of the gates that passed. Gates, in order:

| # | Gate | Command |
|---|---|---|
| 1 | Dependencies (frozen lockfile) | `pnpm install --frozen-lockfile` |
| 2 | Format check, Rust | `cargo fmt --all --check` |
| 3 | Format check, web (Prettier) | `pnpm --dir web run format:check` |
| 4 | Format check, protobuf | `pnpm --dir web exec buf format --diff --exit-code ../proto` |
| 5 | Lint, Rust (warnings are errors) | `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| 6 | Lint, protobuf | `pnpm --dir web exec buf lint ../proto` |
| 7 | Lint, web, including the design-system gate | `pnpm --dir web run lint` |
| 8 | Type check, Rust | `cargo check --workspace --all-targets --locked` |
| 9 | Type check, web | `pnpm --dir web run typecheck` |
| 10 | Tests, Rust (unit, PostgreSQL integration, WebSocket, AI runs against fake Codex and Claude Code CLIs, AI accounts, login, the first-sign-in switch, renaming, settings, tool calls, and the channel helper, the secret guard, wire interop, node link and screen relay, node program, device routes and web UI serving, native shell origin and command checks, channel adapters, intake, settings, agent channel tools, and room binding, OLLO login and push, telemetry, all against loopback mocks) | `cargo test --workspace --locked` |
| 11 | Tests, web (Vitest for the app, connection, storage, chat with streamed AI replies, Stop, tool calls, and channel messages, AI settings, Connect AI, the sign-in dialog, and the chat's AI status, settings, telemetry, OLLO login, adding a node, and screen panel, plus design rule tests) | `pnpm --dir web run test` |
| 12 | Tests, image scripts (offline) | `bash image/tests/run.sh` |
| 13 | Build, Rust release | `cargo build --workspace --release --locked` |
| 14 | Build, web | `pnpm --dir web run build` |
| 15 | End-to-end app demo (release engine and node, Chromium, mock VNC) | `node web/e2e/demo.mjs` (with the environment below) |

- **Codegen.** `cargo build`/`test` generate the Rust protobuf types; the web
  `dev`, `build`, `typecheck`, `test`, and `lint` scripts first generate the
  TypeScript types into `web/src/generated/` (not tracked) with the local
  Buf CLI.
- **Rust lints.** Workspace lints forbid `unsafe_code` and deny
  `clippy::unwrap_used`, `dbg_macro`, `todo`, and `unimplemented`, in tests
  too.
- **Test database.** For gate 10 only, the runner creates a throwaway cluster
  in a fresh private directory (`mktemp -d`, mode 0700) with `initdb`, no TCP
  listener (`listen_addresses=''`), a Unix socket in that directory, trust
  authentication, and `fsync` off, then sets `DATABASE_URL` to
  `postgres://croffle@localhost:5432/croffle_test?host=<tmp>/socket`. The
  cluster is stopped and deleted on exit; if it cannot be stopped, the
  directory is kept and the run fails.
- **Engine integration tests.** Each area has its own file under
  `engine/tests/integration/`. The test that covers the first migration
  applies only `0001`; every other test applies all migrations. WebSocket
  tests run a real server on loopback. Node link and screen relay tests
  (`nodes.rs`, `viewer.rs`) use mock nodes on loopback.
- **M6 AI tests.** `ai.rs` runs the engine against fake `codex` and
  `claude` executables (`fakes.rs`) in temporary directories that speak
  the app-server and stream-json formats of the pinned versions:
  streaming, resume, fallback across two accounts with different fake
  tokens (including a simulated rate limit), idle timeout, cancellation,
  and tool calls. `ai_login.rs` covers the login phases and status
  probes (since M7 also the pinned Claude Code prompt form, cancel
  erasing a fresh profile and a retry, an existing login never erased,
  a finished login winning over cancel, and a wrong code),
  `ai_connect.rs` the M7 first-sign-in switch of `ai.default` (explicit
  choices kept, choices saved during a sign-in winning, failed and
  cancelled sign-ins keeping the chance, a status check using it up, an
  upgraded engine) and renaming, `ai_data.rs` the account, settings, and
  removal routes
  (including that removal deletes the profile directory), `ai_tools.rs`
  the tool gate and approvals, `settings.rs` and `channel_settings.rs`
  the settings registry and its migration, and the channel helper and
  agent channel tools run through a real turn. A leak check fails if a
  fake token, sign-in URL, device code, or helper credential appears in
  any table, event, or captured log line. No test calls a real Codex or
  Claude Code CLI, logs in, uses real credentials, or needs network.
- **M5 service tests.** The Slack, Discord, and Telegram adapters are
  tested in their modules against loopback HTTP and WebSocket servers
  that imitate Socket Mode, the Gateway, and the Bot API, with test
  sinks; `channels.rs` covers persistent intake, deduplication, replay,
  sponsor checks, and dispatch (since M6 only from the agent's tool
  path; `/say` and `/react` typed by a user are plain chat),
  `agent_channel.rs` the agent's channel tools and the `croffle channel`
  helper through a real AI turn, risk approval, and the room bound to an
  approval across a reconfiguration, `hosted.rs` the OLLO routes against a mock
  service, and `telemetry.rs` the preference and reports against a mock
  collector, including no report before the answer or after an opt-out.
  Tests use fabricated tokens that do not match real token formats of
  secret scanners, need no network or CA store, and never reach a real
  provider, OLLO, or collector.
- **Node tests.** Unit tests in `node/src/` and integration tests in
  `node/tests/` (`cli.rs`, `client.rs`) run in gate 10. They use mock
  engines, a mock VNC server, and throwaway directories on loopback; the
  Computer Use tests run a fake `cua-driver` executable on Unix only. No
  test touches a real screen, VNC server, Cua Driver, or remote host. Both
  the engine and the node check the node wire format against the same
  byte fixtures, written separately into each side's tests.
- **Native shell.** `native/` is a Cargo workspace member, so gates 2, 5,
  8, 10, and 13 format, lint, check, test (origin policy and command
  checks), and compile it for the host. No gate bundles it with the Tauri
  CLI, signs it, builds a mobile target, or starts it; a manual run of the
  release build on Linux under Xvfb with a throwaway Secret Service is
  recorded in [security.md](security.md#implementation-boundaries).
- **Image tests (gate 12 since M4).** `bash image/tests/run.sh` tests the
  node installer, the VM seed builder, and first-boot bundle verification
  offline with fake artifacts; `docker`, `curl`, `wget`, and `xorriso` are
  replaced by stubs that fail the run if called. It needs no network. The
  image scripts have no format or lint gate.
- **End-to-end demo (gate 15).** `web/e2e/demo.mjs` drives the built app
  in the Playwright Chromium headless shell against the release
  `croffle-engine` (with the `croffle` helper beside it) and `croffle-node`
  and `web/dist`. The runner creates a
  fresh database `croffle_e2e` in the throwaway cluster and runs the
  script with an empty environment (`env -i`) except `PATH`, `LANG`, a
  private `HOME` and `TMPDIR` under a fresh 0700 directory, `DATABASE_URL`,
  `PLAYWRIGHT_BROWSERS_PATH`, and, if set, `CROFFLE_E2E_SCREENSHOTS`. The
  engine listens on a random loopback port with `CROFFLE_AI=echo` and,
  as its whole `PATH`, an empty private directory in the run directory,
  and a mock VNC server (RFB 3.8, no
  authentication, one small raw frame) on another; every child process
  gets an empty `HOME` inside the run directory and no XDG or state
  variables. The demo pastes a node link from `croffle-engine pair node`
  into the device pairing form and checks that it is refused, pairs a
  device through that form, opens "Add node", checks its install and
  pair lines for every OS (no link, token, or origin in them), copies the
  one-time node link with the dialog's button, checks that an unpaired
  browser refuses it as a device link without spending it, pairs the
  node with it through `croffle-node pair` on stdin without
  `CROFFLE_NODE_STATE` (the state file lands on the default path, mode
  0600 in a 0700 directory), approves the node in the app with every
  scope preselected, checks an Echo reply, the output and exit status
  of a `/run printf` command, a risky `/run rm` denied (file kept) and
  then approved (file removed), `/say` and `/react` typed by the user
  shown as plain chat that Echo repeats, the first-use usage report
  question answered with an opt-out and Settings showing that choice
  without an OLLO login (the engine has no report or OLLO endpoint),
  AI sign-in (M7): "Add and sign in" in Settings reporting the missing
  CLI and the dialog's "Close" removing that new account with no profile
  directory left; then the demo writes fake `codex` and `claude`
  programs (`web/e2e/fakes.mjs`, POSIX `sh`) into the engine's `PATH`
  directory, which answer only the login and status commands with a
  fabricated link, code, and credential file and exit 64 on anything
  else, so no model request is possible; the "Getting started" hint and
  the "Connect AI" card; a Codex sign-in showing its device code and
  "Copy code", "Cancel sign-in" leaving no profile directory, and
  "Close" dropping the account; at a 390-pixel width "Show Connect AI",
  a wrong Claude code ending in "Sign-in failed. Try again.", "Try
  again" with the right code, "Claude is connected" and "Done", the chat
  confirmation that the bot now answers with "Claude 1", the header "AI
  for croffle: Claude Code · Claude 1", and the quick switch back to
  Echo; in Settings, renaming the account, a bot's provider and model
  saved, reloaded, and set back to Echo, and removing the account with
  no profile directory left; the engine's output and the page and its
  storage checked free of the fake link, code, and credential; the
  sign-in dialog checked with axe and for no sideways scrolling at 390
  pixels; Settings fitting a 320-pixel
  width, the noVNC preview (the mock frame on the canvas, no input)
  and pointer input after "Take over", a second device paired from a
  `#pair=` link (fragment removed, same conversation, not asked again
  about usage reports) and revoked from the first, a browser restart
  with the same profile that stays paired (a non-extractable
  AES-GCM key in IndexedDB, nothing in `localStorage` or
  `sessionStorage`), "Disconnect" clearing the stored records, and axe
  (WCAG 2.0, 2.1, and 2.2 A and AA tags; any violation fails) on the
  pairing page, in both themes, in Settings after its entry animation
  has settled, and at a 390 × 844 page width, Settings included. It fails
  on any request to another origin, a key or token in a URL or the page,
  a usage report
  request, a page error, or a content security policy violation. The
  run is bounded to 8 minutes (30 s per step), always stops its browsers
  and processes and deletes its
  directory, and redacts 64-hex strings and `pair=` fragments from its
  output. `CROFFLE_E2E_SCREENSHOTS`, set to an existing absolute directory
  outside the repository, saves screenshots there, with the sign-in link
  and code masked; nothing is written into the repository.
- **Real sign-in start check (manual, not a gate).**
  `node scripts/check-ai-login.mjs` builds the engine image with the
  pinned CLIs and starts and cancels their real logins in a throwaway
  container, database, and AI home, without signing in (see
  [ai-engines.md](ai-engines.md#real-sign-in-start-check-script)). It
  needs Docker and network, so `pnpm quality` does not run it; a passing
  `pnpm quality` says nothing about the real CLIs.
- **CI.** [`.github/workflows/quality.yml`](../.github/workflows/quality.yml)
  runs `pnpm quality` on `ubuntu-24.04` for pushes to `main`, pull requests,
  and manual runs, with read-only `contents` permission and a 60-minute
  limit. Before it, the workflow installs the Tauri system packages above
  with `apt-get`, the web dependencies, and the Playwright Chromium
  headless shell. It uses the PostgreSQL binaries preinstalled on the
  runner image, so the major version may differ from the Compose stack.
  The workflow has not run on GitHub because nothing has been pushed.

Individual gates for one area can be run with the commands in the table.
The design-system lint and its rule tests also run on their own:

```sh
pnpm lint:design
pnpm test:design
```

### Design-system lint (proposed)

Defined in [ADR 0013](adr/0013-design-system.md), which the project owner
has not accepted as a whole yet. The web UI has an ESLint-based
design-system gate, implemented in M1. A violation fails lint, and therefore
fails the quality gate and CI.

The plugin and the rules were decided by the assistant on the owner's
explicit delegation (owner-delegated, 2026-12-19):

- **Plugin:** `eslint-plugin-better-tailwindcss` with its `recommended-error`
  config and `entryPoint` set to the token CSS file, plus ESLint core
  `no-restricted-syntax` and `no-restricted-imports` and small local rules.
  `eslint-plugin-tailwindcss` is not used.
- **Enforced categories:** spacing on a 4px grid with a fixed step list;
  typography (Geist, fixed sizes and weights, token line height and letter
  spacing); radius; semantic colors only, with the default palette removed
  and no raw color values in TSX; border width and shadows; sizes and icon
  sizes; named z-index layers; default breakpoints only; motion tokens; dark
  mode by token swap with no `dark:` color overrides in feature code; no
  arbitrary values, no `!` modifier, classes only through `cn()`/`cva`, and
  canonical order; no raw form or dialog elements and no primitive imports
  outside `ui/`; no inline `style` outside a documented allowlist.
- **Rule tests:** every rule has a rule test that proves it fails on a bad
  sample; they run in `pnpm test:design` and in gate 11.
- **Disables:** an `eslint-disable` of a design rule needs a description, no
  blanket file-level disables are allowed, and the gate counts the
  disables.
- **M1 defaults** ([ADR 0014](adr/0014-m1-workspace-and-tooling.md)):
  stylelint is not used, and the inline `style` allowlist is empty.

Enforcement details and what is still unverified are listed in
[ADR 0013](adr/0013-design-system.md#m1-implementation-status).

## Test principles

- A bug fix comes with a test that reproduces the bug.
- Tests are deterministic: time, randomness, and external services are
  injected or isolated.
- Integration tests that need a database use a real, isolated PostgreSQL
  instance, not a substitute ([ADR 0004](adr/0004-database.md)).
- Security behavior is tested explicitly: missing, expired, or revoked
  credentials, insufficient scopes, tampered input, and secrets leaking into
  logs or telemetry (see [security.md](security.md)). For M2 this means
  every bot's conversation visible to every paired device, a key that cannot
  manage other or revoked devices, approval by a different active device,
  first-decision-wins races, and the risk classifier's allow and gate
  table, including bypass attempts. For M3 it means pending nodes, scope
  grants and withdrawals, revoked nodes and devices, scope intersection on
  both sides, root escapes in file paths, shell timeouts and output
  bounds, and malformed or oversized node frames. For M4 it means device
  listing and revocation by devices only, the static file boundary of the
  web UI, keys kept out of URLs, logs, and the page, the stored key's
  storage choice and failure handling, the native shell's origin and
  command checks, and pairing, revocation, and persistence in the
  end-to-end demo. For M5 it means channel text that never becomes a
  command, approval, or AI input, messages from other rooms and bots
  dropped, deduplication and acknowledgement only after storage, a
  revoked sponsor, unknown or unconfigured platforms rejected, risky
  replies gated and bound to their room across restarts and room
  changes, provider URLs validated before credentials are sent, no
  telemetry before the first answer or after an opt-out, only allowlisted
  report fields, OLLO and telemetry routes refusing node and missing
  keys, and no credential in logs. For M6 it means no fake token,
  sign-in URL, device code, or helper credential in any table, event,
  or log line during login, chat, fallback, and channel tool flows; two
  accounts whose fake logins never mix; removal that leaves no profile
  directory; sign-in prompts only for the starting device; AI tool
  calls and channel posts gated by the classifier and approvals, bound
  to the turn and its room, and refused for stale turns; the channel
  helper refusing a missing, expired, or other bot's credential; cancel
  requests for stale turns refused; settings validation and unknown
  keys rejected; and the telemetry answer preserved by the settings
  migration. For the node onboarding of M6 it means the default state
  path with its permission checks and pairing without the state variable
  in the end-to-end demo.
- Tests never use real accounts, real customer data, or production services.
- No test without an assertion, and no test that merely mirrors the
  implementation.

## Reporting rule

- Report only checks that were actually executed, with the command, the
  revision or change scope, and the result.
- State clearly what was skipped, not verified, or not implemented.
- A command written in this document is not evidence that it passes, or that
  it exists.
- For docs-only changes, verify links, status values, consistency, and the
  diff; no code gates are needed.
- The runner and CI cover the M1 skeleton, the M2 engine core, the M3
  node against mocks, and the M4 web client in headless Chromium against
  a local engine, node, and mock VNC server, the M5 services against
  loopback mocks, and the M6 AI engine against fake CLIs. Real Codex and
  Claude Code CLIs and vendor logins, a real desktop, VNC server, or Cua
  Driver, Windows and macOS node runs, other browsers, running the native
  shell, and any real Slack, Discord, Telegram, OLLO, or telemetry
  endpoint are not covered. Starting
  the Compose stack (with or without egress), building the engine image
  with the AI CLIs, building or booting
  the VM image, and bundling the native shell are not gates;
  `docker compose ... config` validation and any local run are reported
  separately (see [security.md](security.md#implementation-boundaries)).
