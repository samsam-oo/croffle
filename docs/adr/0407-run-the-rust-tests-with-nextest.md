# 0407 — Run the Rust tests with nextest

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner
- Owner direction, 2027-01-01 (summarized from Korean): run the Rust tests of
  `scripts/quality.sh` with cargo-nextest if everything passes and it is
  faster, keep documentation tests apart, and install a fixed version in CI.
- Drafted for this change and not approved individually: everything else
  below.

## Context

`cargo test` runs the test binaries one after another, so each of the four
engine binaries ([0371](0371-four-engine-test-binaries.md)) waits for its own
slowest tests while most CPUs are idle.

## Decision

1. The Rust test gate runs `cargo nextest run --workspace --locked
   --no-fail-fast`, then `cargo test --workspace --locked --doc`, since
   nextest runs no documentation tests. There are none today; the second
   command keeps a new one from being missed.
2. No test is retried, left out or given another time limit: nextest runs
   with its defaults, apart from reporting every failure instead of stopping
   at the first.
3. CI installs cargo-nextest 0.9.155 from its release archive and checks the
   SHA-256. `scripts/quality.sh` installs nothing and stops at once without it.
4. The test binary without the standard harness, `worker` of
   `croffle-provider`, answers `--list` with its one test. Without that,
   nextest would run it while listing and count no test.
5. `cargo test` stays valid during development.

This replaces item 4 of 0371 for the runner.

## Alternatives considered

- **Keep `cargo test`**: the same tests, but slower (below).
- **A GitHub Action that installs tools**: one more third-party action in CI,
  for a download of one file.

## Consequences

- Measured on a shared 8-CPU machine where other builds were running, four
  pairs, each on a new PostgreSQL cluster with everything compiled. nextest
  includes about 10 s for the documentation tests, in the first two pairs
  measured separately and added:

  | Pair | `cargo test` | nextest |
  |---|---|---|
  | 1 | 329 s | 303 s |
  | 2 | 397 s | 333 s |
  | 3 | 367 s | 368 s |
  | 4 | 340 s | 286 s |

  The mean is 358 s and 322 s, 10 % less. The other load makes single runs
  differ by more than that. CI was not measured.
- The same tests pass: 3735 and the `worker` binary, which `cargo test` runs
  but does not count, so nextest reports 3736. One test is ignored in both.
- Each test has a process of its own. A `static` no longer keeps tests away
  from each other, and limits of a process are no longer shared by tests.
- Whoever runs `pnpm quality` has to install cargo-nextest.

## Open questions

None yet.
