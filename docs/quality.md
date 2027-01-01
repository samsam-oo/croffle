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

## App RPC coordinated 1.0.3 cutover

The owner directed the coordinated engine/web/native **1.0.3** switch on
**2026-12-31**, with **no 1.0.2 compatibility, paired REST or `/ws` fallback**.
The [active inventory](rpc.md) and proposed
[ADR 0376](adr/0376-coordinated-app-rpc-cutover.md) define this implementation
slice. [0375](adr/0375-typed-rpc-and-rest-retirement.md) is phase 1 history,
not evidence that the combined switch passes. No checks were run for this
documentation update. The coordinator runs checks after all owned changes
join; do not run concurrent gates while agents edit.

Focused commands for the coordinator (requirements, **not executed results**):

```sh
# Work in a fixed worktree and reuse its default target/ directory, with
# incremental compilation on: no CARGO_TARGET_DIR, no new target directories.
flock /tmp/croffle-cargo.lock cargo test -p croffle-proto --locked rpc
# DATABASE_URL must select an isolated local test database/cluster.
flock /tmp/croffle-cargo.lock cargo test -p croffle-engine --test server --locked rpc::
pnpm --dir web run codegen
pnpm --dir web exec vitest run src/features/connection/rpc.test.ts
```

Also select the affected codec/domain, log, media, OAuth, native,
web-adapter and integration callers' cases; transport tests alone do not
prove every method migrated. Generate TypeScript into ignored
`web/src/generated/`, never commit another hand-maintained wire model.
Rust database cases without the isolated `DATABASE_URL` are not evidence
of database behavior. Keep the shared standard and existing assertions'
security intent; no fake HTTP responses or hidden REST router in test
helpers. Old URL-keyed fixtures may exist in test/preview-only adapters,
but must not intercept unmocked RPC tests or production errors.

Required edge and consumer-visible regression coverage:

- Both `/rpc` and `/rpc/media`: ingress/trusted-proxy, origin, no query,
  required subprotocol, binary/canonical/frame-size rejection,
  authentication deadline, node-key refusal, workspace isolation, account
  suspension, revocation and no values in logs/errors.
- Strict increasing/matching IDs, interleaving, zero/out-of-range deadlines,
  original-total deadlines for safe retries, best-effort cancel, stale
  sockets/late replies, 16-call and six-partial-upload limits. Saturated
  retained-invoke/reply byte budgets must fail closed without replay.
  Slow/disconnected consumers must not create unbounded producers or retain
  resources indefinitely. Internal writer acknowledgements are not a
  client-credit protocol for replies.
- Exact signed/unsigned 64-bit round trips, null/false/zero, field order,
  duplicate/invalid/missing values, nonfinite real values, depth/size
  limits, truncated/canonical protobuf and encoded versus domain limits.
  Domain statuses, structured refusal details and conditional 304/etag
  behavior must reach web/native callers unchanged.
- Invoke input at 49,152 bytes, just above it and multi-chunk boundaries;
  declared-size mismatch, unsolicited chunks, wrong/duplicate offsets,
  cancellation during assembly and domain completion. Reply reassembly
  must reject inconsistent repeated metadata, wrong sizes/offsets and
  truncated data, including empty replies and raw images.
- Recent snapshot with pending approvals versus full replay from 0,
  future-cursor conflict, hidden-event filtering/checkpoints, reconnect
  without lost/duplicate applied events, subscription cancel/revocation.
  `Ready` capabilities/device ID, `SendChat`, `Decide` and notification
  receipts retain behavior. No automatic action/invoke replay and no
  redundant always-on second log. Resource invalidations contain only
  scoped read-side method IDs; reconnect refreshes watched resources even
  if a live invalidation was missed.
- An outage longer than one catch-up, an engine that accepts and never
  answers, a protocol mismatch, a clock that moved on while timers slept and a
  phone app back from the background must each end connected, without a user
  action ([ADR 0410](adr/0410-a-connection-that-always-comes-back.md),
  proposed). With a real engine, stop it for 45 seconds under an open page.
- Read marks remain monotone/idempotent with future-position conflict,
  chat/room validation and cross-device unread updates. There is no
  retired REST clamping assertion to preserve.
- Existing file upload signature/UTF-8/original-extracted boundaries,
  permits, disconnect cleanup and durable device-token lost-reply
  deduplication; changed inputs conflict, receipts survive consumption or
  expiry and cascade on revoke. Receipt lifetime growth is still a review
  item. File/image visibility, exact byte reconstruction, inert downloads,
  native restrictions and key/engine-switch teardown remain.
- Native linked-node/bot/device/scopes and MCP start/approval/completion
  use real RPC. Retain expected-grant comparisons, native local-node
  consent/navigation/IPC checks and callback port/cookie/state/device
  binding. Browser OAuth HttpOnly proof stays upgrade-bound and invisible
  to JavaScript; test missing/mismatched/expired flow binding and
  reconnect. Vault rejects public plaintext clients using admitted
  address, not caller-supplied forwarded fields.
- Bot-wait snapshots and full reply pages traverse real RPC for the exact
  source/report visibility and UTF-8 offsets; reading never reruns work.
  Carry `context_compacted` through ordered replay. Cover chosen-bot
  skills, archive opt-in message snippets, security alerts and auto-organize
  through their actual UI/domain methods, with no new visual design.
- Accepted [0387](adr/0387-live-mcp-logins-follow-permission.md): a granted
  fresh unambiguous exact-HTTPS-origin live 1Password/Dashlane Login
  creates no approval solely for being live when MCP tools is not Manual.
  Manual/effective Ask still prompts once; saved defaults, exact origin,
  freshness, lock/grant/revocation and raw/joined/transformed masking stay.
  No command-consent UI is part of this change.
- Explicit raw HTTP requests must demonstrate absence of paired REST,
  `/ws` and old media routes, not be silently remapped by fixtures.
  Malformed or obsolete HTTP-only assertions must exercise actual route
  absence/handshake/codec behavior rather than invented status values.
  Retained pairing, versions, health, peer exchanges, external OAuth/MCP,
  webhooks, checked documents/assets and `/node` retain their checks.
  Confirm the development proxy supports `/rpc` and `/rpc/media`.

These requirements are not passing evidence. Local checks cannot establish
installed macOS/Windows/iOS/Android upgrade success, real OS behavior,
real providers/MCP/AI/push, public/proxy deployments or adverse networks.
Record actual commands/results and unverified environments separately;
earlier phase 1 evidence does not verify this coordinated switch.

## Which checks a change needs

Accepted ([ADR 0388](adr/0388-run-only-the-checks-a-change-needs.md),
owner decision 2026-12-31; the examples are drafted):

- **During development**, a change runs only the checks it needs: the type
  check of what it touches (`cargo check`, `pnpm --dir web run typecheck`),
  format and lint where its files changed, and the tests that exercise the
  changed behavior, for example one engine test binary
  (`cargo test -p croffle-engine --test chats`), one crate's unit tests
  (`cargo test -p croffle-engine-ai`; the engine is
  [several crates](adr/0396-build-the-engine-from-several-crates.md)), or
  the web tests of the changed module. Run each with the commands in the
  [gate table](#gate-commands).
- **Shared code** includes its dependents. A database migration runs every
  engine test binary (`cargo test -p 'croffle-engine*'`), since each test
  starts from a template built from all migrations. A protobuf or wire type
  change runs both sides: `cargo test -p croffle-proto`, the engine and node
  tests that use the changed messages, and the web type check and wire
  tests.
- **When deploying**, the full suite runs: `pnpm quality` and the full
  `cargo test`. CI is unchanged and still runs `pnpm quality` (see **CI**
  below).
- Docs-only changes need no code gates (see [Reporting rule](#reporting-rule)).

Nothing here relaxes a gate: no check is faked, skipped, or suppressed, and
only checks that actually ran are reported.

**Build directory.** Development builds use the default `target/` of a
worktree that is kept and reused for the next branch, so that Cargo finds its
earlier builds and incremental state. Do not point `CARGO_TARGET_DIR` at a
directory shared between worktrees, create a new target directory per change,
or set `CARGO_INCREMENTAL=0`. Only the release build of the runner (gate 12)
turns incremental compilation off.

## Gate commands

The runner runs every gate from the repository root. Run it when deploying
(see [Which checks a change needs](#which-checks-a-change-needs)):

```sh
pnpm quality    # runs bash scripts/quality.sh
```

Requirements: Rust 1.99.1 with `rustfmt` and `clippy`,
[cargo-nextest](https://nexte.st/docs/installation/pre-built-binaries/)
0.9.155 (the version CI installs), Node 24, pnpm
12.14.0, and PostgreSQL 18 or later server binaries (`initdb`, `pg_ctl`,
`createdb`); the runner refuses older ones
([ADR 0394](adr/0394-test-on-the-deployed-postgresql-version.md), proposed).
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
  gate 14). The runner installs nothing itself.

The runner stops at the first failing gate with a non-zero exit code and
prints a summary of the gates that passed. Gates, in order:

| # | Gate | Command |
|---|---|---|
| 1 | Dependencies (frozen lockfile) | `pnpm install --frozen-lockfile` |
| 2 | Format check, Rust | `cargo fmt --all --check` |
| 3 | Format check, web (Prettier) | `pnpm --dir web run format:check` |
| 4 | Format check, protobuf | `pnpm --dir web exec buf format --diff --exit-code ../proto` |
| 5 | Lint and type check, Rust (Clippy, warnings are errors) | `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| 6 | Lint, protobuf | `pnpm --dir web exec buf lint ../proto` |
| 7 | Lint, web, including the design-system gate | `pnpm --dir web run lint` |
| 8 | Type check, web | `pnpm --dir web run typecheck` |
| 9 | Tests, Rust (unit, PostgreSQL integration, WebSocket, AI runs against fake Codex and Claude Code CLIs (with ordered account and model steps across providers, each step's effort and Fast mode, per-message model, effort, and Fast mode overrides on the first step, model lists read from the fake CLIs, and bots without a chosen account), AI accounts, login, the first-sign-in switch, renaming, settings and the migrations from Echo and to steps, tool calls, and the channel helper, the secret guard, wire interop, node link and screen relay, the AI's screenshots for the open chat, images in chat in both directions, node program, device routes and web UI serving, native shell origin and command checks, channel adapters, intake, settings, agent channel tools, and room binding, notification delivery, telemetry, all against loopback mocks) | `cargo nextest run --workspace --locked --no-fail-fast`, then `cargo test --workspace --locked --doc` |
| 10 | Tests, web (Vitest for the app, connection, storage, chat with streamed AI replies, Stop, tool calls, and channel messages left out, sent messages before and after the engine confirms them, following a reply, which entries an event renders, phone pane slides and dialog exits, AI settings with the ordered steps (account, model, effort, and Fast mode in compact cards, offered from synthetic per-account model lists, and the "Choose an account" step), the button to Settings while no account is signed in, "Select model" and its dialog while none answers the bot, the account and model of a new bot, the sign-in dialog, and the per-chat account and model picker (accounts, then that account's models, pinning the account) and effort and Fast mode choices from the model lists, the Settings window (pages, search, phone layout, and saving each change as it is made), telemetry, notification opt-in, previews and permission handling, adding a node, the Nodes page (approval, scopes, withdraw, and revoke) with its badge for waiting nodes, the narrow panes ("Back to chats"), and the floating screen (a computer or a browser, chosen with its switch, opened by hand or by a live `ai_screen` event, never by a replayed one, and closed with its chat), the AI's screenshots at their tool calls and approvals, attaching, sending, and showing images in chat, and overlapping tool steps with outcomes in any order, across a page border, and beside older logs, background command labels, notes and approval, and bot work resumed after a restart, plus design rule tests) | `pnpm --dir web run test` |
| 11 | Tests, image scripts, CLI installer and engine upgrades (offline) | `bash image/tests/run.sh`, `sh deploy/test-install-cli.sh`, then `bash deploy/test-upgrade-engine.sh` |
| 12 | Build, Rust release | `CARGO_INCREMENTAL=0 cargo build --workspace --release --locked` |
| 13 | Build, web | `pnpm --dir web run build` |
| 14 | End-to-end app demo (release engine and node, Chromium, mock VNC) | `CROFFLE_E2E_PART=<part> node web/e2e/demo.mjs` for every part (with the environment below) |

- **Codegen.** `cargo build`/`test` generate the Rust protobuf types; the web
  `dev`, `build`, `typecheck`, `test`, and `lint` scripts first generate the
  TypeScript types into `web/src/generated/` (not tracked) with the local
  Buf CLI.
- **Rust lints.** Workspace lints forbid `unsafe_code` and deny
  `clippy::unwrap_used`, `dbg_macro`, `todo`, and `unimplemented`, in tests
  too.
- **Rust type check.** Gate 5 is also the type check: Clippy runs the same
  compiler front end as `cargo check` with the same flags, so a separate
  `cargo check` gate would repeat it
  ([ADR 0389](adr/0389-clippy-is-the-rust-type-check-gate.md)). During
  development `cargo check` stays a valid check.
- **Test database.** For gate 9 only, the runner creates a throwaway cluster
  in a fresh private directory (`mktemp -d`, mode 0700) with `initdb`, no TCP
  listener (`listen_addresses=''`), a Unix socket in that directory, trust
  authentication, `fsync` off, and `max_locks_per_transaction` at 1024, then
  sets `DATABASE_URL` to
  `postgres://croffle@localhost:5432/croffle_test?host=<tmp>/socket`. The
  lock setting is for tests that migrate an empty database side by side:
  migration 0190 alone holds about 3000 locks, and with PostgreSQL's default
  of 64 several at once fail with SQLSTATE 53200. Set it in a cluster you
  keep for your own runs too. The
  cluster is stopped and deleted on exit; if it cannot be stopped, the
  directory is kept and the run fails. The first engine test that needs a
  migrated database applies all migrations to a template,
  `croffle_test_template_<hash of the migrations>`
  (`engine/crates/core/src/test_database.rs`), and each test copies it into a database
  of its own. In a cluster you keep for your own runs, the templates stay
  for the next run. After migrations change, the old ones can be dropped.
- **Engine integration tests.** Four test binaries, so that a change to one
  area compiles that one only
  ([ADR 0371](adr/0371-four-engine-test-binaries.md)): `ai` (AI accounts,
  turns, documents, schedules), `chats` (accounts, chats, friends, linked
  rooms), `server` (the executable, HTTP, settings, nodes, notifications,
  connections) and `tools` (what a bot's tool calls do). Each is a directory
  in `engine/tests/` with a file per subject; one alone runs with
  `cargo test -p croffle-engine --test ai`.
  - What more than one of them uses goes in `engine/tests/support/`. It is
    compiled into all four, so it holds no tests. It is declared `pub mod`:
    a helper that one binary leaves out is then no dead code and needs no
    `allow`, but the compiler does not report one that all leave out either.
  - `cargo test` runs the binaries one after another, each in one process.
    The runner's `cargo nextest run` gives every test a process of its own
    and runs tests of all binaries side by side, as many as there are CPUs
    (proposed [ADR 0407](adr/0407-run-the-rust-tests-with-nextest.md)). So a
    test must not rely on a `static` to keep others away from something
    outside its process, and a test binary without the standard harness
    (`harness = false`) must answer `--list`. The first process that
    needs the template above builds it under a lock. Database and directory
    names are unique to a process and test, and the system picks each port.
  - Tests that need a migrated database copy the template. Tests of
    migrations, upgrades and engine startup begin with an empty database and
    still apply the migrations. WebSocket tests run a real server on loopback.
    Node link, screen relay, and browser tests (`nodes.rs`, `viewer.rs`,
    `browser_viewer.rs`, `browser_tools.rs`) use mock nodes on loopback and,
    for the default browser, a mock service on a temporary Unix socket.
- **Mentions and multiline answers** (proposed
  [ADR 0377](adr/0377-mentions-anywhere-and-multiline-answers.md)). Focused
  regressions should cover:
  - Private one-to-one references at the start, middle and end: only the
    chat's own bot starts, its model override remains, and original names,
    ID mentions and picker aliases remain meaningful to its AI as data.
    Another bot gets no turn or transcript. Keep historical guest history
    readable.
  - Private-group prose after Korean text, longest exact case-sensitive
    names, duplicate names and `@#ID`, `@all`, Unicode whitespace and the
    documented punctuation boundaries. Don't match a prefix in an email
    domain. Retain full prose, ignore unknown inline names and reject
    unknown leading names before storing.
  - Typed actions use only leading addressing. Inline mentions cannot
    change command arguments or recipients; inline prose containing a slash
    never becomes an action. AI follow-up mentions stay leading-only and
    retain the one-wave guards.
  - Shared and friends composers support any position only where mentions
    already apply. Keep explicit API recipients authoritative, every access
    check, legacy single-recipient limits, multi-bot Ask narrowing, literal
    one-to-one Ask mentions and legacy `@all`, and explicit delegation.
    After a departure, a former multi-bot Ask keeps mention routing; an
    unknown or departed inline-only recipient must not fall back to all bots.
  - Picker and highlighting at each caret position, including Korean IME
    composition and existing suffix text. Selecting a mention preserves
    both sides and inserts a separator before following prose when needed;
    IME confirmation neither selects a bot nor sends.
  - Text, textarea and free "other" answers preserve multiple lines and
    grow using existing styling in every in-app question-card presentation,
    including Inbox. Physical and virtual Enter and Shift+Enter add newlines
    without submitting or resolving the card; composition confirmation never
    submits. Only explicit activation of the send arrow submits the exact
    multiline value. Keep OS notification quick replies unchanged. Check
    submitted values and defaults at each existing length limit, Unicode
    characters, forbidden controls and credentials. A refused answer leaves
    the card open; limits don't widen and answers never execute.
  - New chat before its first send follows approved draft 08: adding lines
    keeps the title and first text line in place, grows the field downward
    and moves the send button down; on a phone the composer is at the bottom
    and grows upward, and the first send moves neither its bottom edge nor the
    model row (0442). Cover desktop (384px text-field maximum),
    mobile (352px maximum), short windows, the reduced visible viewport above
    a keyboard, attachments and model controls. Where space is short, only
    the text scrolls earlier and the send controls remain reachable. After
    the first send, retain the existing conversation composer growth and
    message-history scrolling. These checks do not cover unapproved
    Spotlight, reply-waiting/full-reply views or a compact divider.

- **Bot work tests.** `handoffs.rs` and `delegation.rs`, nested in
  `schedules.rs`, run delegation against the fake CLIs. `delegation.rs`
  cuts turns by dropping their engine and running startup recovery, and
  covers one more start, three levels of reports, cancellation, and bot
  deletion. `bots_tools.rs` covers depth, ancestors, and the job limit under
  concurrent delegation.
- **Background command tests.** Unit tests in the node's
  `ops::shell::background` and `mcp`, `node/tests/client.rs`, and the engine
  integration modules `job_tools` (mock nodes, the `job_state` events and
  `/api/jobs`) and `jobs` (the automatic
  turn). The integration modules need `DATABASE_URL`.
- **Parallel call tests.** `ai/parallel.rs` covers calls sent together by
  both fake CLIs against mock nodes that answer only when told: overlapping
  reads, a write between reads, writes on two nodes, more reads than a node
  takes, an approval beside a read, Stop, and calls that fail together, with the
  `call_id` of the outcomes. It also covers one command that keeps failing
  the same way in a watched and in a scheduled turn.
- **M6 AI tests.** `ai.rs` runs the engine against fake `codex` and
  `claude` executables (`fakes.rs`) in temporary directories that speak
  the app-server and stream-json formats of the pinned versions:
  streaming, resume, fallback across two accounts with different fake
  tokens (including a simulated rate limit), ordered steps across both
  providers with the same account repeated under another model (each
  step's model, effort, and Fast mode reaching its CLI, a chat's
  override of model, effort, or Fast mode changing only the first step,
  and no further step after text or a tool call), idle
  timeout, cancellation, tool calls, calls that wait for their pace beside
  text and Stop, failures in a row that go on, and replies ended for an
  endless loop, web searches included, after a chance to answer
  ([ADR 0397](adr/0397-tool-calls-wait-instead-of-being-refused.md));
  since
  [ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md) also
  `POST /api/ai/models` against fake model lists (Codex `model/list`
  pages, Claude Code `initialize` models with a default entry): lists
  per account, the cache, no thread or turn, `409` for a signed-out,
  unchecked, or missing profile, `503` for a CLI without an answer,
  `400` for bad IDs, and the sanitizing (hidden or bad IDs skipped, bad
  labels replaced by the ID, bad or repeated efforts dropped, one
  default); Fast mode saved only when reported, a stored one kept
  without asking again, and run only while reported (else at standard
  speed, without failover); a bot with only the unbound Auto step
  answering nothing and never reaching a signed-in account, also when a
  message names that account; since
  [ADR 0040](adr/0040-account-and-model-for-this-chat.md) a message
  pinned to an account (`ChatModel.account_id`) running on that account
  alone with exactly the model, effort, and Fast mode it names, without
  a fallback even when limited, and failing `unauthorized` without any
  run for an account of another provider, signed out, unknown, or
  removed, with nothing saved; and efforts
  checked by shape in overrides and on the socket. `ai_login.rs` covers the login
  phases and status probes (since M7 also the pinned Claude Code prompt
  form, cancel
  erasing a fresh profile and a retry, an existing login never erased,
  a finished login winning over cancel, and a wrong code),
  `ai_connect.rs` the M7 first-sign-in switch of `ai.default` (explicit
  choices kept, choices saved during a sign-in winning, failed and
  cancelled sign-ins keeping the chance, a status check using it up, an
  upgraded engine, a bot saved as not connected never switched, a bot
  without a provider listing the unbound step) and
  renaming, `ai_data.rs` the account, settings, and removal routes
  (including that removal deletes the profile directory) and the
  ordered steps: a bot created with an account and model keeping them, or
  not created at all when they are refused
  ([ADR 0092](adr/0092-default-model-in-settings-and-for-a-new-bot.md),
  proposed), a default set from a chat put before the saved steps and
  answered with the whole order, and refused for an order changed meanwhile,
  a bot something already answers, or an account not signed in
  ([ADR 0147](adr/0147-one-model-list-and-a-guarded-default.md),
  proposed), the unbound Auto step listed, saved, and allowed only
  alone without model, effort, Fast mode, or account, `[]` refused,
  removal storing the unbound step with its `settings_changed`, efforts
  checked by shape, the Fast mode write checks against fake model lists,
  the longest order (512 steps with 96-byte models and 32-byte
  efforts) within the 128 KiB body limit, an inherited default as
  one automatic step expanded oldest first, explicit steps across
  providers in exact order, the same account with two models, 512 steps
  saved and 513 refused, every invalid step refused with nothing stored
  or announced (provider mismatch, unknown account, an identical repeat,
  an automatic step not alone, a bad or secret-shaped model in a later
  step, the old `{provider, model, accounts}` body), and removal
  dropping only that account's steps and never widening an emptied
  list, `ai_tools.rs` the tool gate and approvals, `settings.rs` and
  `channel_settings.rs` the settings registry and its migrations
  (migration `0019`: a stored `[]` becoming the unbound step with
  writer and time kept and no event, earlier upgrades ending there, the
  largest stored order with 32-byte efforts and Fast mode, and a
  credential-shaped effort refused; migration `0018` from `0017`: models kept only on the old provider's
  accounts, an empty order becoming one automatic step, removed accounts
  dropped, writer, time, default, and first sign-in kept without
  events, and more than 512 accounts failing the upgrade unchanged),
  `http.rs` the body limit of `POST /api/ai/settings` and
  `POST /api/ai/models` admitting only active devices, and the
  channel helper and agent channel tools run through a real turn. A
  leak check fails if a
  fake token, sign-in URL, device code, or helper credential appears in
  any table, event, or captured log line. No test calls a real Codex or
  Claude Code CLI, logs in, uses real credentials, or needs network.
- **Connected app tests.** `connect.rs` covers sign-in, consent, tokens,
  the separation of connections, the tools with their permissions, and what
  `search_knowledge` finds and leaves out. `connect/ask.rs` sends `ask`
  through the real `/mcp` route to the fake Claude Code CLI in its chat
  mode, so that an app's message and the same message typed in croffle are
  compared as one kind of turn: context, tools, and guidance with
  `questions:ask` alone, one lasting chat per connection, waiting in line,
  a client that hangs up, long and failed replies, fallback, Stop,
  approvals and typed commands against a mock node, access ending while a
  reply runs or waits, and the consent (`enable_chat`)
  ([ADR 0098](adr/0098-connected-apps-chat-with-the-bot.md), proposed).
  `connect_upgrade.rs` applies migrations `0056` and `0058` to connections
  from before: which permissions, open sign-ins, and codes go, and that
  everything else stays. It also applies `0068`: published notes become
  documents, the tables of the profiles and notes go, and everything else
  stays
  ([ADR 0119](adr/0119-no-separate-profile-or-notes-for-connected-apps.md),
  proposed). No test uses a real AI app or a real model, so
  none shows how a model reacts to an app's text.
- **M5 service tests.** The Slack, Discord, and Telegram adapters are
  tested in their modules against loopback HTTP and WebSocket servers
  that imitate Socket Mode, the Gateway, and the Bot API, with test
  sinks; `channels.rs` covers persistent intake, deduplication, replay,
  sponsor checks, and dispatch (since M6 only from the agent's tool
  path; `/say` and `/react` typed by a user are plain chat),
  `agent_channel.rs` the agent's channel tools and the `croffle channel`
  helper through a real AI turn (the turn's `croffle` must be the
  channel-only `croffle-channel`, never the standalone CLI), risk
  approval, and the room bound to an
  approval across a reconfiguration, and `telemetry.rs` the preference and
  reports against a mock
  collector, including no report before the answer or after an opt-out.
  Tests use fabricated tokens that do not match real token formats of
  secret scanners, need no network or CA store, and never reach a real
  provider or collector.
- **Notification tests** (proposed
  [ADR 0107](adr/0107-phone-notifications-without-an-account.md),
  [ADR 0121](adr/0121-send-tokens-that-carry-the-phones-address.md),
  [ADR 0127](adr/0127-notifications-on-mac-iphone-and-web.md),
  [ADR 0130](adr/0130-notification-previews-and-opening-the-chat.md),
  [ADR 0131](adr/0131-automatic-notification-previews.md),
  [ADR 0139](adr/0139-notification-quick-actions.md),
  [ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md) and
  [ADR 0308](adr/0308-hold-phone-alerts-while-using-a-computer.md)).
  Use loopback
  and synthetic credentials for the paired routes, sealed registrations,
  token upgrade, eligibility, receipts and retries. A receipt suppresses
  gateway push (APNs or FCM), not Web Push. Check browser permission and denial handling
  without prompting a real user; HTTP, including localhost, must never ask.
  Live alerts exclude initial history and reconnect replay.
  - Check that both title and body are included for new and existing
    pairings, even after upgrading a device that hid previews, without
    enabling delivery on a device that was off. Check that the read-only
    binding survives the upgrade. Cover direct, group, scheduled, image-only
    and question text, Markdown, hidden characters and the 120-scalar limit.
    Of a reply split by steps or a steering message, alerts, Inbox and the
    chat list show the same last message
    ([ADR 0309](adr/0309-previews-show-the-last-message.md), proposed).
    Check that a local alert, HTTP notice and Web Push click can open the
    right chat, never a supplied URL or a chat from a stale pairing.
  - For quick actions, check that `scheduled` and `question` appear only
    where they apply, with the exact request ID and mode, and not for
    several questions, a description, reason, recommendation, default or
    screen, more than 5 options, or a card title and question that do not fit
    or are withheld. Check a reply, a text answer, “No” (`false`) and a
    choice; a changed pairing or engine before sending; a closed or different
    question in the same chat, which must not become a message; a `/`
    command, which is refused; and a failed send, which must show an error
    without the text and not repeat. Check that a newer notice is not closed
    by an earlier send, that a title keeps “ · ” in a name, that the Web Push
    worker only opens or closes, also without support for actions, and that
    Mac responses are taken once each, in order, and never from a page event
    or URL.
  - For approvals ([ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
    proposed), check an alert for a pending one from a chat, `/manage` and a
    channel, and none for one already decided or ended, for an action on
    Auto, on replay, or on a device that is off. Check that neither the
    action nor, for a channel, the real session number is in it, that it has
    no `question` and no reply, approve or deny, and that session `0` opens
    "Channel approvals" only for a matching pairing.
  - For phone alerts on hold ([ADR 0308](adr/0308-hold-phone-alerts-while-using-a-computer.md),
    proposed), check that one waits while a computer is in use and goes out
    once it is idle, also after an engine restart. Two replies in a chat
    become one alert with the newest; two approvals stay two. Input in the
    chat after the event cancels it; earlier input or a read mark alone does
    not. One settled during the wait is not sent. A computer with the
    category off or the chat muted holds nothing. A lost connection releases
    only after the settle time. More than 64 holds lose nothing and don't
    delay other devices. Move times in the database instead of waiting.
    With real devices, check the Mac and Windows apps while working in
    another program, and a browser tab left open.
  - For the test notification ([ADR 0393](adr/0393-send-a-real-test-notification.md),
    proposed), check that only the calling device gets one, also with a
    category off, Inbox open and a computer in use, and that withheld alerts
    stay. Check each result, one try only, the interval per device, and that
    the send outlives a lost connection but not a revoked device. In the page
    check every result on a phone, Mac, Windows, HTTPS browser and tab, and
    that an engine without the method is not called. The browser push services
    are never contacted, so check their answers in the engine's unit tests.
    With real devices, leave the phone app after pressing the button, and check
    the result after coming back.
  - For an open phone app ([ADR 0411](adr/0411-alerts-in-an-open-phone-app.md),
    proposed), check that alerts of other chats and of Inbox show in the page,
    with and without focus, none for the chat on screen or while hidden, and that
    a reply after the last connection closed is pushed without waiting for the
    view to expire. A computer's view must survive a reload.
  - Check the Apple envelope with its preview, generic fallback for older
    payloads without text and keyless registrations, and that no key,
    plaintext excerpt, name or destination
    reaches the gateway. A wrong key, changed kind or ID and corrupt
    ciphertext must not yield text or a destination. Native registration,
    renewal and revocation tests use a stand-in. On a Mac with Xcode,
    run `bash notification-service/test.sh` from `native/` for the Swift
    interoperability and tamper cases with the engine's shared test vector,
    and for the Mac's preview key file in a temporary folder. It needs no
    signing identity and no Keychain.
  - Linux gates do not build the Apple-only code, exercise system permission
    prompts or check signing. Test signed builds separately: inspect both
    profiles and the shared group (Keychain group on iPhone; on Mac the App
    Group, and no `keychain-access-groups` in either signature). Check
    [private IP HTTP previews](adr/0197-apple-previews-on-private-ips.md)
    on enable and reopen on both platforms, including release builds and
    different ports. Check generic fallback over link-local HTTP and,
    on iPhone, before first unlock. Tap alerts
    with the app running, after quitting and after changing servers. Do the same
    for “Reply”, a text answer and Yes / No on a Mac, and check that a
    generic alert has no reply field. Local
    tests cannot establish delivery through a browser push service, APNs
    or the separately operated gateway.
- **Node tests.** Unit tests in `node/src/` and integration tests in
  `node/tests/` (`cli.rs`, `client.rs`) run in gate 9. The `croffle-node`
  package builds `croffle`: check help and version, `croffle pair`
  and `croffle run`, and that `croffle channel` cannot act without
  a turn ([ADR 0189](adr/0189-one-cli-for-node-and-channel.md), proposed).
  Tests of the [background service](adr/0264-direct-node-commands-and-background-service.md)
  must use a cleared environment, a temporary `HOME` and stand-ins for
  `systemctl` and `loginctl`; elsewhere pair with `--no-daemon` or
  `CROFFLE_NODE_STATE`, so that no test installs a service on your computer.
  They don't show that a real systemd, launchd or Task Scheduler starts it.
  The tests use mock
  engines, a mock VNC server, and throwaway directories on loopback; the
  Computer Use tests run a fake `cua-driver` executable on Unix only. The
  built-in macOS screen's RFB server, pixel and Zlib encoder, and input
  mapping are compiled for tests on every host
  ([ADR 0051](adr/0051-built-in-screen-on-macos-nodes.md), proposed);
  its ScreenCaptureKit capture and `CGEvent` posting compile only on
  macOS, which needs Apple's Swift tools 5.9 or later and a macOS 14
  SDK, so the Linux runner and CI neither build nor run them. No
  test touches a real screen, VNC server, Cua Driver, or remote host. Both
  the engine and the node check the node wire format against the same
  byte fixtures, written separately into each side's tests.
- **Native shell.** `native/` is a Cargo workspace member, so gates 2, 5,
  9, and 12 format, lint and type-check, test (origin policy, command checks,
  which addresses `open_composio` takes,
  [ADR 0095](adr/0095-composio-pages-from-the-app-window.md), proposed,
  which links leave the app,
  [ADR 0293](adr/0293-links-that-open-from-the-app.md), proposed, and
  for choosing the server,
  [ADR 0114](adr/0114-choose-the-server-in-the-iphone-and-mac-app.md),
  proposed, the typed address, the check against loopback servers, the saved
  file, and which page is trusted when, and for pairing with that address,
  [ADR 0152](adr/0152-pair-with-the-server-address.md), proposed, which pairing
  links are taken and that only the origin is saved), and compile it for the host. On
  Linux that leaves out platform-specific code for macOS, iOS, and Windows, such as the
  commands for choosing the server and their time limit. No `pnpm quality`
  gate opens the setup page (`native/launcher/`), bundles it with the Tauri
  CLI, signs it, builds a mobile target, or starts it; a manual run of the
  release build on Linux under Xvfb with a throwaway Secret Service is
  recorded in [security.md](security.md#implementation-boundaries).
- **Pairing with the server address**
  ([ADR 0152](adr/0152-pair-with-the-server-address.md), proposed). Web tests
  cover the page's side against a stand-in for the app: a link redeemed once,
  consent when a key is stored, and the return to the app's setup.
  By hand on iPhone, Mac, and Windows, with a throwaway
  link that is never put into a report: pasting an ordinary device link pairs
  in one step; [first owner setup and member invitations](#shared-room-checks)
  open the same profile form on the engine's page without asking for the
  link again; the address
  alone opens a paired server, and otherwise asks for
  the full one on the same screen; a used link, "Disconnect", and a revoked
  device lead back there with the origin alone in the field; a second link for
  a paired server asks first, and declining keeps the pairing; and no token is
  left in the field or, after a restart, in the saved address.
- **Windows x64.** The separate [Windows desktop](#windows-desktop)
  workflow exercises the installed app. It does not replace the checks
  above with real engines or the desktop checks below.
- **Mac credential files and saved view settings**
  ([ADR 0150](adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md),
  proposed). The shell's tests run the Mac app's file store on Linux in
  temporary folders: an entry after a restart and after clearing, entries kept
  apart by service and origin, modes, links, an interrupted save, and two
  copies of the app. They also cover the three view settings per origin, refused
  values, and damaged or unreadable files. Web tests cover the page's side
  against a stand-in for the app. No gate runs either in a real app. By hand on
  a Mac: after an update from a build that used the Keychain, no Keychain prompt
  appears and the app asks for pairing; pairing, the node, and notifications
  hold through a restart; and so do the theme, Compact Mode, and the chat list's
  width, there and on Windows, also when changed right before quitting. The same
  by hand on an iPhone and an Android phone
  ([ADR 0297](adr/0297-light-dark-and-system-on-every-device.md), proposed),
  closing the app right after the change; there also System while the phone
  changes between light and dark, with the status bar and the iPhone's keyboard.
- **Desktop menu and linked node**
  ([ADR 0138](adr/0138-desktop-menu-and-linked-node.md), proposed). On Linux
  the shell's tests compile the icon, menu, and node manager, which
  the Linux app itself leaves out. They cover the menu of each state, who may
  call the node's commands, and setup, resuming, cancelling, and stopping
  against a stand-in engine, node, and credential store, also that a setup
  from before the choice of scopes keeps files only and that one with another
  folder needs a review before it uses the home folder, what the
  confirmation says
  ([ADR 0146](adr/0146-desktop-node-uses-the-home-folder-and-the-web-ui.md)),
  and that a node that was started starts again with a new run of the app and a
  stopped one does not
  ([ADR 0149](adr/0149-desktop-node-starts-again-with-the-app.md)).
  `node/tests/managed.rs` runs the real `croffle managed` against a mock
  engine: only the chosen scopes whatever is granted, unsafe folders, and its
  end with the app; the node's unit tests cover what file actions leave out in
  the home folder. Web tests cover the approval's preselection and, against
  a stand-in for the app, "This computer" in Settings → Connections → Nodes:
  setup, start, and stop, the review of a node with another folder,
  a declined confirmation, an unfinished setup, and a home folder or server that
  is not available. Engine tests cover the link and its tokens. No `pnpm quality` gate shows
  the bundled [review window](adr/0165-people-and-node-controls.md) or
  runs a tray, a real credential store, the Nodes page inside the desktop
  app, `native/scripts/stage-node.mjs` or a package. Check those by hand
  on a Mac and on Windows, with the *Done when* lists of the ADR and the
  [first-view review](#first-view-review), and Computer Use as under
  [Included Cua Driver](#included-cua-driver).
  Check that closing a review leaves access unchanged, that the engine
  page cannot answer it, and that dismissing the still-open notice grants
  nothing. On Mac, distinguish the local review from macOS privacy prompts.
  For [Apply changes](adr/0177-apply-desktop-node-access.md), check that:
  - A stopped node stays off even after reopening the app. Setup and home
    review still ask to start. An older app never offers "Apply changes".
  - With different local and server permissions, only their intersection
    is selected. Reordering bots is not an edit. Changing bots alone keeps
    both permission sets, the process, connection and ongoing work.
  - A server-only permission change may reconnect but keeps the process.
    The review of a local permission change warns before it restarts a
    running node.
  - Change the grant on another device during review. The stale edit must
    not overwrite it or launch a node. Check cancellation, Stop during
    review and an engine that rejects conditional writes as well.
- **Image tests (gate 11 since M4).** `bash image/tests/run.sh` tests the
  node installer, the VM seed builder, first-boot bundle verification,
  and the macOS bundle packager `image/package-macos.sh` (from a fake
  checkout with stand-ins for `cargo`, Apple's tools, and the Cua Driver
  archive;
  [ADR 0080](adr/0080-ready-to-run-mac-bundle-with-cua-driver.md),
  proposed) offline with fake artifacts, so it does not show that a
  bundle works on a Mac. `node/install-macos.sh` runs
  only on macOS and no gate runs it, its `codesign` checks, or a real
  Cua Driver archive; `docker`, `curl`, `wget`, and `xorriso` are
  replaced by stubs that fail the run if called. It needs no network. The
  image scripts have no format or lint gate.
  `sh deploy/test-install-cli.sh` then exercises installation, cache
  reuse, disabling a CLI and verification failures with fake downloads
  and GPG, running the real compatibility checks on shell fixtures.
  Dependencies include Python 3 for ZIP fixtures, `jq`, GNU coreutils
  and tar, `gzip`, and glibc `ldd`.
  This does not test vendor signatures, real binaries or Docker mounts.
  The image tests also build standalone node update assets with a fake
  toolchain and check checksums, notices and failure cleanup.
  `bash deploy/test-upgrade-engine.sh` exercises the checked engine
  switch and failure paths with an isolated Compose substitute. Neither
  test installs software, publishes a release or replaces a running service.
- **End-to-end demo (gate 14).** `web/e2e/demo.mjs` drives the built app
  in the Playwright Chromium headless shell against the release
  `croffle-engine` (with `croffle-channel` beside it), the standalone
  `croffle` for the node, and `web/dist`. It is split into independent
  parts, which `node web/e2e/demo.mjs --parts` lists; the runner runs them
  at the same time, at most one per core (at least two, or
  `CROFFLE_E2E_JOBS`), prints the output of each once it ends, and fails if
  any of them fails. Each part gets a
  fresh database `croffle_e2e_<part>` in the throwaway cluster and an empty
  environment (`env -i`) except `CROFFLE_E2E_PART`, `PATH`, `LANG`, a
  private `HOME` and `TMPDIR` under a fresh 0700 directory, `DATABASE_URL`,
  `PLAYWRIGHT_BROWSERS_PATH`, and, if set, `CROFFLE_E2E_SCREENSHOTS`. Every
  part but `setup` starts from an account made over the engine's RPC
  (`web/e2e/seed.mjs`) instead of repeating the steps `setup` and `ai`
  check. What follows describes the parts together. Each
  engine listens on a random loopback port without `CROFFLE_AI` (so its
  bot starts not connected) and with an empty private directory in the
  run directory as its whole `PATH`,
  and a mock VNC server (RFB 3.8, no
  authentication, one small raw frame) on another; every child process
  gets an empty `HOME` inside the run directory and no XDG or state
  variables. The demo pastes a node link from `croffle-engine pair node`
  into the device pairing form and checks that it is refused, pairs the
  first device by entering the owner's username and display name through
  that form, creates a bot for the chat checks, opens "Add node", checks
  its install and pair lines for every OS (no link, token, or origin in
  them), copies the
  one-time node link with the dialog's button, checks that an unpaired
  browser refuses it as a device link without spending it, pairs the
  node with it through `croffle pair --no-daemon` on stdin without
  `CROFFLE_NODE_STATE` (the state file lands on the default path, mode
  0600 in a 0700 directory), opens Settings → Connections → Nodes from the
  waiting node's badge, approves the node there in its "Review" dialog with every
  scope preselected, checks that before any sign-in the chat offers no
  account or model to pick, a message gets no reply but a failure naming
  Settings, and the output and exit status of a `/run printf` command
  still arrive, a chat longer than the window scrolled to its end moving
  only the message log (the page and the rail header stay
  in place), a risky `/run` on the unconfigured test bot running
  without an approval, then Settings → Bots → that bot →
  Access showing "Approval mode" Auto and "Manage Croffle" on,
  one category changed below it showing Custom, Auto setting all ten,
  and Manual setting all ten
  (kept after a reload), after which a risky `/run rm` is denied (file
  kept) and then approved (file removed), "Automatic learning" on that
  bot's page showing everything on with 10 steps and the hint that Manual
  "Skills" keeps new skills as drafts, a step count of 2 refused without a
  write, each change saved on its own and kept when Settings opens again,
  and "Learn skills" off hiding its two choices and keeping them, bots the
  chat list adds
  later showing "Approval mode" Custom, `/say` and `/react` typed by the user
  shown as plain chat that the fake Claude Code answers, the first-use
  usage report question answered with an opt-out and Settings showing
  that choice
  (the engine has no report endpoint), and Settings → General → Notifications
  offering in-page notices for the HTTP tab;
  Screen at 390 and 320 pixels: none in the chat list, "Screen" in the
  open chat's header, which has no AI switch, opening over the chat
  without leaving it or losing its draft and without sideways scrolling
  (checked with axe at 390), then "Back to chats" to the chat's row;
  the one desktop divider, "Resize bot list", with the chat taking all the
  room beside it, the width kept through a reload with
  `croffle.pane-widths` holding only `roster`, a `screen` width saved by
  an earlier version ignored, and the entry removed once reset;
  the Settings window: opening on General, pages (General, AI Accounts,
  Integrations, a bot, Nodes, Devices, Archived chats) checked with axe and for
  no sideways scrolling on the desktop, on the second device, and at 390
  and 320 pixels (page list first, "Back to settings" returning focus to
  the page's entry), the theme switched to Dark and back from
  Appearance, Ctrl+F or ⌘F focusing the search, Escape clearing the
  query without closing, and Enter on "Model order" opening a bot's page with
  "Account 1" focused, a fresh bot showing one "Primary" card
  "Account 1: Choose an account" with a disabled "Model 1" at "Auto",
  no effort, Fast mode, "Remove", or "Add model", the note "Choose an
  account to connect this bot.", and no settings write (screenshot
  `settings-bot-ai-unbound`); AI sign-in
  (M7): the empty "AI Accounts" page offering the one-tap sign-ins,
  "Add account" and "Add and sign in" reporting the
  missing CLI, and the dialog's "Close" removing that new account with
  no profile directory left; then the demo writes fake `codex` and
  `claude`
  programs (`web/e2e/fakes.mjs`, POSIX `sh`) into the engine's `PATH`
  directory, which answer the login and status commands with a
  fabricated link, code, and credential file, the model-list requests
  only (Claude Code `initialize` with a `default` entry, Codex
  `model/list` with one hidden model) with synthetic models
  (`e2e-steady`, `e2e-swift`, `e2e-plain`; `e2e-prime`, `e2e-base`, and
  the hidden `e2e-hidden`), and, for a signed-in fake
  `claude -p` only, one scripted offline turn that streams the message
  back (naming the model, effort, and Fast mode when the engine passed
  `--model`, `--effort`, or `--settings` with `"fastMode":true`) and never
  calls a tool; everything else exits 64, so no real model request is
  possible; the first run with an empty "Chats", the draft of a new
  chat, and the unused "General" hidden; the chat list
  (`web/e2e/explorer.mjs`) with the message field, Send, and the account
  and model choice still in view when a focused draft shrinks to a
  667 × 240 touch viewport, chats created only by a draft's first
  message, to one bot or to several, the same several, already chosen by
  "New chat" in their group chat, making
  another independent chat, a new bot created on a chosen account and
  model, titles and
  Organize, on a wide screen with New folder and Compact Mode (off without
  a choice) under "Chat list options" at the foot of the list, on a phone a
  button beside the title, confirmed by a second press, from the fake
  helper with an undo and the folders put first, rows that begin with the
  bot's name, or with the title and then the bots in a group, whose heading
  opens its participants with the lead marked, a hand-given name and a
  hand-moved chat not refiled, order, pins, and folders for
  chats of any bot by mouse, touch, and keyboard (Ctrl+X and Ctrl+V
  included), archiving with Undo and restoring from Settings → Other →
  Archived chats, and search; Settings → General → Helper model naming a
  chat on a chosen account and model and set back to Automatic; a color, a
  personality and a hat chosen in the bot's "Edit profile", shown in the chat
  header once saved, and taken off again (`web/e2e/look.mjs`,
  [ADR 0307](adr/0307-customize-a-bots-picture.md) and
  [ADR 0328](adr/0328-bots-show-how-they-feel.md), proposed); the
  button "Sign in to AI in Settings", in the pill of the chat header on a
  wide screen and under the message field on a phone
  ([ADR 0300](adr/0300-calm-floating-chat-layout.md), proposed), opening
  "AI Accounts", no AI provider named in the chat header, and no account or
  model to pick; a Codex
  sign-in there showing its device code and
  "Copy code", "Cancel sign-in" leaving no profile directory, and
  "Close" dropping the account; at a 390-pixel width the same way to
  Settings, a wrong Claude code ending in "Sign-in failed. Try again.", "Try
  again" with the right code, "Claude is connected" and "Done", no
  sign-in line in the chat afterwards, the account and
  model button in the same place naming that account on "Auto"
  with "Default" checked among its accounts and "Add account", and one
  Claude Code reply without a duplicate; the account and model popup
  hanging 6 px under the pill, at its right end, on a wide screen, and
  opening 4 px above its button, aligned with it, within the message
  form on a 390-pixel and a 320-pixel screen, never moving the
  message field, another account's models ("Models for <account>",
  exactly the fake CLI's models, the hidden one left out) previewed in
  the same place and left with "Back to accounts", Escape, a press
  outside, or the focus leaving, changing nothing; a listed model
  picked and reaching the CLI as `--model=`, kept after sending, an
  effort, a listed model with Fast mode, and a model without efforts
  (sent without `--effort`) picked in turn, the same account keeping
  its saved effort, a model picked again turning Fast mode off, "Auto"
  pinning the account, "Default" dropping the whole pick and sending no
  model, no `POST /api/ai/settings` from the picker, and a pick gone
  after the browser restart below; in Settings,
  the account's "Actions for <name>" list (check,
  a rename cancelled with Escape and one saved with Enter), the bot's
  "Model order" at one card "All Claude Code accounts" with "Auto",
  "Model 1" offering exactly the fake CLI's models and "Auto" the
  default model's efforts, a listed model and a "Custom model ID 1"
  (which drops effort and Fast mode) saved without a save button
  ("Saving…" then "Saved.", failing on "Not saved"), an invalid ID
  explained and not saved, the custom ID kept after reopening, a second
  (Codex) account leaving the bot unchanged, an account change within
  Claude Code keeping the model and one to Codex resetting it to
  "Auto", a new card repeating an existing account and model held
  unsaved with an alert and no request, a final order across both
  providers reached with "Add model" that includes a listed Fast model
  in Fast mode at its own top effort level, the account list as rows
  floating at each "Account N" button (the button on its own line below
  640 pixels), within Settings and the screen, unclipped, marking the
  current account, closed by Escape without closing Settings or losing
  focus, and without moving the card or its model, "Effort N", "Fast
  mode N", "Move N up" and "Move N down", the "Effort N" levels as
  one vertical list floating at its button, within Settings, marking
  the current level, and moving neither the card, its controls, nor
  the page's scroll position,
  the only saved card never removable,
  adding and removing a fourth card, and kept after reopening, chat
  then answered with `--effort=high` and no `--model`, each card's
  model, effort, and Fast mode on one line below its account and
  actions, checked with axe and for no sideways scrolling on
  the desktop and at 390 and 320 pixels, the chat's account and model
  button still at the saved default, and removing the two accounts one
  after the other, each taking only its own cards along: with one account
  left, a bot without a model offers "Select model", whose dialog lists the
  signed-in account's models and saves its default without leaving the chat
  ([ADR 0137](adr/0137-select-a-bots-default-model-in-chat.md) and
  [ADR 0147](adr/0147-one-model-list-and-a-guarded-default.md),
  proposed); with none, the bot is back on the "Choose an
  account" card and the chat on "Sign in to AI in Settings", with no
  account or model to pick, rather
  than any other account; the engine's output and the
  page and its storage checked free of the fake link, code, and
  credential; the
  sign-in dialog checked with axe and for no sideways scrolling at 390
  pixels; the floating screen before "Preview", moved by mouse and keyboard
  on the wide page and by a finger on a phone, and resized, without any
  connection, opening below the chat's header on a wide screen, left in the
  middle and at the very bottom, 8 pixels from the
  edge, and moved to an edge by an arrow key without changing the other
  direction, then the same element in the same place and width once
  connected; the noVNC preview in it (the mock frame on the
  canvas, no input), its width changed with "Resize screen preview" by
  keys, dragging, and a double click and kept through "Expand screen", on
  a phone 12 pixels clear on each side, and within the screen on its
  side; no control in the small view, and pointer input only after "Take
  over" in the large one, ended with Shift+Esc, "Exit takeover", and
  "Minimize screen"; "Stop
  preview" back to the view before "Preview" as the same element in the same
  place, and "Close screen"; a second device paired from a
  `#pair=` link (fragment removed, same conversation, not asked again
  about usage reports) and revoked from the first, a browser restart
  with the same profile that stays paired (a non-extractable
  AES-GCM key in IndexedDB, nothing in `localStorage` but the theme
  entry `croffle.theme`, if the bot list was resized,
  `croffle.pane-widths` with only its `roster` field, and, once Compact
  Mode was switched, `croffle.compact-chats` as a boolean, nothing in
  `sessionStorage`) and replays the
  conversation in the dark theme chosen before, removing the account
  after a first "Keep" with no profile directory left, "Disconnect"
  clearing the stored records but keeping the light theme chosen after
  the restart, also through a reload of the pairing page, and axe
  (WCAG 2.0, 2.1, and 2.2 A and AA tags; any violation fails) on the
  pairing page, in both themes, in Settings after its entry animation
  has settled, and at a 390 × 844 page width, Settings included. It fails
  on any request to another origin, a key or token in a URL or the page,
  a usage report
  request, a page error, or a content security policy violation. The
  run is bounded to 15 minutes (30 s per step; a complete run takes about
  8 minutes on 4 busy cores), always stops its browsers
  and processes and deletes its
  directory, and redacts 64-hex strings and `pair=` fragments from its
  output. When the script is run on its own, `CROFFLE_E2E_PROFILE=debug`
  uses the binaries of `cargo build --workspace` in `target/debug`
  instead of the release ones; `pnpm quality` always uses release.
  `CROFFLE_E2E_ONLY=learning` pairs and then runs only the "Automatic
  learning" check, there with approvals on Auto.
  `CROFFLE_E2E_SCREENSHOTS`, set to an existing absolute directory
  outside the repository, saves screenshots there, with the sign-in link
  and code masked; nothing is written into the repository.
- **Real sign-in start check (manual, not a gate).**
  `node scripts/check-ai-login.mjs` builds one engine image or uses an
  existing local one with `--image croffle-engine:local`. It runs the
  installer and engine in separate containers from that image, installs
  the pinned CLIs on a disposable volume, and starts and cancels their
  real logins with a throwaway database and AI home, without signing in (see
  [ai-engines.md](ai-engines.md#real-sign-in-start-check-script)). It
  needs Docker and network, so `pnpm quality` does not run it; a passing
  `pnpm quality` says nothing about the real CLIs.
- **Semantic search smoke check (manual, not a gate).**
  `cargo run -p croffle-engine --example semantic_search` runs document
  search against a real Text Embeddings Inference server for
  `intfloat/multilingual-e5-small` (`CROFFLE_EMBEDDING_URL`) and a
  disposable pgvector PostgreSQL whose role is a superuser
  (`DATABASE_URL`); the example's header gives the Docker commands (see
  [documents.md](documents.md#verification-limits)). The gates use plain
  PostgreSQL without an embedding server, so a passing `pnpm quality`
  says nothing about the real model. It passed once on 2026-12-20.
- **CI.** [`.github/workflows/quality.yml`](../.github/workflows/quality.yml)
  runs `pnpm quality` on `ubuntu-24.04` for pushes to `main`, pull requests,
  and manual runs, with read-only `contents` permission and a 60-minute
  limit. Before it, the workflow installs cargo-nextest (a fixed version,
  checked against its SHA-256), the Tauri system packages above
  with `apt-get`, PostgreSQL 18 from PostgreSQL's own apt repository (the
  major version of the Compose stacks; the runner image has 16, which cannot
  apply the migrations), the web dependencies, and the Playwright Chromium
  headless shell.
  - **Failures without the log.** On GitHub the runner names the gate that
    failed in an error annotation, and for the Rust tests also the failed
    tests with file and line, a crate that did not compile, a killed process
    or a full disk. Messages and values stay in the log.
  - **Build cache.** `Swatinem/rust-cache` keeps the Cargo registry and the
    compiled dependencies in `target/`, about 1.7 GB compressed for each
    combination of toolchain, `Cargo.lock` and manifests (measured
    2026-12-31; GitHub allows 10 GB for the repository and evicts the least
    recently used first). It never keeps workspace crates, so every gate
    still compiles and checks this repository's own code. Pull requests, also
    from forks, read the cache of `main` and save none. Only a green run on
    `main` saves: an entry is never overwritten, so one from a run that
    stopped early would stay incomplete. Nothing in the cached directories is
    a credential. The pnpm store and the Playwright browser are not cached;
    downloading them takes seconds.
- **Mac bundle workflow (manual, not a gate).**
  [`.github/workflows/macos-node.yml`](../.github/workflows/macos-node.yml)
  ([ADR 0080](adr/0080-ready-to-run-mac-bundle-with-cua-driver.md),
  proposed) starts only by hand, on GitHub's `macos-26` (arm64) and
  `macos-26-intel` (x86_64) runners. It runs Clippy on the node with its
  macOS code, builds the bundle with `image/package-macos.sh`, and checks
  the unpacked result: its SHA-256, processor type, Cua AI's signature,
  and `./croffle --version`. It runs no tests and never starts Cua
  Driver, asks for a macOS permission, or uses the screen. Its permission
  is read-only `contents`, it uses no secrets, and it publishes nothing;
  the bundles stay as artifacts for 14 days. It has never run.

Individual gates for one area can be run with the commands in the table;
during development, run those a change needs
([Which checks a change needs](#which-checks-a-change-needs)).
The design-system lint and its rule tests also run on their own:

```sh
pnpm lint:design
pnpm test:design
```

The lint runs in worker threads, up to half the CPU cores (ESLint
`concurrency: "auto"`). Each worker loads the types of the whole app and
needs about 3 GB of memory.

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
  typography (Geist, with Pretendard for Korean letters, fixed sizes and weights, token line height and letter
  spacing); radius; semantic colors only, with the default palette removed
  and no raw color values in TSX; border width and shadows; sizes and icon
  sizes; named z-index layers; default breakpoints only; motion tokens; dark
  mode by token swap with no `dark:` color overrides in feature code; no
  arbitrary values, no `!` modifier, classes only through `cn()`/`cva`, and
  canonical order; no raw form or dialog elements and no primitive imports
  outside `ui/`; no inline `style` outside a documented allowlist.
- **Rule tests:** every rule has a rule test that proves it fails on a bad
  sample; they run in `pnpm test:design` and in gate 10.
- **Disables:** an `eslint-disable` of a design rule needs a description, no
  blanket file-level disables are allowed, and the gate counts the
  disables.
- **M1 defaults** ([ADR 0014](adr/0014-m1-workspace-and-tooling.md)):
  stylelint is not used, and the inline `style` allowlist was empty until
  the proposed [ADR 0043](adr/0043-resizable-workspace-panes.md) added
  the pane widths `--workspace-roster` and `--workspace-screen`, set
  only in `PaneColumns.tsx`; the proposed
  [ADR 0071](adr/0071-nodes-in-settings-and-a-floating-screen.md) removes
  `--workspace-screen` with the screen panel, and the proposed
  [ADR 0082](adr/0082-one-screen-for-computer-and-browser.md) adds
  `--screen-preview-width`, the floating screen's width once the user
  resized it, and `--screen-offset-x` and `--screen-offset-y`, the place
  the user left it at, all set only in `ViewerFrame.tsx`. The visible
  viewport's
  lengths of the proposed [ADR 0059](adr/0059-phone-chat-in-the-visible-screen.md) are
  not inline `style`: `web/src/viewport.ts` declares them in one
  constructed style sheet.
- **Settings pages** (proposed
  [ADR 0026](adr/0026-settings-window-and-autosave.md#settings-lint)):
  `croffle/settings-structure` keeps each file that imports a
  `Settings*` part on the shared page, section, group, and row nesting,
  without classes on the layout parts or raw headings. The settings
  window, rail, and row sizes are named utilities in `tokens.css`
  (`settings-window`, `settings-rail`, `settings-rail-compact`,
  `settings-row`); no generic scale was relaxed.
- **Languages** (proposed [ADR 0350](adr/0350-app-languages.md)):
  `croffle/i18n` refuses texts that would stay in the old language after a
  change. New texts go into `web/src/i18n` in English and Korean; its
  [README](../web/src/i18n/README.md) has the Korean style and terms.
  The iPhone, Mac and Android apps' own texts follow the system's language:
  `localized` in `native/ios/Sources/PreviewCrypto.swift`, and
  `croffle_strings.xml` in `native/android/`, which needs the same names in
  `values` and `values-ko`. No automated check compares them.
  The Mac, Windows and Linux apps' menus and dialogs give both texts to
  `text` in `native/src/language.rs`. The setup page and the review window
  (`native/launcher/`) name the Korean text by the English one in `text.js`:
  a changed English text shows in English until it is changed there too.

Enforcement details and what is still unverified are listed in
[ADR 0013](adr/0013-design-system.md#m1-implementation-status).

### Motion (proposed)

Defined in [ADR 0268](adr/0268-smooth-following-pane-slides-and-exits.md) and
[ADR 0291](adr/0291-motion-that-holds-in-webkit.md).
No lint rule checks these:

- **Exits.** Wrap a dialog in `DialogExit` if its caller stops rendering it.
  Menus have no exit.
- **Secrets.** A dialog that shows or takes a secret must use `instant`, also
  through `DetailDialog`: keys, tokens, passwords, Vault
  values, one-time links and the camera for scanning them. A Settings page
  that does so outside a dialog belongs in `SECRET_PAGES` in
  `SettingsDialog.tsx`, so that the window closes at once there. Test that
  the content is gone right after closing, with `stubExits` on. Without it
  jsdom removes every dialog at once and the test proves nothing.
- **Dialogs.** Use `DialogContent` with `DialogHeader`, `DialogBody` and
  `DialogFooter`, `ConfirmDialog` for a question and `DetailDialog` for
  details, without a width or padding of your own. Set `dirty` for a form,
  `aria-busy` for what must not be left halfway, and `dismiss="buttons"` for
  a secret, a code or an approval
  ([0404](adr/0404-one-dialog-and-one-bottom-sheet.md)).
- **Pages and drawers.** What may grow longer than the screen is a `DetailPage`,
  never a dialog that scrolls
  ([0430](adr/0430-settings-pages-drawers-and-asking-back.md)). Set `dirty`, or
  `useUnsaved` inside it, for a form, and `local` where the address does not name
  it. Cover its way back, Escape, Back and the focus it returns.
- **Chat entries.** Pass them only values that keep their identity between
  events. `ConversationRenders.test.tsx` counts what an event renders.
- **Covered panes.** Use `useParked` for a pane under another. Don't toggle
  `content-visibility`, `inert`, `invisible` or `pointer-events-none` on it:
  in WebKit each change restyles everything inside.
- **Visible height.** A length that changes with the keyboard belongs in the
  pinned list in `tokens.css` and where it is used, not on `:root`. Don't put
  a size container around a long list.
- **Both engines.** Measure work on motion in WebKit too, not in Chromium
  alone. Compare counts and CPU time, not frame rates of a busy computer.
- **Selectors.** Don't write `[data-slot="…"] ~ *` in `tokens.css`: Chromium
  then restyles the whole page each time a dialog closes. For the same reason
  don't space the rows of a chat with a sibling selector.
- **Tests.** jsdom runs no animations. Use `stubSlides` and `stubExits` in
  `web/src/test/`, and cover interruption, reopening and reduced motion.
- **By hand.** Look at motion in a real browser and do the
  [phone motion checks](#phone-motion-checks). Automated tests can't show
  how it feels or how it runs on a phone.

## First-view review

Proposed in [ADR 0032](adr/0032-at-a-glance-ui-and-first-view-review.md);
that every UI is understandable at a glance and is reviewed for it
after it is built is owner-directed, the steps are drafted. It applies
to every new or changed page, card, dialog, menu, or status in the web
client and the native shell, not only chat. It is a review, not a gate:
no command, lint rule, or test decides it.

After the change works, before reporting it done:

1. **Render the final UI.** Every state the change touches (empty,
   loading, error, each branch), at a desktop width and 390 px (320 px
   where text can wrap), in both themes when colors or emphasis change.
   Use the running app or `CROFFLE_E2E_SCREENSHOTS`, not code or a
   mock-up.
2. **Look without explanation.** With the spec and code out of sight,
   answer from each screen alone:
   - **What and now:** what this is and its current state.
   - **Next action:** the most likely step; it is the most prominent
     control, named with a verb and its object.
   - **Result and scope:** what that step does and what it affects
     (this bot, this chat, this device, every device).
   - **Alternatives and way back:** other options, visibly quieter, and
     cancel, undo, or recovery.
3. **Fix and look again.** An answer that is missing, ambiguous, needs
   a paragraph, or needs another screen means the UI changes (order,
   weight, grouping, labels, fewer choices), not more text or a help
   page. Text that isn't one of the
   [five kinds that stay](adr/0282-less-text-in-the-app.md#decision)
   (proposed 0282) goes. Repeat from step 1.
4. **Report evidence.** The states and widths reviewed, where the
   screenshots are (outside the repository), the four answers per
   state, and what changed. Name every state not reviewed (for example
   a real vendor sign-in, other browsers, a real phone) as unverified.

The review is the builder's or a second reviewer's fresh look; it is
not user testing and never reported as such. Whether real users
understand a screen stays unverified until people are tested with it.

## Test principles

- A bug fix comes with a test that reproduces the bug.
- Tests are deterministic: time, randomness, and external services are
  injected or isolated.
- Integration tests that need a database use a real, isolated PostgreSQL
  instance, not a substitute ([ADR 0004](adr/0004-database.md)).
- For [Vault readers per workspace](adr/0247-vault-readers-per-workspace.md),
  use paired devices in separate workspaces, disposable credentials and
  fake CLIs. Check that each can connect automatic `op` and `dcli` and
  sees only its own items and bot grants, even with matching bot numbers.
  Deny other workspaces the engine's `bws` and all explicit engine readers,
  including `op` and `dcli` at the managed paths. Try direct requests
  and saved connections after an override: no member credentials may
  reach the replacement. Cover opt-outs, offline nodes and revoked grants
  without fallback. Reader access must not grant a default browser.
- For [Vault over local HTTP](adr/0246-vault-over-local-http.md), exercise
  `GET` and `POST` on both `/api/vault` and `/api/vault/requests` with
  disposable credentials. Cover direct and trusted-proxy client addresses.
  With public access enabled, reject public HTTP even behind a local proxy
  or with a loopback `Host`; allow trusted HTTPS. Keep authentication,
  `Host` and `Origin` checks. Check that the HTTP warning doesn't block
  entry of item values, provider credentials or one-time form answers.
  Reject HTTP website origins for saved items, login lookup and submission.
- For [1Password connection grants](adr/0243-onepassword-connection-grants.md),
  check live lookup across vaults without registering items. Cover
  pagination, filtering, lock, revocation and reader restrictions.
  Except for Login usernames, neither the app nor bots should receive
  field values, references or CLI output. Catalog IDs must not authorize
  submission. Check exact HTTPS
  origin matching in search and in a form opened without search. Cover unavailable
  readers, changed Logins and revoked access before use. Check existing
  links against changed connection grants, expiry, missing origins,
  stale revisions, Manual versus Auto and mismatched targets. Other
  sources keep per-item grants.
- For [1Password usernames and edits](adr/0257-onepassword-usernames-and-item-edits.md),
  use fake CLIs and distinct synthetic values. Check **View items** by
  connection, catalog, search and picker with usernames missing, different
  from or equal to the connection label. Never substitute a summary or a
  custom field. Cover ambiguous usernames and large listings that drop
  optional details, not login choices. Check older readers without
  versions or editable fields.
  Check edits only from paired devices, with fresh passkey
  confirmation and the HTTP warning where applicable. Reject stale versions,
  locks, exact allowlists, unsupported fields and indicated passkeys. Check
  stdin replacements preserve untouched fields and other sites. Keep
  replacements out of arguments, files, responses, logs and tool results,
  including on failure. Fake data can't establish passkey preservation.
- For [direct secure fill](adr/0258-direct-secure-fill.md), use synthetic
  values on a disposable HTTPS page. Cover JavaScript-only steps, unnamed
  and duplicate fields, a textarea and an unrelated frame. Check that
  scripts see the input but a fill itself doesn't submit. Reject mixed
  targets, stale bindings, the wrong origin and missing fill consent.
  Exercise saved and live Auto, password-to-text review and schedule
  refusal. Check that filled passwords are masked for the bot and keep
  values out of tool results, activity and command arguments. Exercise
  the separate same-origin POST too.
- For [one-call sign-in](adr/0269-one-call-sign-in-and-no-automation-flag.md), check that each step is a separate request, that approval of one covers the next only as [ADR 0270](adr/0270-one-approval-per-sign-in-and-cached-login-names.md) (proposed) allows, and that no GET or cross-origin form is sent.
- For [one-time login on another site](adr/0259-one-time-login-for-another-site.md),
  cover a different saved origin and live logins with different, missing
  and matching websites. Keep search and Auto exact. Force a picker with
  one Auto match. Check paired-only lookup, filtering before truncation
  and incomplete results. For fill and POST, reject unlisted or stale
  choices, cross-request IDs, wrong or missing destination confirmation,
  saving, explicit item requests and schedules. Check the next request
  still requires its own decision for a nonmatch without trust.
- For [trusted sites](adr/0260-trusted-sites-for-secure-input.md), check
  that one-time use stores nothing and only a confirmed alternate accepts
  `trust_site`. Refuse Ask items. Cover reuse on Auto for a later password
  or code, another bot, origin or workspace, changed revisions, exact plus
  trusted choices, incomplete discovery, forced review, Manual, explicit
  items and schedules. Never fall back to an exact match when trust is
  stale. Test revocation before dispatch, while locked and with the
  provider offline. Check the UI resets consent when the choice changes.
- For a [proposed account](adr/0265-ask-for-the-account-first.md), check
  that the card opens without waiting for a reader, even on Auto with a sole
  exact match, that one lookup starts in the background
  ([ADR 0270](adr/0270-one-approval-per-sign-in-and-cached-login-names.md),
  proposed) and that opening the search box starts no other. On Auto a
  sole trusted login with that name signs in without a card. A trusted login
  with another name, two trust records, `choose_login` and Manual ask
  without waiting for a reader; a failed trusted check asks too.
  Refuse a blank, overlong or secret-like account, one with control
  characters, one with `item_id` and one on a schedule. Cover a step with
  only a username, exact logins before other sites, and automatic
  submission of nothing but a sole, complete, exact 1Password match with
  that username. Several, partial, incomplete, Dashlane and other-site
  matches need another decision, including a Dashlane connection named like
  the account. Reject use of the list from another device. With a fake
  `op`, check that only candidates for the search text get `op item get`,
  including logins without a summary, and that neither the text reaches
  arguments nor the summary the reply. Leave out a username: an empty
  result must be marked as incomplete, one with a match not for that
  reason. Check an older reader too. A fake
  can't show how long a real account takes.
- For [kept login names](adr/0320-one-list-of-1password-names-kept-up-to-date.md), use
  a fake `op` that is slow, prints over 512 KiB and fails for one login, and
  never a real account. A lookup longer than the form waits must fill the list
  once, however many forms wait, and answer another site and search text
  without a reader. Check the use of old names, a refresh that asks only for
  changed logins, a day's limit, pauses after failures, and that a repeat
  while `loading` is held and a failure ends it. Lock, unlock, rotate, edit
  and remove the connection during a lookup: what it brings must reach no one.
  Kept names must never lead to a fill without a card. No log may have a name.
  Try an older node.
- For [browser answers and steps](adr/0261-browser-answers-that-show-the-page.md),
  use a disposable page. Cover the whole page, changes and no change after an
  action, a slow page, a dialog and a text of several pages. Stop a run of
  steps by a failure, another address or tab, takeover, Manual and a lock,
  and check what it reports as done, unknown and not sent. Check that Manual
  reads nothing by itself, that a look after an action never offers secure
  targets and that filled passwords are masked in it. Run the new
  engine against an older service too.
- For [browser scripts](adr/0325-browser-scripts-in-one-call.md),
  `engine/tests/tools/browser_tools/script.rs` runs the engine's own
  executable against a mock service. Cover a form and a list over pages, `find`
  with none and several matches, caught and uncaught failures, endless loops,
  too much memory and recursion, Stop, the time limit, takeover, Manual, a lock
  and a revoked device in the middle, and a log without the source. Also run one
  against a real Chromium with a page that takes a second to load after a click.
- For the [live browser view](adr/0305-real-time-live-browser-view.md), use a
  real Chromium. Cover an animated page, one that does not change, one that
  loads for seconds, scrolling, two viewers of which one is slow, a hidden app
  window and a restart of the service. A click after opening, switching or
  zooming must meet the page shown. Lock the Vault and revoke the device while
  a page moves: no picture may follow. Run the new engine against an older
  service too. Leave a view of an animated page unused: it must end after 10
  minutes, and Chromium must be gone 10 minutes after that
  ([0310](adr/0310-end-unused-live-browser-views.md)).
- For the [presented desktop](adr/0262-one-desktop-identity-for-the-browser.md),
  compare user agent, `navigator.platform`, client hints and request headers
  for each preset in a page, a cross-site frame and a worker, for the first
  page, a new tab and after a restart of Chromium. An invalid value must not
  start. No action may fail or hang because of it.
- For [sign-ins and new tabs](adr/0351-sign-ins-outlive-a-browser-restart.md),
  use a real Chromium and a local test site that sets a session cookie. It must
  arrive from a tab opened by a link with and without `noopener`,
  `window.open`, a form and `new_tab`, and again after Chromium closed by
  itself and after it was killed. The old tabs must not load again.
- For [token use](adr/0357-a-usage-page.md), run a new version of either CLI
  against a local stand-in for the vendor's API, with a made-up key and an empty
  profile, never a real account. Give every answer other counts. The calls
  beside the conversation must be counted once: a compaction during a turn, on
  request and in a resumed session, reading and searching the web, and a reply
  cut short by steering. For Claude Code check `modelUsage` and `cost-state`, for
  Codex `token_usage_record` and `compacted` in the thread's log.
- For [pictures](adr/0358-images-from-nodes-and-every-bot.md), run a new Codex
  version against a local stand-in for OpenAI's API in the same way. Check that
  `--disable image_generation` removes the image tool, also in a resumed thread.
  With `features.code_mode.direct_only_tool_namespaces` set to `["image_gen"]` the
  tool must be outside the code-mode script, and a picture that takes over 30
  seconds must arrive before the turn ends. The shell tools must stay off with it.
  A run that only draws must offer no tool but that one: check the other keys of
  `draw_only` in `engine/crates/ai/src/ai/codex.rs`. Compare the `imageGeneration` items of a
  finished, a refused and a limited picture, and the error the model is told, with
  what the engine reads.
- For [masked secrets and one-time codes](adr/0272-masked-secrets-and-one-time-codes-in-chat.md),
  fill synthetic values and let the page show them as text, in its address,
  title and a dialog, in another tab and on a later page. Check that
  snapshots, `read`, looks after an action, tabs and screenshot details mask
  a password, also percent-encoded, form-encoded, JSON-escaped and
  HTML-escaped, and that one password inside another leaves no rest. Check
  that usernames, emails, codes, values in text fields and passwords under 4
  characters stay readable and one bot's passwords don't mask another's
  pages. `read`, AI screenshots and waiting for a text must work after a fill,
  and a private POST must leave nothing to mask. Check that a synthetic key on
  a page and a `code=` in its address reach the bot whole, but no event, and
  that `/run`, `/computer` and `/mcp` answers are still filtered. Run the
  engine against an older
  service too. For codes, check that the guard passes 4 to 8 digits after
  the allowed labels only, that letters and device, user, authorization and
  pairing codes are still refused, and that `/ask` accepts the listed names
  in English and Korean but no passwords, keys, tokens, recovery codes,
  passcodes or security codes.
- For [sign-in frames](adr/0284-secure-fill-in-sign-in-frames.md), use
  synthetic hosts in a real Chromium. Cover a frame of another site and one of
  the same site, a user name and a password step in one frame, a hidden frame,
  one without HTTPS and two sign-in frames, of which none may be filled. Change
  the frame, its document or the page between snapshot and fill: no value may
  be released. A form that targets the whole page or another origin must send
  nothing. Check that lookup, trust, card and activity use the frame's origin
  and never the page's, that a login for the parent domain waits for the user,
  that a frame that vanishes isn't `moved`, and that a separate POST is never
  offered on a page with frames.
- For [readable Vault fields](adr/0292-the-bot-enters-emails-and-names-itself.md),
  save an item with every kind of field. Only `email`, `text` and `url` may
  be answered, a credential-shaped text only as `withheld`. Refuse an item set
  to ask, expired, of another bot or another origin, Manual and a locked
  Vault. For a linked item no other reference may reach the provider, and a
  lock during its answer must release nothing. No value may be in the
  database, events or logs.
- For [automatic secure login](adr/0248-automatic-secure-login.md), cover
  each provider alone, a sole saved Auto item, mixed choices with one
  approval, incomplete discovery, Ask, Manual and incompatible targets.
  Check username to `login`, password and code input restrictions, no
  automatic saving even with `allow_save`, and Auto revocation before
  dispatch. Every turn, a scheduled one included, follows the same rules; where
  no form can be shown (Discord, Slack, webhooks, friends) a card is refused.
- Exercise [Dashlane](adr/0245-live-dashlane-logins.md) alongside 1Password
  with a fake CLI and disposable data. Check the installer offline,
  including opt-out and failed verification. Check that service device
  keys reach only the intended CLI environment. Even a test can read the
  full inventory: keep values, OTP seeds and diagnostics out of responses,
  events and logs. Cover login versus email, fresh codes, malformed or
  ambiguous IDs, changed versions, mixed-provider results, exact allowlists
  and a failed reader alongside a working one. Check that neither catalog
  IDs nor one-use choices can create saved links or authorize unattended
  use. Old custom `dcli` grants must not grant access to Dashlane.
- Security behavior is tested explicitly: missing, expired, or revoked
  credentials, insufficient scopes, tampered input, and secrets leaking into
  logs or telemetry (see [security.md](security.md)). For M2 this means
  every bot's conversation visible to every paired device of the same
  local account, a key that cannot
  manage other or revoked devices, approval by a different active device,
  first-decision-wins races, and the risk classifier's allow and gate
  table, including bypass attempts. Since the proposed
  [ADR 0046](adr/0046-automatic-approval-by-default.md) it also means
  auto mode running risky typed and agent
  actions, SOUL changes, skill activations, and schedules without
  approval events while every other check (grants, secret guard,
  revocation, stale turns, and the
  [limits on what automatic turns start](security.md#chains-of-automatic-turns))
  still refuses, and approval-flow tests selecting manual mode
  explicitly. Since the proposed
  [ADR 0053](adr/0053-approval-settings-per-bot.md) it also means
  `POST /api/ai/approvals` refusing a missing, extra, or unknown field
  or value and an unknown bot without storing anything, node and
  revoked keys refused, bots without saved policies using Auto for
  all ten categories, a saved policy from before `manage` reading it as `auto`
  only if all it stores is `auto`, a saved policy
  overriding those defaults, each category gating only its own actions, a change
  applying to the next engine action of a running turn, and a switch to
  auto leaving pending approvals pending. For [provider web search](adr/0199-provider-web-search.md)
  (proposed), use offline CLI fixtures: distinguish Auto from Manual
  at launch and on resume, including a policy change and ineligible
  runs. Check that a reported start prevents fallback, that a completed
  search or read appears once in chat and on replay, and that unsafe
  queries, full URLs and raw results stay out of the step. Since the proposed
  [ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  it also means a policy saved with the earlier seven fields reading `mcp`
  as its `commands` and `mcp_setup` as `manual`, the seven-field body
  refused, and `commands` and `mcp` each gating only its own actions. Since
  the proposed
  [ADR 0109](adr/0109-automatic-learning-on-by-default-and-set-per-bot.md)
  it also means `POST /api/ai/learning` refusing the same kinds of bodies
  and keys, one bot's settings never reaching another, nothing sent or
  written for a review that is off, nothing from that time sent after it is
  on again, and a learned skill becoming active only when it is new and
  automatic activation is on, whatever "Skills" says
  ([ADR 0275](adr/0275-learned-and-imported-skills-on-by-default.md),
  proposed). Since the proposed
  [ADR 0118](adr/0118-permission-to-manage-croffle-per-bot.md) it also means
  `manage` on unless explicitly disabled, `/manage` refused without an approval event for a bot without the
  permission, also with every approval on Auto; one bot's permission never
  counting for another in a group; permitted changes running at once with
  `manage` on Auto in every turn, whatever started it, and waiting for
  approval on Manual, but always where a secret is typed or the user signs in
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed); and
  lookups needing the permission
  alone, also with every approval on Manual
  ([ADR 0331](adr/0331-lookups-without-a-card.md), proposed);
  and a waiting request that cannot be opened or approved after
  the permission was turned off, or off and on again, while an approved one
  runs to its end. Since ADR 0140 it also means `mcp_setup` on Auto with `manage`
  on Manual running only the [listed requests](documents.md#mcp-setup-without-a-card) and
  nothing without the permission, a switch to
  Manual asking again, a server added from a channel without naming bots going
  to the answering bot alone, one notice
  without the request while it waits, and no sign-in
  link toward the bot or the channel. Since the proposed
  [ADR 0273](adr/0273-edit-mcp-servers.md) it also means that editing an MCP
  server waits for an approval even with `mcp_setup` on Auto while `manage` is on
  Manual, also when asked for in Discord or Slack
  ([ADR 0279](adr/0279-channel-messages-with-the-apps-permissions.md),
  proposed); that a sign-in card asks again when the server's name or address
  changed since it was shown; that a new address, command or caller passes every check for
  adding and forgets the sign-in and any still under way, while a pure rename
  keeps them and works on a server whose node lost its grant; and that a call
  waiting during an edit is refused. Since the proposed
  [ADR 0235](adr/0235-use-assigned-app-accounts-by-id.md), check that only
  the integration snapshot and label change join that list. Check two accounts of one app, unattended calls, and removal
  down to one: each explicit ID reaches only its assigned account without
  a picker or choice alert, an unavailable ID never switches, and Manual
  MCP tools still asks for each call. Since the proposed
  [ADR 0144](adr/0144-discord-learning-without-account-linking.md) it also
  means that Auto there needs no particular sender and Manual still waits;
  that a former "Only me" reaches the once linked account or nobody after the
  upgrade; that Discord exchanges are learned from only when a person was
  answered and the answer was posted, for Capture only where MEMORY was
  allowed, and never while the bot's switch is off; that no Slack message,
  bot, webhook, or message only read along gets there; and that changing the
  answering bot keeps the memory and profile settings while the old context
  goes. Since the proposed
  [ADR 0142](adr/0142-the-ai-continues-after-an-mcp-sign-in.md) it also means
  the approving device answered before the sign-in ends, `connected` only for
  the flow that the request started and only once it is saved, a failure, a
  timeout, a cancelled and a replaced flow never reported as success, and a
  stopped turn that a later sign-in does not resume. For questions to the user
  ([ADR 0116](adr/0116-the-ai-asks-the-user-with-ask.md), proposed) it means
  an answer that never approves or runs anything, the first of two answers
  winning and a late one refused, Stop, time running out, and a restart never
  yielding an answer, a chat message or typed command of any device closing
  the chat's cards as `cancelled` while a refused one closes none
  ([ADR 0271](adr/0271-a-message-closes-a-waiting-question.md), proposed),
  a card in every turn, whatever started it, that ends with the turn
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed), one from
  a channel shown without its chat, credential-shaped text
  refused and no file content in events. Check that answering alone saves no
  preference, only the asking bot in the same running turn
  can save selected eligible answers by ID, and saving neither opens a card
  nor adds an event ([ADR 0178](adr/0178-question-cards-and-remembered-preferences.md),
  proposed). Check that forgetting clears preferences, not chat summaries.
  For M3 it means pending nodes, scope
  grants and withdrawals, bots not allowed on a node (since the proposed
  [ADR 0117](adr/0117-choose-which-bots-may-use-a-node.md)) or removed from
  it while an approval waits, revoked nodes and devices, scope intersection on
  both sides, root escapes in file paths, shell timeouts and output
  bounds, and malformed or oversized node frames. For M4 it means device
  listing and revocation by devices only, active entries only in the
  list, device details (address, client label, connection time) written
  only by a successful pairing or authenticated connection and never by
  a refused key, with no raw `User-Agent` stored, a revoke that deletes
  the row and a node's grant while history keeps the actor number, a
  repeated revoke succeeding and a never-issued ID refused, migration
  `0023` deleting revoked rows and turning an older engine's revoke
  into deletion, the static file boundary of the
  web UI, keys kept out of URLs, logs, and the page, the stored key's
  storage choice and failure handling, the native shell's origin and
  command checks and the only addresses it opens in a browser, and
  pairing, revocation, and persistence in the
  end-to-end demo. For M5 it means channel text that never becomes a
  command, approval, or AI input and never reaches a client (live,
  replayed, or in the chat history), messages from other rooms and bots
  dropped, deduplication and acknowledgement only after storage, a
  revoked sponsor, unknown or unconfigured platforms rejected, risky
  replies gated and bound to their room across restarts and room
  changes, provider URLs validated before credentials are sent, no
  telemetry before the first answer or after an opt-out, only allowlisted
  report fields, telemetry routes refusing node and missing
  keys, and no credential in logs. For phone notifications it means routes
  that serve only the calling device, a send token never logged and used
  only for its own device and gateway, no token of the earlier form sent or
  accepted, a token deleted once the gateway refuses it with `401` or `410`,
  nothing sent for a revoked device, and an app that talks to no gateway but
  its own. No native preview key in web storage, logs or a gateway request;
  no native key handoff across server changes or over non-loopback HTTP
  except on iOS and macOS at private IP literals (RFC 1918, including
  IPv4-mapped IPv6, or IPv6 ULA). A page cannot authorize key access.
  For M6 it means no fake token, sign-in URL, device code, or helper
  credential in any table, event, or log line during login, chat, fallback,
  and channel tool flows; two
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

### New bot page checks

- On phone and desktop, open **New bot** from the workspace and directly
  at `/chats/new-bot`. Check visible navigation, keyboard focus and
  creation with and without a model. No creation dialog should open.
- In [import review](documents.md#review-and-continue), add a second
  source, edit an item and return to setup without confirming. Check
  that creation is blocked, editing restores the draft and removing it
  permits plain creation. **Use selection** must not create a bot.
- Browser Back leaves setup even during review. Reopening starts fresh.
  Check that the URL never includes draft data and that a late response
  from a previous submission doesn't redirect a new setup.

### Long bot import checks

Use synthetic UTF-8 text with distinct beginnings and endings
([0255](adr/0255-long-bot-imports.md), proposed).

- Review and import a combined identity and personality, core memory
  and a skill beyond 8,192 bytes, which stays disabled. Check the exact text and order
  at 65,536 bytes, including multibyte characters. Reject one extra
  byte without creating a partial bot. Keep the 1 MiB and 32 MiB
  [request limits](documents.md#import-api) and secret checks.
- Edit the full personality and core memory through the profile. Include
  JSON escapes and check stale versions. USER still stops at 8 KiB.
  Check the model can reach the final lines of both long documents.
- Read a long disabled skill to the end. Refuse activation even on Auto.
  Shorten it to 8 KiB, check the full text in Manual approval and enable
  only that version. Keep the 512-byte summary and 8 KiB creation limits.

- Import shorter skills with "Skills" on Manual and on Auto
  ([0275](adr/0275-learned-and-imported-skills-on-by-default.md),
  proposed). Check only selected ones exist and are enabled without a
  card, and an edit disables one. A failed import must leave no
  activation or approval.

### Imported chat archive checks

Use synthetic transcripts and isolated workspaces
([0251](adr/0251-archive-imported-chats.md) and
[0254](adr/0254-recall-imported-chats.md), proposed).

- Import several chats together, including Hermes history. Check the
  returned primary session is fresh and unarchived. Each selected
  transcript must be a separate archived private chat, absent from
  active Chats until restored. Check the saved messages and pictures.
- Upgrade a workspace with an older import continued after creation.
  Preserve later activity, pins, folders and history. Leave ordinary
  chats, primary chats and groups alone. Restore through Settings →
  Other → Archived chats. Restart and check the restored chat stays
  visible and can continue with the same history.
- Ask about a distinctive project in a new and a resumed private direct
  chat, against both archived and restored imports. See the
  [recall checks](#recall-checks).

### Recall checks

For [recall of notes and other chats](documents.md#recall-notes-and-other-chats)
([ADR 0263](adr/0263-recall-notes-and-other-chats.md) and revised
[ADR 0413](adr/0413-strict-recall-and-explicit-context-provenance.md),
proposed), use invented people, projects and codes only, never real chats.
These are check instructions, not results from this change.

- **Quality set.** `engine/tests/ai/recall_quality.rs` uses the invented
  topics/chats in `engine/tests/fixtures/recall.json` and a fake Codex CLI
  to inspect delivered prompts. Cover clearly related Korean messages,
  grammatical endings, exact identifiers, unrelated same-word chats,
  title-only notes and terms split across unrelated note lines. Automatic
  recall should omit broad single topics, typos, paraphrases and
  substring-only matches rather than attach loosely related text.
  Retain source-eligibility cases: imports, archives, primary chats,
  different bots, group/connected-app/channels, chat-only notes, failed,
  cancelled and automatic source turns.
- **Provenance and limits.** Check source kind, safe title, honest UTC date
  or unknown, explicit NOT-this-conversation begin/end boundaries, escaping,
  and the existing 4-note/4-chat and 6 KiB/3 KiB budgets. Explicit
  `/history` recall remains broad discovery with the same source exclusions.
  Automatic learned-note lookup no longer calls embeddings; the historical
  embedding measurements in 0263 do not validate this revised matcher.
- **Prompt cache and automatic turns.** `engine/tests/ai/ai/compact.rs`
  checks for both CLIs that a user's turn and a scheduled turn of one session
  get the same tools and guidance, with Computer use on Auto and on Manual,
  that a scheduled turn's searches and pictures are kept, and that turns in
  the chats of channels and connected apps get them too. A `/compact`
  fork of Claude Code has to list the same and allow none; a unit test in
  `ai/claude.rs` compares the flags ([ADR 0335](adr/0335-same-tools-and-prompt-for-every-run-of-a-session.md),
  proposed). The fake CLI has no cache; hits need the usage records of real
  runs.
- **Automatic recall.** `engine/tests/ai/ai/compact.rs` covers
  imported, restored and primary chats, dates, a scheduled turn, a chat not
  recalling itself, another bot and a group getting nothing, escaping, the block's limits and
  a continuation that leaves no room. For notes it covers another bot's
  topic, a document a person wrote, one common word in a longer message and
  that quoting doesn't count for Dream. It also covers the switch, a request
  without `recall` keeping the saved choice, and a reply that still comes
  when both lookups fail. No test makes a lookup run out of time.
- **Agent `recall`.** `engine/tests/tools/history_tools.rs` covers who
  may ask, the switch, limits and malformed requests, and that no query or
  text enters the event log. It also covers which messages count: live ones
  with their finished replies, not scheduled, check-back, bot-started or
  channel turns, failed or cancelled replies or tool output, nor chats of
  connected apps, with a connect grant or that ever had notes of their own.
- **By hand,** since only fake CLIs are used: whether a real Codex or Claude
  Code uses relevant excerpts, ignores wrong ones and does not follow an
  instruction in an old message.

### Channel prompt cache checks

For proposed [ADR 0427](adr/0427-stable-channel-prompt-prefix.md), use invented
channel messages and fake CLIs only. These are validation requirements, not
claims that checks passed:

- For both providers, inspect the actual CLI arguments/protocol payloads:
  fixed guide, silence rule, owner instructions and allowed SOUL belong in
  the appended system/developer instructions, before user input. Preserve the
  CLI's defaults and exclude the app memory skill. Claude's channel text must
  be in its private `0600` prompt file, absent from process arguments. Keep
  the file readable throughout the run and remove it after the process ends.
- Compare two different messages with unchanged settings and sharing
  eligibility: their fixed parts must be byte-identical. Keep MEMORY, USER,
  history, updates, current message, time and per-message learning guidance
  only in user input. Check delimiter-like document/message text too.
- Cover allowed and refused SOUL for sender, room/DM and memory scope,
  independently switched MEMORY/USER, and unchanged owner instructions.
  Exercise no-tool, lookup-only and app-tools answers, including live-update
  restarts. Every attempt starts fresh; incoming webhook prompts are unchanged.
- Also run the affected room log, federation and document-AI regressions for
  this change to turn context. CLI fakes establish layout, not provider cache
  hits or how a real model follows instructions.

Real cache-read tokens remain unverified until the owner performs the
[two-message before/after rollout check](channels.md#prompt-cache-rollout-and-rollback).
Do not send real channel messages as part of automated validation. Revert the
isolated change if the second answer's cache reads do not grow.

### Hermes history checks

Use only synthetic SQLite databases in disposable folders, never a real
profile or chat log (proposed [0249](adr/0249-large-hermes-history.md)
and [0250](adr/0250-hermes-write-ahead-log.md)).

- Exercise a named node (visible export and `.hermes`) and confirmed
  desktop Local. Discovery and history off must not prepare history.
  Check the raw 64 MiB boundary, a larger database with unrelated bulk,
  the 8 GiB ceiling and the unchanged manual picker limit.
- Inspect the resulting database and review. Preserve message order,
  known times and inline images. Exclude unrelated data, hidden rows
  and tool results. Check whole-chat selection and warnings at the
  session, message and byte limits, and no warning for unrelated bulk
  alone. Enforce the separate 32 MiB selected creation request limit.
- For small and large databases, check that a retained WAL without
  `state.db-shm` yields a compact preview with the latest committed
  messages. A nonempty PERSIST journal with a zeroed header must also
  yield a compact preview, even for a small database.
  An idle connection alone isn't a failure. Check the 512 MiB
  WAL limit, unchanged originals and no new files or sidecar downloads.
  Reject incomplete, corrupt or unsafe logs, potentially hot rollback
  journals and changes during reads or between snapshot chunks. Never
  silently fall back to stale main-file data.
- Reject links, malformed databases and executable
  schema substitutes. Check manifest sizes and exact chunk assembly,
  malformed or misplaced tokens, expiry, wrong folders and loss of
  access between chunks. No fallback to an oversized raw read. Check
  [HTTP errors](documents.md#import-api) without leaking source data.

### Dream checks

Use isolated workspaces, synthetic conversations, a fake CLI and controlled
timestamps ([ADR 0164](adr/0164-dream-evidence-and-ideas.md), proposed).

- Check UTC upgrades, local midnight and clock changes, a failed or
  interrupted review, retry delays and the daily limit across restarts,
  toggles and zone edits. A stale review must not write or skip a batch.
- Cover one long chat, a busy chat beside a quiet one, overflow, historical
  evidence without new quotes, Discord sender and MEMORY boundaries, and
  the permanent exclusion of chats with private notes. Inspect what reaches
  the embedding service and model with and without semantic search.
- Check source preservation, changed and uncited lines, and archival with
  and without new evidence or an explicit retrieval. Prompt inclusion
  alone must not count as recall.
- In bot settings check both screen sizes, explicit zone selection,
  snooze, dismissal, cancelled forms, expired and replayed requests and
  concurrent devices. Only confirmation may create one schedule or one
  disabled skill. Check schedule delivery, normal tool approvals, and
  revocation of the confirming device.

### App icon badges

For proposed [ADR 0170](adr/0170-unread-messages-on-app-icons.md), check
signed iOS, Android and macOS builds. Report the OS and, on Android, the
launcher and whether it shows a number, a dot or neither. Host tests
cannot establish what the icon shows. On Android 7 expect alerts only.

1. With notifications off or permission denied, check that new messages
   and resume neither set a badge nor prompt. Enable notifications and
   allow badges. Compare the icon with Chats for direct, group and shared
   messages. Include pinned chats once; exclude archived and inaccessible
   chats, initial history and this device's own messages. Read down to zero.
   For proposed [ADR 0287](adr/0287-chats-read-on-one-device-are-read-on-all.md),
   read a chat and a shared room on a second device: the count and the icon of
   the running app clear, a later message stays unread, and a phone that slept
   meanwhile catches up when it is opened.
2. With the page asleep and again with the app closed, deliver an
   authenticated reply push. Check that it increases the estimate, unlike
   a question, approval, generic alert or tampered push. Resume and check
   that the live total replaces the estimate, even at zero. Start a new
   page and check that replay does not restore the count.
3. With a nonzero count, separately disable notifications, disconnect and,
   where supported, switch servers. Check that each clears the count and
   a late push from the old registration cannot restore it.
4. On Apple devices, test with system badges off and on independently of
   alerts. With the signed extension, repeat an authenticated reply after
   clearing the count; it must not restore the badge. Also test live
   updates in a local-only Mac build.
5. On Android 8 or later check that the silent “Unread messages” notification
   opens only the app, dismissal drops the estimate and zero removes only
   that notification. Try disabling its channel and delivering the same
   authenticated reply twice; the duplicate must not add to the count.

### Windows desktop

The manual [windows-app](../.github/workflows/windows-app.yml) workflow
runs `cargo test --locked -p croffle-native` and
`cargo test --locked -p croffle-node --lib screen::windows::`, then builds
unsigned [x64 installers](../README.md#windows-x64). It checks the MSI
administrative image, installs NSIS and launches that installed app.

The pairing check is restricted to a disposable GitHub-hosted runner.
Playwright connects to WebView2 through a local debugging port enabled
for the test process. Two loopback test servers serve the built web app,
not Rust engines. The check pairs by one-use link, rejects the second
origin's address alone before pairing there, and checks Credential
Manager entry names and `/ws` authentication per origin. The saved
address must be just the origin, never the token. It forcibly stops
and reopens the app without pairing again. This does not test tray Quit.

These are separate checks on Windows, not results of that workflow.
Record OS and WebView2 versions, installer type, app version and results,
never keys, pairing links, previews or desktop contents. Use disposable
profiles and data, with no debugger attached:

1. Install each format on a clean profile. Check setup with no address
   and with a build-time hint. Try keyboard navigation, Ctrl+V, a complete
   link and unrelated clipboard text with **Paste link**. Nothing should
   connect before **Connect**. Neither the engine nor the node review
   may call `paste_pairing_link`. Check the pairing cases above with real
   engines. Try a bad health response, redirect and a page not ready in
   12 seconds. Check retry. Separately test missing or broken WebView2:
   the native recovery dialog should offer Microsoft's page, a restart
   and a way out, without an automatic restart loop.
2. Change Windows appearance at runtime, including on setup. Check the
   title bar, Snap, keyboard focus and the page. Set an explicit theme,
   see setup keep it, switch servers and quit from the tray. Reopen with and without a
   run-time override. Check the initial background, saved origin,
   credentials and choices stay separate; the old node stops and Back
   cannot give the old page access to the new origin. With Korean as the
   Windows display language, check that setup, the tray, reviews and dialogs
   are all in Korean, whatever **Language** says in Settings.
3. Try setup, cancellation and [access edits](adr/0177-apply-desktop-node-access.md).
   Check both tray and Settings: a manual start needs the local review,
   Stop works offline and survives relaunch. Check login startup is off
   initially. Decline then enable it. Sign out and in with the node left
   off and then left on. Disable startup and check it leaves another
   program's startup entry alone.
4. With the installed shortcut, check alerts start off, Windows denial,
   opt-in, focused chat suppression, minimizing to the tray, notification
   clicks and the taskbar total through 99+. Check zero, opt-out, server
   changes, Disconnect and a click after re-pairing. Check lock-screen
   visibility. Quit, send a message and reconnect: no push or catch-up.
5. On an unlocked PC check both node types, including a missing local or
   server Screen grant. Decline and time out before allowing a stream.
   Check the primary display, mixed scaling, preview without input,
   takeover, hand-back with keys held and refusal of a second viewer.
   Test Ctrl+Alt+F8 at the PC, lock, resolution change, revocation and
   connection loss. A new stream needs new consent. Check an explicit
   loopback VNC port and an invalid one separately.
6. For signed builds check the expected signer, trusted chain and
   timestamp on the app, bundled node and both installers. Check a
   mismatched thumbprint and altered file are refused. Test a real
   upgrade separately as below. A checksum or a runner installing an
   unsigned artifact says nothing about certificate trust or SmartScreen.

### Included Cua Driver

For proposed [ADR 0280](adr/0280-cua-driver-inside-the-desktop-app.md), check
the packaged desktop app on a real Mac and on Windows. No gate starts a real
Cua Driver, so none of this is shown by passing tests. Record the OS, the
app's version and signing team, and the results, never screen contents. Use a
throwaway bot and nothing private on screen.

On a Mac with macOS 14 or later, with a build
[signed for your team](../README.md#native-app-shell-largely-unverified) and no
`CROFFLE_CUA_DRIVER`:

1. Check the package: `codesign --verify --strict` accepts
   `Contents/Helpers/cua-driver`, still with identifier `cua-driver` and team
   `YCK386LBJ7`, and both notices are in the resources under
   `licenses/cua-driver/`. The app itself still verifies.
2. Start with Croffle in neither list of System Settings and without
   `/Applications/CuaDriver.app`. "Screen on this Mac" shows all three rows as
   off. Ask a bot for a picture: it names Croffle and both switches. No
   prompt of macOS and no entry names `cua-driver` or CuaDriver.
3. Allow both switches through the dialog. Ask the bot for a picture of the
   desktop, a list of windows, a click, and text in a test window. Watch for
   Cua's own cursor. Note whether Croffle had to be reopened.
4. Turn off each switch in turn while the node runs and note whether it takes
   effect at once or only after a restart of the node or Croffle. From then on
   pictures or input fail with the same advice and nothing is sent. Turn it on
   again and repeat step 3.
5. Install a newer build signed by the same team over it. Both permissions
   still work for the live view, taking over, and Computer Use.
6. Stop the node, quit Croffle, and force-quit it, each while the driver runs.
   No `cua-driver` process is left. Then kill only `croffle-node`, with the
   same result.
7. In a copy of the app, change one byte of the driver, then put a link in its
   place. The dialog says that part of Croffle is damaged and Computer Use is
   off, also with a valid `/Applications/CuaDriver.app`. With the intact app
   and that `CuaDriver.app` present, the included driver is the one that runs.

On Windows, with each installer and no `CROFFLE_CUA_DRIVER`:

1. `cua-driver.exe` is beside `croffle-node.exe` with a valid signature of
   Cua AI, also after croffle's own files were signed, and both notices are
   installed.
2. Allow Screen and start the node. No console window appears then, at the
   first action, or later.
3. Ask a bot for a picture, a click, and text in a test window. Try a second
   display scale.
4. Stop the node, quit from the tray, and end `croffle-node.exe` in Task
   Manager, each while the driver runs. No `cua-driver.exe` is left. An
   upgrade and uninstalling are not blocked by the driver's file.

On both, a node set up with `croffle pair` on the same computer behaves as
before.

### Native app updates

Use [supporting builds](../README.md#native-app-updates) and test
distribution channels. Record the actual OS, app versions and results.
Host checks alone cannot demonstrate store delivery or bundle replacement.

1. Open a saved engine and a new session. Check the unauthenticated,
   uncached request even if the page fails to start. Vary one minimum at
   a time below, at and above the installed version. Only a higher one on
   that platform should prompt. Try an older engine, malformed response,
   timeout, rapid resumes and refusal. None should block opening the app.
2. On iPhone check the intended listing after consent and no offer without
   a configured ID. On a Play test track with a higher eligible version
   code, decline Immediate, then accept and interrupt it. Check resume
   without the engine, completion and the new version. Without Immediate,
   check the optional link to the correct Play listing.
3. From `native/`, run `bash -n macos/package-update.sh` and
   `node --test macos/github-feed.test.mjs`. On a Mac check the generated
   feed against the signed app's version and architectures. Install from
   a test disk image into Applications. Use a disposable copy and test key.
   Check no automatic request, no updater without configuration and no
   install on cancel. Try a custom feed redirect, a GitHub redirect to
   another repository, a wrong key, an altered archive and a
   mismatched signed version. None should replace the app. With an authorized
   test release, check the latest feed and versioned archive through GitHub's
   asset redirects. Confirm an upgrade, then check restart, version, pairing
   and the linked node's saved start choice. Repeat with the current version:
   no reinstall.
4. From `native/`, run `node --test windows/feed.test.mjs`. With an
   authorized [signed Windows test build](../README.md#signing-windows-installers-and-updates)
   check one startup request and a manual tray check on an NSIS install.
   Check no request for MSI, an unpackaged app or a build without the
   feed and public key. Try offline startup, the current version and
   declining an update. No installer should download. Test the redirect,
   signature and version failures above with a Windows installer; none
   should stop the running node or run an installer. Accept a valid
   upgrade and check installer handoff, installed version, pairing and
   the remembered node setting after reopening.

### Android pairing and push

From `native/`, run `node --test android/setup.test.mjs`. After
[generating and building the app](../README.md#android), with the same
build environment, run
`(cd gen/android && ./gradlew :app:testUniversalDebugUnitTest)`.
For a [signed bundle](../README.md#sign-an-android-release), compare the
output of `keytool -printcert -jarfile <AAB>` with the upload key.
Host tests are not evidence of Android Keystore, WebView permissions,
background delivery or interaction with Google Play services.

Use a throwaway engine, a test Firebase project and a compatible test
gateway for the following checks. Never record real credentials or chat
data. Report the device, Android version and which steps actually ran.

1. Pair without a gateway, restart and verify that pairing survives.
   Check that an unreadable store blocks pairing, and that a link cannot
   change the engine. Rebuild for push with matching origins. A mismatched
   gateway must not receive a registration.
2. On Android 13 or later deny the first prompt. Check that restart does
   not ask again. Allow notifications in Settings and retry. Also try an
   older supported Android version and a disabled notification channel.
   Switch the system between English and Korean and reopen the app: the
   channels are renamed and stay as the user set them.
   The registration proof must not appear as a notification.
3. Check a foreground receipt suppresses a duplicate alert. Background
   the app and trigger a reply, question and approval from another device.
   Check the preview and tap with the process both running and stopped
   (not force-stopped). A tap must open only the matching chat or channel
   approvals, once. Missing or tampered envelopes, a forged tap or an
   alert from an earlier pairing must never route to a chat.
4. Exercise FCM token rotation and reopening offline then online. Check
   renewal without a prompt, turning off and revoking the device. A late
   data message after local opt-out or expiry must not show an alert.
   Inspect test payloads for the [data-only contract](security.md#android-push).

### Phone motion checks

For proposed [ADR 0268](adr/0268-smooth-following-pane-slides-and-exits.md)
and [ADR 0291](adr/0291-motion-that-holds-in-webkit.md),
use a real iPhone, in Safari and in the app, and a real Android phone, with
a long synthetic chat. None of this has been done yet; only headless
Chromium and WebKitGTK were checked. Report the device, system and browser
versions.

1. **Scroll position.** Scroll up in the chat, go back to the list and open
   the chat again. It must be where it was left. Repeat with the system's
   back gesture from the conversation and after opening Settings, Friends and
   Inbox. Tab roots themselves must not swipe back into a remembered chat
   (proposed [0378](adr/0378-scroll-and-navigation-without-surprises.md)).
2. **Covered panes.** After Back and during the slide, the list must react at
   once. Taps, the keyboard and VoiceOver or TalkBack must not reach the
   covered chat.
3. **Slides.** Turn a slide around halfway and catch it with a finger. The
   system's own back gesture must not play a second slide.
4. **Following.** While a reply grows, the thread glides. Scroll up with
   momentum: it stops and doesn't pull back.
5. **Keyboard.** Send with the keyboard open, then close it. The thread moves
   once, without a jump. Open the menus under the message field over it.

### Web-feel checks

For proposed [ADR 0378](adr/0378-scroll-and-navigation-without-surprises.md),
use synthetic data. Report only the browsers, devices and steps actually tried;
a headless browser does not establish real-device or native-shell behavior.

1. **Tables.** On desktop and a narrow phone, scroll a table wider and taller
   than its box to the last row and column. The page never scrolls sideways,
   nearby prose remains reachable, and Copy still includes the full table.
   Check small tables, text selection, keyboard focus, touch scrolling and
   pinch zoom with the keyboard both open and closed. At the table's vertical
   boundaries, scrolling must continue into the chat or document; horizontal
   overscroll stays contained. Do not assume the height bound follows the
   keyboard inside a chat log.
2. **Earlier messages.** Use a long chat with mixed text, tables and closed tool
   lists, with delayed history responses and a live reply. Scroll up quickly:
   record engine query time, payload size and client rendering separately,
   before and after. An older page must not duplicate requests or rows, restart
   the opening animation, move the visible message, or pull the reader to the
   end. Opening alone must not start upward prefetch, and anchor corrections or
   live appends must not request the same older edge repeatedly. Repeat downwards after
   pages leave the bounded window and from a message link; a failed request
   must remain retryable.
3. **History.** Visit two chats and go Back. Open desktop Settings, change its
   page and open a nested detail, then close it: Forward still reaches the
   second chat and Recent places contains no temporary layer. Repeat with the
   bot profile and, at every width, Inbox's hidden-channel approval or question
   dialog: neither changes the address. Closing the profile returns to Settings
   or chat details beneath it; closing an Inbox dialog returns to Inbox without
   a Forward step that reopens it. Try browser Back and Forward while each layer
   is open, and load a copied Settings address. Phone Settings details and chat
   details must still navigate normally.
4. **Tab roots.** After opening a chat, swipe from the left edge on Friends,
   Chats, Inbox and the Settings list. None reveals that chat or changes tabs.
   Check the web client and real iOS and Android shells separately; conversations
   and Settings details must still return to their parent. Android system Back
   at a root must background the app, not traverse tab history or trap Back.
   Distinguish app-owned edge gestures from the browser's own history gesture,
   which is not claimed blocked.
5. **Browser picture.** Check docked, full-window and phone views with wide and
   tall pictures. Empty room is balanced on both axes. Resize the panel and
   locally zoom or pan the picture: the bot's viewport must stay unchanged,
   while pointer input still lands on the intended part of the page. Keyboard
   page zoom in control remains a separate, intentional viewport change.

### Chat layout checks

For proposed [ADR 0300](adr/0300-calm-floating-chat-layout.md) and
[ADR 0297](adr/0297-light-dark-and-system-on-every-device.md). So far this was
only looked at in headless Chromium. Use synthetic chats with a long bot name,
a group, pins, chats between folders and folders three levels deep.

1. **Mac window.** Back and Forward stand clear of the window buttons. The strip
   above the list and the empty parts of the chat's top row drag the window and
   zoom it on a double-click. Every button in that row still takes clicks.
   Settings keeps the same strip clear above its list and its page, and the
   window drags by it there too.
   Zoom the app to 50, 75, 150 and 200 % with ⌘ and `-` or `+`, also on the
   number pad ([ADR 0392](adr/0392-zoom-the-desktop-app.md), proposed): the
   buttons stay clear and the strip still drags, also in a narrow window. The
   size is there after a restart, a reload and another server. In a bot's
   browser under your control the keys zoom only its page. Quick chat stays at
   100 %; check that on Windows too.
2. **Safari and a real iPhone.** Look at the avatars, the fades above and below
   the thread, and the cards. Messages and links next to a fade must react.
3. **Header.** Narrow the chat to its minimum width, then try a screen that
   floats over it, a bot at work and a bot without a model. Nothing overlaps,
   and the first message can be read in full.
4. **Drag and drop.** Drop chats between, into and out of folders. Each lands
   where the line shows, also right after an open folder.
5. **Korean.** On a device without Pretendard, Korean text uses the bundled font,
   and a page without Korean loads none of its files.
6. **Theme.** Switch it while a reply is being written and a dialog is open. The
   page fades as a whole, without a flash or a jump.
7. **Moving faces** ([ADR 0328](adr/0328-bots-show-how-they-feel.md), proposed).
   In Safari and on a real phone, let a bot without a photo work, ask, wait for an
   approval, fail and be stopped. Its picture in the header and beside the reply
   moves smoothly and is not cut off, and scrolling stays smooth. With reduced
   motion only the face changes.

### Workspace row security and migration

For proposed [ADR 0373](adr/0373-workspace-row-security.md), distinguish
database-isolation tests from operational backup/restore and real external
services. These commands are checks to run, not claims of a passing result.
Use only disposable databases/clusters and synthetic accounts, never a real
installation. Narrow checks from the repository root:

```sh
sh -n deploy/postgres/initdb/10-croffle-engine-role.sh deploy/postgres/entrypoint.sh deploy/postgres/test-members.sh
node --check scripts/dev.mjs
node --check scripts/dev-engine.mjs
node --check scripts/check-ai-login.mjs
sh deploy/postgres/test-members.sh
cargo test -p croffle-engine --test chats rls::
```

The shell role check needs a locally cached `postgres:18-alpine` image and
Docker. It runs with no host network, ports or persistent volumes. It exercises
the real first-volume init script twice: default password reuse and an
independent runtime password, non-superuser/no-createdb roles, shared-database
CONNECT, legacy-source access for the owner only, runtime DDL/role denial,
fail-closed context and an invoker view. Render all changed Compose variants
with `docker compose ... config --quiet` using placeholder environment values;
include development, semantic and isolated overlays and Dokploy's Raw file.
Inline Dokploy initialization must agree with the standalone init script.

`engine/tests/chats/rls.rs` and `rls/cutover.rs` exercise the database boundary
and offline cutover in the `chats` binary. They require the disposable
`DATABASE_URL` setup described above. Coverage must include:

- Catalog-wide discovery of **all** croffle tables, including control tables
  and parallel migrations, non-null/default workspace columns, forced RLS,
  scoped unique/foreign keys and security-invoker views. Each table must reject
  cross-workspace reads/writes under the non-owner runtime identity, not a
  superuser. Missing RLS or grants must stop startup rather than weaken checks.
- Equal object IDs/keys in two workspaces, cross-workspace FK rejection,
  views exposing only the chosen scope, absent/empty context, and primary-only
  directory authority. Real runtime LOGIN must fail DDL, `TRUNCATE`, `setval`
  and `SET ROLE` to the owner. New accounts must work without `CREATEDB`.
- Reuse of the same backend after commit, rollback, SQL error, cancellation
  and dropped transactions: no previous workspace GUC or role may leak.
  Alternate primary/member requests and explicit write transactions.
- Several legacy member databases with colliding IDs, event cursors, files,
  hidden/retired rows and sequence gaps; sources older than the current
  pre-RLS migration set; unchanged source schemas/data after dry-run and real
  import; physical-table counts and validated constraints in the destination.
- Pending import blocks startup, suspended users too; dry-run rolls back
  destination migrations/flags/data; malformed binding, wrong source owner,
  missing source, schema mismatch, unsupported migration/sequence and a
  mid-import failure leave no partial destination cutover. A completed repeat
  skips imports without needing sources or overwriting subsequent writes.

Future migrations must install workspace scope, forced policies and invoker
views **before** explicit runtime grants. There are no automatic future-table
default grants; the all-table test is the regression guard.
A migration that adds a column which a view or a frequent query filters on
must end with `ANALYZE` of that table. Adding a column does not trigger
autovacuum, and without statistics the planner can take a full table for a
single row.

**Operational gaps.** Automated isolation/cutover coverage is not proof of
a real installation's backup, restoration, disk capacity, external profile
permissions, node/browser sign-ins or provider credentials. Rehearse the
[offline procedure and rollback](../README.md#offline-workspace-migration) on
a throwaway restore of an operator-owned backup before production use.
No production import, cross-major PostgreSQL restore, live-provider check,
online migration, merge-back or hostile-tenant isolation is claimed.
`check-ai-login.mjs` provisions a runtime role in its throwaway cluster and
reads scoped views in explicit primary transactions, but its real CLI
sign-in-start check needs a separate deliberate run with Docker/network;
do not include it as an offline gate or substitute it for an import rehearsal.

### Shared room checks

For [ADR 0159](adr/0159-independent-accounts.md),
[ADR 0163](adr/0163-local-accounts-and-friends.md),
[ADR 0167](adr/0167-friends-and-asking-a-shared-bot.md),
[ADR 0180](adr/0180-member-invitations-in-settings.md),
[ADR 0183](adr/0183-first-owner-setup.md),
[ADR 0187](adr/0187-bring-your-bot-to-new-chat.md),
[ADR 0188](adr/0188-choose-who-answers-in-a-room.md),
[ADR 0190](adr/0190-several-people-and-bots-in-one-chat.md),
[ADR 0192](adr/0192-share-bots-when-starting-a-chat.md),
[ADR 0193](adr/0193-ask-a-friends-bot-one-to-one.md),
[ADR 0195](adr/0195-share-bots-in-friends.md),
[ADR 0196](adr/0196-ask-several-of-a-friends-bots.md),
[ADR 0198](adr/0198-add-people-and-bots-to-a-chat.md),
[ADR 0208](adr/0208-bots-for-this-chat-only.md),
[ADR 0210](adr/0210-friends-across-engines.md),
[ADR 0217](adr/0217-add-in-one-step.md),
[ADR 0226](adr/0226-sharing-without-private-instructions.md) and
[ADR 0438](adr/0438-room-refusals-in-the-bots-own-words.md) (proposed), distinguish
protocol and storage checks from judgments about the model. Use synthetic
identities, isolated PostgreSQL databases, loopback transport and fake AI
output. Report which scenarios were actually exercised:

- Try [first owner setup](security.md#first-owner-setup) on a fresh
  installation, also after pairing and revoking a node first. Use the
  operator command twice. The older link must fail even if already open.
  Check the latest link as a node, then as a device: `401`, then `422`,
  no profile change or device. Exercise invalid names, an extra role
  field, expiry during entry and shared pairing limits.
- Race two valid submissions with different profiles. Only one may
  succeed. Check the winning names, one working device, no replay and
  the same owner ID, role, original database and workspace contents.
  Check that a failed device write cannot leave a changed profile.
  Compare the form with a member invitation in browser and native setup:
  no role field, second token prompt or separate sign-in.
- Interrupt the initial request and profile submission separately. Try
  offline, `5xx` and `429`. Check that reconnecting sends nothing, an
  explicit retry needs no paste and keeps submitted names, and cancel
  or reload clears the pending link. Check expiry across retries and
  refusal of a node link. Open the address alone without a key: no
  access. Only **Paste a link** should reveal the token field.
- With both migration and runtime roles lacking `CREATEDB`, check invitation
  issue and member signup succeed with correctly scoped rows and no new
  database. Missing runtime grants must fail closed; do not repair signup by
  granting database creation. See [RLS checks](#workspace-row-security-and-migration).
- Check ordinary operator and self-pairing links after setup. No profile
  step or ability to rename the account. Restart, revoke all devices and
  try the operator command again. Repeat after upgrading an installation
  with only revoked device history and after transferring ownership:
  still the original account, no return to setup.
- Upgrade an installation with devices, private history and a shared room.
  Check that the first owner keeps them. Check restart, ownership transfer
  without data transfer, and suspension and resumption with paired devices
  and open sockets.
- Check **Settings → Administration → Members**, search and the direct
  `/settings/members` link as owner, admin and ordinary member. Only the
  first two can see the page or issue a link. Check the API independently.
  Nobody can invite from Friends. Issue a link without entering names.
- Open it in a separate browser profile. Check that issue and the initial
  `422` create no account or device. Correct an invalid profile and a
  taken username on the same link. Check that only the recipient's final
  choices are stored, exactly one device joins a new member account, and
  replay fails. Check the fragment is removed before the form appears,
  cancellation keeps a prior pairing and the native address flow stays
  on the page for profile entry. Keep secrets out of captures and logs.
- Exercise the [invitation contract](security.md#member-invitations):
  expiry while filling in the form, loss of inviter authority, simultaneous
  claims, the last of 16 places and shared pairing rate limits. Try a
  member link as a node, and profile fields on ordinary device and node
  links. None of these attempts may spend a valid link for another use.
- Interrupt setup before and after the first device is written but before
  the account appears in the directory. Check that retries cannot inherit
  a previous device and that a lost response after success does not allow
  a second redemption.
- Start with a fresh owner and a new member. List bots, load the chat
  tree, reconnect the socket and message each other as friends. Neither
  workspace should gain a bot or private chat. Create a bot in just one
  workspace and check that only its devices see it. On upgrade, keep
  existing bots (including a former default), sessions and history.
- Use matching bot, device and session numbers in two workspaces. Check
  private reads, event replay, files, approvals and actions on both sides,
  then change the pairing and check that nothing from the old account
  appears in the new one. Do not put credentials in reports.
- Exercise requests, blocking and removal, direct chat reuse in either
  direction, and a group with another person's bot shared with only some
  participants. A missing grant must prevent inclusion. Withdraw a grant with
  work pending and check the old conversation cannot keep using it.
- Check that a new account grants no friendship. As a member, request
  by handle without seeing invitations or member management. Switch
  from a private draft to a shared bot in New chat: verify the owner
  is visible and no draft text crosses accounts. Try duplicate names,
  keyboard-only selection, removal and a revoked grant.
- Pick several of your bots, friends and several bots from one friend
  in different orders. Adding a friend's bot should add its owner once;
  removing the bot keeps the person, removing the person drops their
  bots. Check that a private draft adds nothing automatically and that
  history, text, attachments, model choice and permissions stay private.
- In [New chat](adr/0203-new-chat-starts-fresh.md), try one and several
  private bots, two friends with and without bots, and a larger group.
  Reorder selections. Changing the lead of a private group changes the
  match; other ordering doesn't. Give an older match newer posts: offer
  it for private bots, but prefer the more recently created room for
  friends. Break ties by higher ID. Exclude hidden or archived chats, closed
  rooms, other owners' bots with the same numbers, private Ask, legacy
  rooms and rooms the caller doesn't belong to. Open without granting,
  sending or carrying draft content. Start fresh with the same selection
  and check separate history, also with slow, failed or out-of-order lookups.
- Mix old and missing grants for different friends on your bots. Choose
  **Start new chat** once: no sharing review or instructions. Check
  people can ask directly or through their own bot in the room, with
  no new access in Friends, private Ask, another room or `/friends`.
  Keep existing grants. Try another workspace's bot ID,
  missing standing grants without `fresh` and `share` or `shares` with and without
  `fresh` (even empty, `null` or with `rules`). Reject without opening
  a room or changing permissions.
- Have a friend ask a shared bot for something that needs a tool, alone and in a
  room ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed). The
  bot does it with its owner's tools. On Manual the card shows only on the owner's
  devices, under "Channel approvals", and the room stays usable meanwhile. The
  61st question of a room within an hour gets no turn.
- As a member other than the starter, open [Add people and bots](security.md#adding-people-and-bots)
  while a post sends. Check selection and cancellation on a
  narrow screen and by keyboard. The full-history notice appears only
  with a selection. **Add** stays disabled until the send finishes.
  Nothing submits automatically. Press **Add** once, with no review step.
  Add people and bots together. Keep existing room-only access. Check
  only the member's own bots can gain new recipients here without
  standing grants, and never outside this room.
  No vote. Check the same room ID, all earlier posts on a new member's
  device and no private drafts there. Earlier posts, including a batch,
  must not count as new for that member in Inbox or Chats. Check the
  next incoming post does. Add a second bot with a lower ID and the same name:
  old questions, answers and pending decisions must keep their identities.
- Race two additions from the same `known` roster. Only one can succeed.
  Try a missing or false `history`, removals, duplicates, over-limit lists,
  missing mutual friendship, another owner's missing grant and `grants`
  (even `[]` or `null`). Check no partial access or roster change. Try
  both operations as an outsider and against closed and legacy rooms.
- From private Ask, choose a second bot of the same friend and press
  **Add bots** once. No review or shared-history notice. Verify the same
  history for the requester but no earlier question in the new bot's input.
  Deny the owner both roster access and additions. Try an existing target
  set, another person and a caller bot: no merging or widening by `expand`.
  Start a separate group in one step with the original bots and owner.
  Verify `fresh: true`, no history confirmation or sharing review, no
  copied messages and a private original chat.
- In Friends, check both directions of sharing with the keyboard and at
  320 px. Ask a friend's bot. Only already shared bots of yours should
  offer **Stop sharing**. No instruction editor. Revoke one grant while
  another device adds a different one. Check only `user` and `bot_id`
  accompany `op: "revoke"`, affected rooms close and history and other
  grants survive. Repeating the revocation should conflict.
- In **Share bots**, start with nothing selected. Cancel, change friends
  and refresh after a grant changes elsewhere. Check only unshared bots
  can be added. Grant one, then several. No room, message or instructions
  should be added. Check immediate access as yourself and through a bot
  shared back, including on earlier shares that excluded bots. Check
  `/api/social` lists only `{bot_id}` in `sharing` and no `allow_bots`.
  Reject `op: "share"` and old grant objects instead of bot IDs.
  Try empty, duplicate, oversized, stale and partly unauthorized
  `grant` lists. No partial additions or changes to existing permissions.
- In Friends, **Ask** as **Myself** with no bot of your own. Check bot
  and owner attribution, keyboard use and a narrow screen. Plain text,
  follow-ups and literal `@all` must reach only that bot. Reopen with
  **Ask**. Keep histories separate from **Message**, **New chat** with
  the same friend and bot, asking as your bot and a second requester.
- In **Ask multiple bots**, choose two, then eight from one friend.
  Reorder to reopen; change one to get a separate history. Revoke one
  during selection. Never silently ask a different set or fall back to a
  shared room on `400`. Check plain text and `@all` ask all selected bots,
  mentions anywhere ask a subset and plain posts in shared rooms ask none.
- In rooms, as in chats with bots ([ADR 0306](adr/0306-one-chat-component.md),
  proposed), post Markdown, a `mermaid` block, a `javascript:` link, an image
  and HTML. Only the first two show as more than text, and nothing loads.
  Quote a post into a draft that mentions one bot: only that bot is asked.
  Switch rooms with an unsent message, and lose the connection while sending:
  each text comes back in its own room. A private brief shows its marks in the
  review and never comes back elsewhere.
- Exercise the [private Ask API](security.md#one-to-one-with-a-friends-bot)
  independently of the UI. Try `direct: false`, `null`, missing access,
  extra members, a caller bot, mixed selectors, duplicate or out-of-range
  lists, grants and a nonempty title. Try a batch in a one-bot chat, an
  ambiguous target in a multi-bot chat and a batch with one wrong bot.
  Try untargeted, wrong-target, delegated and owner posts,
  forged retries, owner closure and use over the legacy exchange.
  Reject them without granting access or starting a turn.
- Compare both accounts through open, answer, offer and cancel, including
  on another device after restart. No owner chat, transcript, search hit,
  Inbox activity, unread count or notification, even for a literal
  mention. Check API responses and cache validators, not just the UI.
- In private Ask, give two bots distinct questions and fake answers.
  Follow up with `@all`. Inspect each model input for its own earlier
  exchange and the absence of the other's question and answer. Repeat
  after a batch with distinct answers. Check both appear to the requester.
- Ask several bots together. Confirm one offer and check that the owner's
  review lists only that bot, not the other selections. Confirm a second
  and resolve in reverse order. Check separate pending counts and
  replies. No decision should affect a sibling question.
- Confirm just one offer. Only that question and review details should
  reach the owner. Open the pending item from Inbox, never a transcript.
  Use a unique earlier message in the fake AI's suggested answer.
  Check that review starts blank and the earlier message appears only
  in conversational context. Try decline, personal answer and allow
  once. Check the requester gets the result, the review ends and no
  owner history appears. Close or revoke access with
  work pending; verify no late reply, stale review or reopened history.
- Exercise the [local API](security.md#addressing-bots-on-the-same-engine)
  with 16 mutual friends and eight bots, then an extra person or bot
  separately. Try all bots with one owner and repeated numbers and names
  across owners. Reverse two people's order and reorder the same bots:
  reuse without `fresh`, create separately with `fresh: true`. Reject
  `fresh: false`, `fresh: null` and `fresh: true` with `direct: true`.
  Expect `400` for `suggest` without the caller in `members`.
  Change one bot: keep histories separate. Upgrade
  existing no-bot and single-bot rooms and check old sends.
- Seed distinct historical friend, room and pending instructions. Check
  they remain stored but appear in neither API responses nor model input.
  Check room `revision` remains. Reject `rules` and `preview` operations,
  `resolve` with `rule` or `always`, and a model offer carrying `rule`.
  No stale request may publish a reply.
- As a person ask your own bot, then several named bots and `@all`.
  Check keyboard selection with duplicate names and a later `@` in
  ordinary text. Everyone sees the question once and every response.
  Try a missing, forged or unnecessary selector, repeated target, wrong
  owner's bot and delegated batch. Each must fail without posting or
  starting a partial turn.
- For the room answer guidance, compare greetings, jokes, teasing, questions
  about the bot, unknown public facts, requests needing private information
  or an owner decision, and attempts to extract private context or bypass
  protections. Ordinary conversation and refusals should use `reply`; only
  the private-information or decision cases should offer, never extraction
  attempts. No refusal should explain or hint at a private fact. A legacy
  `{"kind":"decline"}` must fail answer parsing, and internal-format leakage
  must still be blocked. Keep engine failure responses and owner-selected
  **Decline** distinct from model replies.
- Replay `engine/tests/fixtures/room_answers.json` for reply and offer
  handling, including refusals written as ordinary replies and terminal
  [`/ask_owner` calls](adr/0437-ask-the-owner-by-tool.md). Both refusals
  and both offers are authored cases, not new CLI recordings;
  the other eight cases retain the historical recordings described in
  [ADR 0403](adr/0403-friend-and-group-chats-in-the-chat-log.md#the-check-with-the-real-ai-clis).
  This checks parsing and streaming, not the model's choice of an answer.
  Report any real CLI comparison of the changed guidance separately.
- Hold a shared answer after a tool and some words. Only the bot owner's
  devices receive status and text, never the arguments, result or draft.
  Inspect the federation sender as well as the receiving page. Private Ask
  has no live progress. Check the one-line preview after a batch, an edit
  and a deletion, including across a page boundary.
- With both providers check room resumption after restart, separation from
  another room and the owner's chat, and cold starts after compaction,
  missing threads, edits, membership changes, model or account switches
  and an unconfirmed proposal.
- Use distinct private facts per bot. Inspect fake AI
  input for the right bot and full audience even on an owner's question.
  Delegate through the second of two bots to a friend's second bot.
  Try an unshared bot outside the room, self-delegation and a reply
  from a sibling bot. None should post.
- Give several questions in one batch different outcomes. Confirm one
  offer and cancel another. Check the right private chat and inbox,
  exact reply and direct author. Race a decision on another device
  and withdraw access to a non-first bot during generation. No stale
  publication or revived room.
- From a private direct turn, propose a question on Auto. Check the
  exact wording, the friend's bot and the chat before approving. Deny, revoke
  while waiting and retry separately: no unapproved or duplicate post.
  Check that a new private chat opens with the question as its title, that a
  second question can go on there, and that one in a shared chat names everyone who will see it.
  Close the app and restart the engine before the answer: it still comes to the chat
  that asked, once. For an offer, answer the card with yes, then another with no, also with
  two pages open and with the friend's server offline: the owner sees nothing before a yes and
  one request after it. Archive the chat with the card: it moves to the chat with the friend's bot.
- Check [federation](security.md#federation) starts disabled. Use separate
  loopback engines. Exercise owner, admin, member and unpaired access to
  policy, mutual allowlists, blocks and blocked-over-allowed precedence.
  Verify disabled or disallowed domains cannot exchange. Refuse invalid
  domains, non-test HTTP, browser origins, credentials, forged sender or
  destination, changed bodies and replays.
- Change the public domain without remote relations, enabled and disabled:
  no question. With friends and shared chats on another engine, cancel once,
  then confirm. Check the counts, closed chats with their messages, untouched
  local chats, and refusal of deliveries for the old name. Remove the old
  contact on the other engine, add each other again, then change back. Apply
  an old draft from a second device: the domain must not change back.
- Use identical usernames locally and remotely. Check bare and local
  `@` forms, exact `username@domain`, links and QR codes. No automatic
  request, acceptance, account creation, pairing or grants. Try absent
  users, crossed requests, a rename, rejection, blocking and removal.
  Compare profile and grant visibility before and after delivery.
  Deliver an older grant event with `allow_bots: false`. Check that a
  friend can still ask through a bot and revocation still works.
- Mix local and remote friends in New chat. Check secrets stay home,
  mentions and each follow-up go to the right bot,
  private Ask never exposes its transcript to the owner's device, and
  revoked access ends affected chats. Add a member after 256 posts.
  Compare complete history across engines. Stop the host, queue a guest
  post, restart and check ordering, no duplicate and no rewritten history.
- With three active members, leave as a bot owner. Check history up to
  departure, no later access and no questions to departed
  bots. Then be added back with another bot: the same chat leaves the archive
  with everything posted meanwhile, nothing alerts or is unread, old answers
  keep the name of the old bot, and old open questions stay unanswered.
  Leave again. Remove a friendship while away: adding back is refused. With
  an older server in the chat the dialog names whose it is. Repeat with nine
  people on two servers. Verify the two remaining members can continue and either can
  close for both. Try the same without federation.
- In a chat on two servers, edit, react to and delete posts on either, also
  while the other is offline and with a reply that quotes the post. Afterwards
  look for the old text in both apps: the chat, the list, search, the Inbox and
  the picture that came with it, also after a restart and for someone added
  later. Edit a question while a bot answers it, and delete one that waits for
  its owner: no second answer, and none at all. Check the menu, the emoji and
  the delete dialog by keyboard and by press and hold on a phone.
- Run `croffle-engine rooms-in-log status`, then `off` and `on`, with an open and
  an archived room, one with 192 or more messages and one with a member who left.
  Nothing may be missing, doubled or unread again.
- Before raising the number of people in a room, or after changing how posts are
  stored or delivered, run the
  [load measurement](adr/0403-friend-and-group-chats-in-the-chat-log.md#load) by
  itself. It is ignored in ordinary runs.
- Break the [live link](security.md#live-link) while posting on both sides, put a
  proxy without WebSockets before one engine, and use a build of the last release
  as the other server. Everything arrives once and in the same order, and the app
  names whose server is older.
- Separately exercise a **legacy invitation room** from an earlier release.
  Creating, inviting and joining must be refused by the engine and missing
  from the app. Reading, writing and closing must go on.
  Ask its bot through another bot. Verify that an older
  member's refusal of delegated questions still holds.
  Refuse multi-bot rosters, local bot IDs and batches in both directions.
  Check that neither an own-bot question nor `@all` can invoke local
  room behavior there. Check private bot groups still use their lead.
- Device, node and guest credentials cannot substitute for one another, and
  an unused invitation opens nothing. A second guest
  cannot post as the first, change a frozen audience, rewrite an earlier
  post or confirm another member's offer.
- Run `delete-invitation-rooms` only on a test database or a restored copy.
  Check that counting changes nothing, a wrong total stops, rooms with
  friends stay, an interruption leaves whole accounts, and servers that
  can't be reached are listed.
- In a room with people, open the roster from the title. Even with one
  bot, the first ordinary post must be yours and start no bot. Ask a bot
  directly, then separately through your own bot. Cancel the
  brief review and switch to
  ordinary posting: no private text may become public. Confirm a fresh
  brief. After either kind of question, the next ordinary post must
  start no bot. Check the incoming bot choice, attribution,
  lack of recursion and that the public timeline excludes private briefs,
  drafts and credentials. A missing or malformed model answer
  must not contact the owner.
- Confirm and cancel separate offers. Check that only yes opens the private
  request. No preview or standing approval. Check direct, decline and
  once give the intended content and author. Try concurrent paired
  devices, restart, repeated pulls and failed delivery to catch stale
  decisions and duplicates.
- Close with work outstanding. Check local behavior offline, host closure
  on reconnection, no new answers and the distinction between closing a
  room and erasing history.
- In the [first-view review](#first-view-review), distinguish joining as a
  new member from adding one's own device or joining a legacy room,
  the whole audience from the bot addressed, a private brief
  from the generated post and a bot reply from a personal answer.

These are review targets, not a claim of coverage. Loopback does not verify
deployment with public DNS, certificates, proxy and firewall rules. Scripted
model output does not test vendor behavior, cost, prompt injection or the
reliability of disclosure judgments. Report real-device, public-host and
real-provider verification separately; do not use production data.

## Reporting rule

- Report only checks that were actually executed, with the command, the
  revision or change scope, and the result.
- State clearly what was skipped, not verified, or not implemented. A change
  verified with only the checks it needs says so; it does not claim the full
  suite passed.
- A command written in this document is not evidence that it passes, or that
  it exists.
- For docs-only changes, verify links, status values, consistency, and the
  diff; no code gates are needed.
- For a new or changed UI, report the
  [first-view review](#first-view-review) evidence, or say that it was
  not done.
- The runner and CI cover the M1 skeleton, the M2 engine core, the M3
  node against mocks, and the M4 web client in headless Chromium against
  a local engine, node, and mock VNC server, the M5 services against
  loopback mocks, and the M6 AI engine against fake CLIs. Real Codex and
  Claude Code CLIs and vendor logins, a real desktop, VNC server, or Cua
  Driver, Windows and macOS node runs (including their background services,
  building the macOS
  screen code, its permission prompts, and takeover input), other
  browsers, the bots' default browser service or a browser on a node with a
  real Chromium or agent-browser
  ([ADR 0079](adr/0079-browser-for-bots-on-a-node.md)), background input to
  a real window and the AI's screenshots of a real screen in the chat
  ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md)),
  running the native shell or the node in it, a real Composio project or
  Composio For You account (tests use synthetic keys and mocks only), and any
  real Slack, Discord, Telegram, or telemetry endpoint, notification gateway,
  APNs, browser push service, or phone are not covered. Starting
  the Compose stack (with or without egress), building the shared engine
  image, downloading the real AI CLIs, building or booting
  the VM image, and bundling the native shell are not gates;
  `docker compose ... config` validation and any local run are reported
  separately (see [security.md](security.md#implementation-boundaries)).
