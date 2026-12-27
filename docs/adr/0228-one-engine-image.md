# 0228 — One engine image for two Compose services

- Status: proposed
- Date: 2026-12-27
- Deciders: pending project owner review
- Clarifies [0227](0227-first-run-ai-clis.md) item 1 and supersedes only
  the engine base in [0014](0014-m1-workspace-and-tooling.md) item 8.

## Context

The first implementation of 0227 required operators to build or select
matching engine and installer images. The installer supplies the checks
and pins for programs that the engine runs. Updating just one image could
leave those programs out of step with the engine. The installer still
needs to run without the engine's credentials.

## Decision

Production Compose uses `CROFFLE_ENGINE_IMAGE` (default
`croffle-engine:local`) for both `engine` and `ai-clis`. Build or pull
`engine` once. The Debian 13 `trixie-slim` image includes the engine,
installer and verification tools, with the CLI pins and `TARGETARCH` in
its environment. It contains neither Codex nor Claude Code.

- `ai-clis` overrides the entrypoint with
  `/usr/local/libexec/install-ai-clis.sh`, uses `HOME=/tmp` and disables
  the engine health check. It runs once as `65532:65532` with a read-only
  root, no capabilities, no new privileges, only the `egress` network
  and no credentials or account mounts. It alone writes the `ai-clis`
  volume. Download checks, caching and failure handling follow 0227.
- `engine` keeps its non-root user, entrypoint and health check and
  mounts that volume read-only. Only this production Compose service
  hides the system shell and tools with empty read-only `noexec` tmpfs
  mounts over `/usr/bin` and `/usr/sbin`, also reached through `/bin`
  and `/sbin`. `/usr/local/bin/true` remains available for `BROWSER=true`.
- Development builds its own `dev` target as `croffle-engine:dev` for
  both services. The debug engine retains its build tools. The installer
  gets neither the development workspace nor the engine's build cache.
- The [VM](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
  bundles the production engine image once alongside PostgreSQL and
  Caddy. Compose starts without building or pulling, with both CLI
  downloads disabled.

## Alternatives considered

Separate images kept installation tools out of the engine image but
required two coordinated builds and updates. Installing at engine startup
in the engine container would give the installer access to account data
and the engine write access to its CLI programs.

## Consequences

Operators select and verify one engine image. The image now contains more
system tools than the distroless runtime. The mounts hide those paths in
production Compose, not in the image itself or a direct `docker run`.
They are not a sandbox. Anyone who can replace the image or write the CLI
volume can supply code the engine runs. See the [security notes](../security.md#m6-ai-clis-and-accounts).

## Open questions

None yet.
