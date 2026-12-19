# Quality contract

- Status: proposed
- Date: 2026-12-19

This is a skeleton. No application code, tooling, or CI exists yet, so none of
the gates below are implemented or enforced. Each section will be filled in
when the first code for that app lands, and the contract becomes binding once
the project owner accepts it.

## One standard for all apps

The same kinds of gates apply to every app. No app gets a weaker setup than
the others.

| App | Language / stack | Planned in |
|---|---|---|
| engine | Rust (axum) | [ADR 0002](adr/0002-engine-runtime.md) |
| node | not decided | [ADR 0001](adr/0001-product-scope-and-architecture.md) |
| web UI and Tauri shell | React + Vite, Tauri v2 | [ADR 0005](adr/0005-client-app-and-ui-stack.md) |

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

To be defined. The table lists gates, not commands; no command below exists
until it is filled in together with the code that implements it.

| Gate | engine | node | web UI |
|---|---|---|---|
| Format check | TBD | TBD | TBD |
| Lint | TBD | TBD | TBD |
| Type check | TBD | TBD | TBD |
| Unit tests | TBD | TBD | TBD |
| Integration tests | TBD | TBD | TBD |
| Build | TBD | TBD | TBD |
| Design-system lint (proposed, [ADR 0013](adr/0013-design-system.md)) | n/a | n/a | planned: `lint:design` (does not exist yet) |
| Run all required gates | TBD | TBD | TBD |

### Design-system lint (proposed)

Proposed in [ADR 0013](adr/0013-design-system.md), which the project owner
has not accepted yet. If accepted, the web UI gets an ESLint-based
design-system gate. A violation fails lint, and therefore fails the quality
gate and CI. The gate covers five groups:

1. ESLint with a Tailwind plugin (`eslint-plugin-better-tailwindcss` or
   `eslint-plugin-tailwindcss`; not chosen).
2. Tailwind class rules: no arbitrary values, only classes from the token
   scale, no conflicting or duplicate classes, canonical class order, and
   spacing limited to the agreed scale.
3. TSX rules: no raw hex, `rgb()`, or `hsl()` colors and no inline `style`
   colors or spacing.
4. Custom local ESLint rules where plugins cannot help, such as importing UI
   primitives only from the shared `ui/` package and no raw `<button>` or
   `<input>` in feature code.
5. Optional stylelint for the token CSS file only.

The gate would run in the root quality runner and in CI, like the other
gates. The planned command name is `lint:design`; it **does not exist yet**,
and neither does any rule set, runner, or CI job for it.

## Test principles

- A bug fix comes with a test that reproduces the bug.
- Tests are deterministic: time, randomness, and external services are
  injected or isolated.
- Integration tests that need a database use a real, isolated PostgreSQL
  instance, not a substitute ([ADR 0004](adr/0004-database.md)).
- Security behavior is tested explicitly: missing, expired, or revoked
  credentials, insufficient scopes, tampered input, and secrets leaking into
  logs or telemetry (see [security.md](security.md)).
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
