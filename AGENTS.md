# Working rules for agents and contributors

These rules apply to every human or AI agent working in this repository.
croffle is pre-alpha. See
[CONTEXT.md](CONTEXT.md#current-status) for what currently exists and
[docs/quality.md](docs/quality.md) for the quality gates and which of them a
change needs.

## Before you start

- Read [CONTEXT.md](CONTEXT.md), [docs/README.md](docs/README.md), and the
  ADRs in [docs/adr/](docs/adr/) that touch the area you are working on.
- Check the current branch, working tree status, and recent commits. Preserve
  changes made by other people or agents.

## Decisions versus facts

- `accepted` means the owner agreed on a direction. It does not mean the
  behavior is implemented.
- `proposed` means a draft under review. It is not a requirement.
- Never promote a recommendation, a proposal, or your own suggestion to an
  approved requirement. Only the project owner accepts decisions.
- Keep planned behavior and actual behavior apart. Once code exists, record
  what is really implemented separately from what is decided.
- Do not settle an ambiguous fact by guessing. Ask, or mark it as open, and
  continue with the parts that are already clear.

## Documentation

- [CONTEXT.md](CONTEXT.md) is the single source for product scope, decided and
  open items, and shared terms.
- Record decisions as numbered ADRs in [docs/adr/](docs/adr/) using
  [the template](docs/adr/0000-template.md). When a decision changes, write a
  new ADR that supersedes the old one; do not silently rewrite history.
- Update the related docs in the same unit of work as any behavior or contract
  change.

## Verification and reporting

- Never claim that a check passed, a build is green, or a feature works
  without having executed the check in this unit of work.
- Report only checks you actually ran, with the command and its result. List
  anything that was skipped, not verified, or not implemented.
- During development, run only the tests and checks the change needs
  ([ADR 0388](docs/adr/0388-run-only-the-checks-a-change-needs.md)). While
  you work on Rust code, check it with `cargo check`, then run the tests that
  exercise the changed code. Collect your changes before you run
  `cargo test`, and run only one `cargo test` at a time, also across parallel
  agents.
- When a change touches shared code, such as database migrations or
  protobuf and wire types, its tests also cover the affected dependents.
- Run the full suite (`pnpm quality`, the full `cargo test`) only when
  deploying, not for every change or commit.
- All code follows the shared [quality contract](docs/quality.md). No
  per-app relaxations; exceptions need a documented reason and owner approval.
- Do not hide failures with suppressions, skipped tests, or lowered
  thresholds.

## Security in a public repository

This repository is public. Everything committed here is visible to anyone.

- Never commit secrets, API keys, account or pairing tokens, device keys,
  `.env` files, or credentials of any kind.
- Never commit internal host names, IP addresses, internal domains, internal
  service or repository names, or customer data.
- Use obviously fake placeholders in examples (for example
  `<PAIRING_TOKEN>` or `engine.example.com`).
- Follow [docs/security.md](docs/security.md) and
  [ADR 0012](docs/adr/0012-security-principles.md). Report vulnerabilities as
  described in [SECURITY.md](SECURITY.md), not in public issues.

## Automatic local commits

- Commit each coherent feature, fix, or other logical change locally as soon
  as its required verification passes and the docs, code, and results agree.
  Do not wait for a reminder, batch unrelated work, or split work into tiny
  commits just to commit.
- The coordinating agent commits delegated work. Delegated agents hand their
  changes back without committing.
- Commits stay local. Pushing requires separate, explicit approval from the
  owner. The same applies to releases, publishing, and changes to real
  infrastructure.
- Stage and commit only your task's changes. Select explicit paths and, in
  shared files, only your task's hunks. Leave others' staged and unstaged
  changes untouched. Never use bulk staging such as `git add .`, `git add -A`,
  or `git commit -a`.
- Before reporting completion, run `git status --untracked-files=all` and
  review staged, unstaged, and untracked changes. If any task changes cannot
  be committed, identify what remains uncommitted and why in the final report.
- Message format: `<scope>: <imperative summary>`, for example
  `docs: define initial service boundaries`.
- Commit code only after the checks that change needs have passed (see
  [Verification and reporting](#verification-and-reporting)); the full suite
  is not required for a commit. For docs-only changes, check links, status
  values, consistency, and the diff.
- No amend, rebase, reset, or force push without authorization.
- Never commit secrets, `.env` files, customer data, or build artifacts.
