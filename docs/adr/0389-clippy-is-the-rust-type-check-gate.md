# 0389 — Clippy is the Rust type check gate

- Status: accepted
- Date: 2026-12-31
- Deciders: project owner
- Owner decision, 2026-12-31: remove the gate "rust: type check"
  (`cargo check --workspace --all-targets --locked`) from
  `scripts/quality.sh`, because the Clippy gate with the same flags already
  type-checks everything. `cargo check` stays valid as a check during
  development.

## Context

`pnpm quality` ran `cargo clippy --workspace --all-targets --locked --
-D warnings` and later `cargo check --workspace --all-targets --locked`.
`cargo clippy` is `cargo check` with Clippy's compiler driver for the
workspace members: it runs the same front end, reports the same compiler
errors, and adds lints.

The two gates were compared before the removal, by reading the configuration:

- both select the same packages and targets, use the default features and
  the dev profile, and require the lockfile;
- both ran in the same script with the same environment and Rust toolchain;
- no code or build script in the workspace depends on `cfg(clippy)` or on
  Clippy running, so both see the same code.

Cargo keeps separate results for the workspace members of the two commands,
so the second gate checked them all again.

## Decision

1. **The Clippy gate is the lint and the type check for Rust.** The runner
   has no separate `cargo check` gate. It now has 14 gates; the web type
   check and every other gate stay.
2. **The two stay equivalent.** If the Clippy gate is ever narrowed (fewer
   packages, targets or features), the type check has to be covered another
   way.
3. **`cargo check` stays a development check**, as
   [0388](0388-run-only-the-checks-a-change-needs.md) says.

[0388](0388-run-only-the-checks-a-change-needs.md) mentions 15 gates and an
unchanged runner; that describes the time of that decision. Its rules on
which checks a change needs do not change.

## Alternatives considered

- **Keep both gates**: replaced by the owner, since the second one finds
  nothing the first does not.

## Consequences

- The full suite and CI skip one pass over the workspace. The time saved was
  not measured.
- A type error now fails the gate named "rust: lint and type check".
- Later gates have moved up by one number in the
  [gate table](../quality.md#gate-commands).
- As before, neither command covers code that is off by default
  (the node's `browser-service` feature) or for another operating system.

## Open questions

None yet.
