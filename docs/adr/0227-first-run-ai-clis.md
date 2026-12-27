# 0227 — AI CLIs on first Compose startup

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (direction below; implementation details proposed)
- Supersedes the build-time default in
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 1
  and the private-image approach noted in [0010](0010-licensing-and-contributions.md).
- Clarification (2026-12-27): [0228](0228-one-engine-image.md) (proposed)
  uses one image for the two services in item 1. Their privileges and
  the first-run download policy are unchanged.

## Context

An engine image built with Codex and Claude Code cannot be shared under
croffle's policy against redistributing either CLI. [0002](0002-engine-runtime.md)
allows installing at first run instead. The engine needs to run the CLIs
in its container, not ship them in its image.

## Decision

**Owner direction:** Keep both CLIs out of croffle images. On first
Compose startup, download pinned releases automatically from the vendors,
verify them and reuse them locally until the pins change. A failed
download must not prevent the engine from starting.

**Proposed implementation:**

1. Production and development Compose run a one-shot `ai-clis` service
   before the engine. Only this service writes to the dedicated `ai-clis`
   volume. It runs unprivileged with outbound network access but no
   account profiles or engine credentials. The engine mounts the volume
   read-only at `/opt/croffle/cli` and adds its `bin` directory to `PATH`.
2. Check Codex against the SHA-256 pinned for the architecture. For
   Claude Code, check the release manifest's signature against Anthropic's
   pinned key fingerprint and the download against the manifest's SHA-256.
   Keep the CLI compatibility checks. Expose only verified, compatible
   versions matching the current pins, never a stale fallback.
3. `INSTALL_CODEX_CLI` and `INSTALL_CLAUDE_CLI` are independent runtime
   switches, each defaulting to `1`. Setting one to `0` also hides a
   cached copy. The [offline VM](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
   sets both to `0`.

## Alternatives considered

Keeping the private build would require a separate image for distribution.
Installing into the account volume would give the installer access to
credentials and let the engine overwrite the programs it runs.

## Consequences

An empty cache or a changed pin requires vendor access and can delay
startup. If one installation fails, the other can still succeed. Only
login and runs needing the missing CLI are unavailable. The cache stays
local and separate from sign-in state. This decision does not authorize
publishing images or change vendor terms.

## Open questions

None yet.
