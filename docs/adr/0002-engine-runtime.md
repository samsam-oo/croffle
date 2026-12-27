# 0002 — Engine runtime

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner
- Refinement (2026-12-19): the project owner approved storing CLI
  credentials sealed in PostgreSQL under a key supplied from outside the
  disk, with credential files only in a RAM-backed directory during a run,
  instead of auth state on volumes, and installing the CLIs only through
  opt-in build arguments (`INSTALL_CODEX_CLI`, `INSTALL_CLAUDE_CLI`) for a
  private operator build that croffle does not redistribute. Details are in
  [0016](0016-m2-core-pairing-events-chat-approvals.md) item 8. The other
  points of this decision are unchanged.
- Note (2026-12-20): the refinement above is superseded by the proposed
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md), following
  the owner's direction of 2026-12-20: no credentials in PostgreSQL, login
  through each CLI with its auth state in one volume directory per
  account, the CLIs installed into the operator's local image by default
  and not redistributed, multiple accounts with ordered fallback, and
  per-bot accounts. This returns to the original points of this decision.
- Note (2026-12-27): [0227](0227-first-run-ai-clis.md) (proposed)
  selects first-run installation. The CLIs run inside the engine
  container from a mounted volume, not from image layers.

## Context

The engine (see [0001](0001-product-scope-and-architecture.md)) is a
long-running server that hosts bots, holds the event log, and serves the web
UI. It must be easy to install on a self-hosted machine and on OLLO cloud VMs,
and it must support rolling updates.

Bots are driven by agent CLIs such as Claude and Codex. These CLIs need to run
next to the engine and keep their login state across restarts and upgrades.

Nothing described here is implemented yet.

## Decision

- The engine is deployed with **Docker Compose**.
- The engine is written in **Rust**, with **axum** as the preferred web
  framework.
- The Claude and Codex CLIs run **inside the engine image**. Their
  authentication state is stored on **volumes**, not in the image.
- The Claude CLI binary is **not bundled** in the repository or image layers we
  publish. It is installed at build time or first run through the official
  install path.
- **Subscription login** is the default way to authenticate the CLIs. The
  engine supports **multiple accounts with fallback** and **per-bot account**
  assignment.

## Alternatives considered

- Other server languages or frameworks: not evaluated in depth; Rust with axum
  is the stated preference.
- Bundling the Claude CLI binary: rejected; it is installed through the
  official path instead.
- API-key-only authentication as the default: not chosen; subscription login is
  the default.

## Consequences

- Docker Compose is a prerequisite for self-hosting.
- Volumes holding CLI auth state contain credentials. How the at-rest
  encryption of account tokens in [0012](0012-security-principles.md) applies
  to them is an open question.
- Installing the CLI at build or first run adds a network dependency and
  version drift between installs. Recommendation (not decided): pin or record
  the version used.
- Multi-account fallback and per-bot accounts require the engine to track
  which account each bot uses and when to fall back.
- The Compose stack also includes the database ([0004](0004-database.md)).
  Whether the reverse proxy ([0006](0006-reverse-proxy-and-tls.md)) also runs
  in it is not decided.

## Open questions

- Terms-of-service risk of using subscription login for automated bots. The
  risk was accepted at the methodology-reference level and remains tracked in
  [CONTEXT.md](../../CONTEXT.md).
- License of the Codex CLI and whether it may be installed or redistributed in
  the engine image. Tracked in [CONTEXT.md](../../CONTEXT.md).
- Whether and how CLI auth state on volumes is encrypted at rest, given that
  the CLIs read their own credential files.
- Whether the Claude CLI version is pinned or recorded per install.
- Fallback trigger for multi-account fallback (for example rate limits or
  failed authentication).
