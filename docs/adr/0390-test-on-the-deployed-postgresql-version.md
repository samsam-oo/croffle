# 0390 — Test on the deployed PostgreSQL version

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner

## Context

[0014](0014-m1-workspace-and-tooling.md) item 6 lets CI use the PostgreSQL
binaries preinstalled on the Ubuntu runner image, whatever their major
version. `ubuntu-24.04` has PostgreSQL 16; every Compose stack runs 18.

`engine/migrations/0032_chat_roots.sql` changes generated columns with
`ALTER COLUMN … SET EXPRESSION`, which PostgreSQL has only since version 17.
On 16 it is a syntax error, so every test that needs a migrated database
failed in CI. sqlx records a checksum of each applied migration, so the
migration cannot be rewritten for older versions.

## Decision

1. The quality workflow installs the server binaries of PostgreSQL 18, the
   major version of the Compose stacks, from PostgreSQL's own apt repository
   and passes their directory as `PG_BINDIR`. The repository's signing key is
   checked against its known fingerprint. No system cluster is created.
2. `scripts/quality.sh` stops with a clear message when the binaries it found
   are older than 18.

This supersedes only the CI PostgreSQL version in item 6 of
[0014](0014-m1-workspace-and-tooling.md). The throwaway cluster itself is
unchanged.

## Alternatives considered

- **Keep migrations compatible with 16.** No supported deployment runs 16,
  and an applied migration cannot be edited.
- **A PostgreSQL service container.** The runner script starts its own
  cluster without TCP and needs the binaries, not a server.
- **Accept 17 as the oldest version.** The migrations should apply there, but
  nobody runs or tests it.

## Consequences

- Tests in CI run on the major version that is deployed.
- CI depends on `apt.postgresql.org`; when it is unavailable, the run fails
  before the gates.
- A new major version in the Compose stacks needs the same change in the
  workflow and in the runner script.

## Open questions

None yet.
