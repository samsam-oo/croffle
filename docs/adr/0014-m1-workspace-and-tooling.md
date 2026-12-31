# 0014 — M1 workspace layout and tooling

- Status: proposed
- Date: 2026-12-19
- Deciders: project owner
- Note (2026-12-27): [0228](0228-one-engine-image.md) (proposed)
  supersedes only the distroless engine base in item 8.
- Note: on 2026-12-19 the project owner approved the defaults marked
  "approved for M1" below as defaults for the M1 code. That approval
  does not accept this ADR, or any other ADR, as a whole. The owner also
  confirmed the shared schema licensing default and AGPL-3.0-or-later as
  the AGPL version.
- Note (2026-12-31): [0390](0390-test-on-the-deployed-postgresql-version.md)
  (proposed) supersedes only the CI PostgreSQL version in item 6.
- Note: item 7 describes the M1 stack. The Compose transport was later
  changed to plain HTTP by default with HTTPS as an option; see the
  proposed [0015](0015-local-network-transport-and-ingress.md).
- Note: items 1 and 9 describe M1. Since M4 the engine serves the built
  web UI and the workspace has a fourth member, `native/` (a Tauri shell);
  see the proposed
  [0018](0018-m4-app-client-shell-and-device-credentials.md).

## Context

Milestone M1 builds the foundation for the first demo: a runnable,
lint-enforced skeleton with an engine health check, a static web shell, a
minimal protobuf schema, a quality runner, and a local Compose stack. Auth,
pairing, bots, screen control, channels, push, telemetry, and any application
networking beyond `/healthz` are out of M1.

The accepted ADRs fix the stack ([0002](0002-engine-runtime.md),
[0003](0003-transport-and-wire-format.md), [0004](0004-database.md),
[0005](0005-client-app-and-ui-stack.md), [0006](0006-reverse-proxy-and-tls.md),
[0010](0010-licensing-and-contributions.md)) but not the workspace layout, the
codegen and migration tools, the wire validation rules, how the shared schema
is licensed, how TLS works locally, or how tests get a database. M1 needed
defaults for these. This ADR records them so they are not mistaken for
accepted decisions.

## Decision

Defaults used by the M1 code until the owner accepts or replaces them.

### Approved for M1 (2026-12-19)

1. **Workspace and tooling.** One Cargo workspace at the root (resolver 3,
   edition 2024, Rust 1.99.1) with the members `engine/` (`croffle-engine`),
   `node/` (`croffle-node`), and `proto/` (`croffle-proto`). The web app is
   the only pnpm workspace package, `web/` (Node 24; pnpm 12.14.0 pinned with
   `packageManager`). Compose and Caddy files live in `deploy/`, the quality
   runner in `scripts/`. `Cargo.lock` and `pnpm-lock.yaml` are committed and
   used in locked/frozen mode. TypeScript stays on 6.0 because
   `typescript-eslint`, needed for type-aware lint, does not support
   TypeScript 7 yet.
2. **Offline codegen.** Rust types come from Prost in a `build.rs` with a
   vendored `protoc`. TypeScript types come from a local, pinned Buf CLI and
   Protobuf-ES into `web/src/generated/`, which is not tracked; the web
   `dev`, `build`, `typecheck`, `test`, and `lint` scripts regenerate it.
   Buf's `postinstall` script is denied (`allowBuilds` in
   `pnpm-workspace.yaml`); the CLI runs from its platform binary package
   without it. No remote plugins, online codegen, or runtime fetches.
3. **Migrations.** SQLx with plain SQL migrations in `engine/migrations/`,
   embedded in the engine and applied at startup. The first migration,
   `0001_create_engine_schema.sql`, creates a private `croffle` schema and
   revokes `PUBLIC` privileges. Event storage is not designed yet, so there
   are no product tables.
4. **Engine boundary.** HTTP serves only `/healthz` with a database
   readiness check (`503` when unavailable), behind bounded request limits.
   Log levels apply to the engine's own logs only. The engine talks to a
   local, private PostgreSQL without TLS. Limits are listed in
   [security.md](../security.md#implementation-boundaries).
5. **Wire defaults.** For `croffle-proto` (`proto/croffle/v1/envelope.proto`,
   package `croffle.v1`), the Rust `decode_envelope` and `encode_envelope`
   accept only canonical encodings (no unknown fields; a re-encoded message
   must match the input length), reject input over 64 KiB before parsing,
   and require a payload, a nonzero `Hello.protocol_version`, and chat text
   of 1 to 16 KiB UTF-8 bytes. The TypeScript code is generated standalone
   and used in M1 only by interoperability tests against shared byte vectors
   in `proto/testdata/`. To be revisited before a versioned network protocol
   is exposed ([0003](0003-transport-and-wire-format.md)).
6. **Ephemeral PostgreSQL for tests.** The quality runner creates a
   throwaway cluster with `initdb`/`pg_ctl`, listening only on a Unix socket
   in a private temporary directory (no TCP), exports `DATABASE_URL` only to
   `cargo test`, and deletes the cluster afterwards. Compose and local
   development use PostgreSQL 18; CI uses the PostgreSQL binaries
   preinstalled on the Ubuntu runner image, whatever their major version.
7. **Local TLS on loopback.** The Compose stack publishes only Caddy, on
   `127.0.0.1:8443`, with Caddy's internal CA (`tls internal`). The engine and
   PostgreSQL are not published. No public certificate is requested and
   nothing is deployed. This does not answer the certificate question in
   [0006](0006-reverse-proxy-and-tls.md).
8. **Images and credentials.** Local-only M1 uses version tags (PostgreSQL
   18, Caddy 2.11, Rust 1.99.1, Debian 13 distroless), not digest pins. The
   PostgreSQL bootstrap superuser and the engine role get separate,
   URL-safe random passwords, applied on first volume initialization. There
   is no production trust setup.
9. **Web served separately.** The web shell runs on the Vite dev server or as
   a static build. The engine does not serve the web assets yet, which
   [0005](0005-client-app-and-ui-stack.md) plans eventually. No Tauri shell
   or CLI is set up.
10. **Minimal offline node.** The node binary accepts only `--version` and
    rejects every other input until the node contract is designed. It has no
    dependencies, network access, or capabilities.
11. **Design-system defaults** for the proposed
    [0013](0013-design-system.md): its decided rules are implemented;
    optional stylelint is not used; the inline `style` allowlist is empty;
    the `eslint-disable` suppression budget is zero; the routines list is not
    placed in the layout. The app starts in the light theme; the dark toggle
    lasts for the session only, with no persistence or system preference
    detection. Tokens were seeded once from tweakcn's public "vercel" preset
    and then adjusted (details in [0013](0013-design-system.md)). `size-*` is
    reserved for icons; other boxes use `h-*`/`w-*`.
12. **Shared schema licensing** (confirmed by the owner, 2026-12-19).
    `proto/` and `web/` stay under the root AGPL-3.0 license. No shared code
    is linked into the Apache-2.0 node: it does not depend on `croffle-proto`
    or any other root-licensed code. Wire compatibility is proved by the
    shared byte vectors instead.
13. **AGPL version** (confirmed by the owner, 2026-12-19). The root, the
    engine, `proto/`, and `web/` are licensed under AGPL-3.0-or-later,
    clarifying the version policy of
    [0010](0010-licensing-and-contributions.md). The root `Cargo.toml` sets
    `license = "AGPL-3.0-or-later"` in `[workspace.package]`, inherited by
    `croffle-engine` and `croffle-proto`; the private `web/` package is
    covered by the root `LICENSE`. `croffle-node` stays `Apache-2.0`,
    declared explicitly with its own `node/LICENSE`, and links no
    root-licensed code.

## Alternatives considered

- Separate repositories or Cargo workspaces per app: not chosen; one
  workspace keeps one lockfile and one quality runner. Not evaluated in depth.
- Docker-based or embedded PostgreSQL packages for tests: not chosen; a local
  `initdb`/`pg_ctl` cluster needs no daemon, no TCP port, and no network.
- System `protoc` or remote Buf plugins: not chosen; they add an undeclared
  host dependency or a network service to the build.
- Committing generated code: not chosen; it can drift from the schema.
- An Apache-2.0 license or exception for shared schema code: not chosen by
  the owner (2026-12-19).
- AGPL-3.0-only: not chosen by the owner (2026-12-19); AGPL-3.0-or-later
  was confirmed instead.
- Accepting unknown protobuf fields: not chosen for M1; the compatibility
  policy is open.
- Defining event tables in the first migration: deferred until event storage
  is designed.
- TypeScript 7: not supported by `typescript-eslint` yet.
- Digest-pinned images: not chosen for a local-only stack.
- Serving the web assets from the engine in M1: not chosen; it would add
  routes beyond `/healthz`.
- Public ACME or DNS-01 certificates in the local stack: not chosen; they
  need public DNS or provider credentials.
- Persisted or system-preference theme selection: not chosen for M1.

## Consequences

- One command runs every gate for every app; see [quality.md](../quality.md).
  It needs PostgreSQL server binaries on the machine or CI runner.
- CI may test against a different PostgreSQL major version than Compose.
- The Apache-2.0 node cannot link the AGPL-3.0-or-later schema crate, so
  node-to-engine messaging needs its own node-side implementation of the
  wire format or a later licensing decision.
- The local stack's certificate is not trusted by browsers by default; it is
  for local checks only.
- Moving to an engine-served UI later adds routes and a new trust boundary
  for static assets.
- Nothing here changes an accepted ADR. The owner may replace any default.

## Open questions

- Acceptance of this ADR as a whole.
- Wire compatibility policy for unknown fields
  ([0003](0003-transport-and-wire-format.md)).
- When the engine starts serving the web assets
  ([0005](0005-client-app-and-ui-stack.md)).
- Certificate provisioning outside the local stack
  ([0006](0006-reverse-proxy-and-tls.md)).
- Placement of the routines list ([0013](0013-design-system.md)).
