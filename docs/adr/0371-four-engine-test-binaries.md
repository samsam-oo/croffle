# 0371 — Four engine test binaries

- Status: proposed
- Date: 2026-12-31
- Note (2027-01-01): [0407](0407-run-the-rust-tests-with-nextest.md),
  proposed, replaces item 4 for `scripts/quality.sh`: nextest runs the tests
  of all binaries side by side.
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): split the one
  integration test binary of the engine into about four by area, to compile
  faster, without changing what the tests check. The engine crate is not split
  for now.
- Drafted for this change and not approved individually: which four areas, the
  shared directory, and everything else below.

## Context

All integration tests of the engine, about 105,000 lines, were one binary.
Changing one line of one test compiled all of them again: 16 seconds with
incremental compilation, and one compiler process of 2.8 GB, or 3.9 GB for a
clean build. Agents and people share the machines that build this.

## Decision

1. The tests are four binaries, each a directory in `engine/tests/`: `ai`,
   `chats`, `server` and `tools`.
   [The quality contract](../quality.md) says what belongs in each. Tests keep
   their names, `module::test`, and none is added, removed or changed.
2. What more than one of them uses is in `engine/tests/support/`, which has no
   tests. Each binary compiles it for itself, about 3,200 lines.
3. Each binary declares it `pub mod`, so the compiler does not take a helper
   that one binary leaves out for dead code. No lint is switched off. The
   price is that a helper nobody uses any more is not reported either.
4. `cargo test` runs the binaries one after another, as before. They share the
   migrated template database, whose lock already covers several processes.

## Alternatives considered

- **A crate for the shared helpers.** They use the engine, so the crate would
  depend on it and the engine's tests on the crate. Cargo builds such a crate
  for the unit tests too, which would then wait for the engine library instead
  of compiling beside it.
- **`allow(dead_code)` on the shared modules.** It hides unused private code
  as well, and the quality contract wants a reason for each exception.
- **Splitting the engine crate.** Put off by the owner. Its modules refer to
  each other in circles.

## Consequences

Measured on one 6-core machine with nothing else compiling, before and after:

- One line changed in a test: 16 s, now 4 to 6 s, with a compiler process of
  about 1.0 GB instead of 2.8 GB. A line in the shared helpers: 6 s.
- A clean build with its dependencies: 232 s, now 203 s.
- One line changed in the engine: no difference for all of its tests, about
  35 s, because the unit tests take the longest. Whoever needs one area alone
  can name it (`--test chats`), which took 19 s.
- All tests of the engine: 328 s, now 343 s, since each binary waits for its
  own slowest tests.
- The target directory grew from 5.8 to 6.2 GB after several rebuilds, and
  the four compilers together can use more memory at once than the one did:
  8.8 GB instead of 7.0 GB at the peak of a clean build.

A test that needs a helper of another area moves that helper to
`engine/tests/support/` first.

## Open questions

- Whether the unit tests, now the slowest step after a change to the engine,
  can be made faster without splitting the crate.
