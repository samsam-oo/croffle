# Quality contract

- Status: proposed
- Date: 2026-12-19

The gates below are implemented for the milestone M1 skeleton, the M2
engine core, and the M3 self-hosted node by one root runner and a GitHub
Actions workflow. The contract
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
| web UI and Tauri shell | React + Vite + TypeScript; Tauri v2 not set up yet | [ADR 0005](adr/0005-client-app-and-ui-stack.md) |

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
(except `PG_BINDIR`) at start.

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
| 10 | Tests, Rust (unit, PostgreSQL integration, WebSocket, AI adapter contract, wire interop, node link and screen relay, node program) | `cargo test --workspace --locked` |
| 11 | Tests, web (Vitest and design rule tests) | `pnpm --dir web run test` |
| 12 | Build, Rust release | `cargo build --workspace --release --locked` |
| 13 | Build, web | `pnpm --dir web run build` |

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
  tests run a real server on loopback. AI adapter tests run fake
  executables only; no test calls a real Codex or Claude Code CLI, logs
  in, or uses real credentials. Node link and screen relay tests
  (`nodes.rs`, `viewer.rs`) use mock nodes on loopback.
- **Node tests.** Unit tests in `node/src/` and integration tests in
  `node/tests/` (`cli.rs`, `client.rs`) run in gate 10. They use mock
  engines, a mock VNC server, and throwaway directories on loopback; the
  Computer Use tests run a fake `cua-driver` executable on Unix only. No
  test touches a real screen, VNC server, Cua Driver, or remote host. Both
  the engine and the node check the node wire format against the same
  byte fixtures, written separately into each side's tests.
- **Image tests (separate, not a gate).** `bash image/tests/run.sh` tests
  the node installer, the VM seed builder, and first-boot bundle
  verification offline with fake artifacts; `docker`, `curl`, `wget`, and
  `xorriso` are replaced by stubs that fail the run if called. It is not
  part of `pnpm quality` or CI in M3, and it needs no network. The image
  scripts have no format or lint gate.
- **CI.** [`.github/workflows/quality.yml`](../.github/workflows/quality.yml)
  runs `pnpm quality` on `ubuntu-24.04` for pushes to `main`, pull requests,
  and manual runs, with read-only `contents` permission. It uses the
  PostgreSQL binaries preinstalled on the runner image, so the major version
  may differ from the Compose stack. The workflow has not run on GitHub
  because nothing has been pushed.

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
  one conversation visible to every paired device, a key that cannot
  manage other or revoked devices, approval by a different active device,
  first-decision-wins races, and the risk classifier's allow and gate
  table, including bypass attempts. For M3 it means pending nodes, scope
  grants and withdrawals, revoked nodes and devices, scope intersection on
  both sides, root escapes in file paths, shell timeouts and output
  bounds, and malformed or oversized node frames.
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
- The runner and CI cover the M1 skeleton, the M2 engine core, and the M3
  node against mocks. Real AI CLIs, a real desktop, VNC server, or Cua
  Driver, Windows and macOS node runs, and a connected web client are not
  covered. Starting the Compose stack, building an opt-in AI CLI image,
  building or booting the VM image, and `bash image/tests/run.sh` are not
  gates; `docker compose ... config` validation, the image tests, and any
  local run are reported separately (see
  [security.md](security.md#implementation-boundaries)).
