# 0388 — Run only the checks a change needs

- Status: accepted
- Date: 2026-12-31
- Deciders: project owner
- Owner decision, 2026-12-31: during development, run only the tests and
  checks that the change needs. Run the full suite (`pnpm quality`, the full
  `cargo test`) only when deploying. When a change touches shared code, such
  as database migrations or protobuf and wire types, its tests also cover the
  affected dependents. The rules against faking or suppressing checks and on
  reporting only checks actually run stay. CI configuration and scripts stay
  unchanged.
- Drafted for this change and not approved individually: the examples of
  which checks a change needs and which dependents are affected in items 1
  and 2.

## Context

[AGENTS.md](../../AGENTS.md) pointed to
[docs/quality.md](../quality.md) for "the commands every change must pass"
and asked for the full test suite to be run once at the end of each unit of
work. `pnpm quality` runs 15 gates, among them every Rust and web test
against a throwaway PostgreSQL cluster, release builds and the end-to-end
demo. Only one `cargo test` may run at a time, also across parallel agents,
so a full run for every change slows all work in the repository. Most
changes touch one area, and its own tests answer whether the change works.

## Decision

1. **During development, a change runs the checks it needs.** That is the
   type check of what it touches (`cargo check` for Rust,
   `pnpm --dir web run typecheck` for the web app), format and lint where its
   files changed, and the tests that exercise the changed behavior. Examples:
   one engine test binary (`cargo test -p croffle-engine --test chats`), the
   unit tests of one crate (`cargo test -p croffle-node --lib`), or the web
   tests of the changed module. Docs-only changes need no code gates; links,
   status values, consistency and the diff are checked instead.
2. **Shared code includes its dependents.** When a change touches code that
   other parts depend on, its tests also cover those dependents. Examples:
   - a database migration: every engine test binary, since each test starts
     from a template built from all migrations, including the migration and
     upgrade tests (`cargo test -p croffle-engine`);
   - protobuf or other wire types: both sides of the wire, that is
     `cargo test -p croffle-proto` (byte fixtures), the engine and node tests
     that use the changed messages, and the web type check and wire tests.
3. **The full suite runs when deploying.** `pnpm quality` and the full
   `cargo test` are run before a deployment, not for every change or commit.
4. **Unchanged:**
   - no check is faked, skipped, or suppressed, and no threshold is lowered
     to make a change pass;
   - only checks actually run are reported, with the command and the result,
     and what was not run is named;
   - only one `cargo test` runs at a time, also across parallel agents;
   - a new or changed UI still gets the
     [first-view review](../quality.md#first-view-review);
   - CI configuration and scripts: the
     [quality workflow](../../.github/workflows/quality.yml) still runs
     `pnpm quality` for pushes to `main`, pull requests and manual runs.

This amends the verification rules in [AGENTS.md](../../AGENTS.md) and the
proposed [quality contract](../quality.md). It does not change the gates
themselves.

## Alternatives considered

- **The full gate for every change**, as AGENTS.md and the quality contract
  said before: replaced by the owner, since it slows development.
- **The full suite once at the end of each unit of work**, as AGENTS.md said
  before: replaced by the owner for the same reason.

## Consequences

- Development and local commits are faster; parallel agents wait less for
  each other's `cargo test`.
- A local commit no longer implies that the full suite passed. Its report
  names the checks that ran.
- A regression outside the areas a change was tested in can surface only
  when deploying or in CI. Covering the dependents of shared code limits
  this for migrations and wire types.
- Pushing, releasing and deploying still need the owner's explicit approval
  (AGENTS.md). Nothing in the code, the runner or CI changes.

## Open questions

- What exactly counts as deploying (for example a release, an update of a
  running engine, or a push to `main`) is not defined further. CI still runs
  the full gate on every push to `main` and every pull request.
