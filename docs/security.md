# Security notes and threat model

- Status: living skeleton
- Date: 2026-12-19

Only the M1 skeleton described under
[M1 implementation boundaries](#m1-implementation-boundaries) exists; none of
the rules or mitigations below are implemented. This document records the
assets, trust boundaries, decided rules, and proposed mitigations. Only the
rules under
[Rules](#rules) are decided; they come from
[ADR 0012](adr/0012-security-principles.md),
[ADR 0007](adr/0007-pairing-and-authentication.md), and
[ADR 0011](adr/0011-telemetry-and-crash-reports.md). Everything under
[Proposed mitigations](#proposed-mitigations-not-decided) is a candidate, not
a requirement. This document will be extended as components are designed and
built. To report a vulnerability, see [SECURITY.md](../SECURITY.md).

## Assets

| Asset | Why it matters |
|---|---|
| LLM account tokens (Claude, Codex) | Grant access to paid accounts; stored by the engine. |
| Pairing tokens | Allow a new device or node to join the engine. |
| Device keys | Long-lived credentials of paired devices and nodes. |
| Node access | Shell, file, and screen control of real computers. |
| Bot sessions and screens | May show private data, logged-in websites, and personal files. |
| Event log and chat history | Contain conversations, memory, and tool output. |
| Channel credentials | Bot tokens for Slack, Discord, and Telegram. |

## Trust boundaries and key threats

| Boundary | Key threats |
|---|---|
| App / browser ↔ engine | Stolen or brute-forced pairing tokens; replay of a used token; stolen device key; session hijacking; unauthenticated access to the exposed engine port; malicious input reaching the engine. |
| Node → engine (outbound connection) | Rogue node pairing with an engine; impersonation of an approved node; a node exceeding its approved scopes; a compromised engine abusing node access. |
| Engine ↔ LLM CLIs | Leakage of account tokens from volumes or logs; prompt injection from web pages, files, or channel messages leading to unwanted actions on nodes. |
| Engine ↔ channels | Spoofed incoming events; leaked channel bot tokens; untrusted message content treated as instructions. |
| Engine ↔ OLLO push server | Sending message content or secrets in push payloads; misuse of the optional OLLO account link. |
| Telemetry and crash reports | Secrets, tokens, or user content included in reports. |
| Public repository | Secrets, internal addresses, or customer data committed to git history. |

## Rules

### Public repository hygiene

- No secrets, tokens, keys, `.env` files, internal host names, IP addresses,
  internal domains, or customer data in the repository. See
  [AGENTS.md](../AGENTS.md).
- Examples use clearly fake placeholders (repository rule in
  [AGENTS.md](../AGENTS.md)).

### Designed in from the start

- Authentication, input validation, and permission boundaries are part of
  the first design of every component, not added later.

### Secrets at rest

- Account tokens are encrypted at rest. Which stored credentials count as
  account tokens is still open.
- The encryption key comes from outside the disk: an environment variable or
  a key injected by the OLLO platform. It is never stored in the repository or
  in plain files next to the data.

### Pairing and devices

- Pairing tokens have at least 128 bits of randomness, are single-use, have a
  short TTL, are stored only as hashes, and pairing attempts are rate limited.
- After pairing, each device receives its own key. Devices can be revoked from
  the app.
- Nodes pair the same way and must be approved in the app with explicit
  per-node scopes (shell, files, screen).
- Permissions are open by default inside a paired engine; risky actions
  require approval. Which actions count as risky is still to be defined.

### Telemetry

- Telemetry and crash reports are on by default, and the user is asked at
  first start with an explicit opt-out.
- Reports never contain secrets, tokens, keys, or user content (chat
  messages, screen contents, files, command output).

## M1 implementation boundaries

What the M1 skeleton actually exposes. These are implementation defaults
from [ADR 0014](adr/0014-m1-workspace-and-tooling.md) (proposed), not
decisions. M1 has no authentication, pairing, bots, node capabilities, screen
control, channels, push, or telemetry, so none of those boundaries exist yet.

| Surface | M1 behavior |
|---|---|
| Engine HTTP | Only `GET`/`HEAD /healthz`: `200` when a database check succeeds within 2 s, otherwise `503` without error details. Everything else gets a fixed JSON error (`400` query string, `404`, `405`, `413` any body, `414` URI over 2 KiB, `431` over 64 headers or 16 KiB head, `503` after 10 s). HTTP/1.1 only, 10 s header-read timeout, at most 512 connections. No CORS headers; `no-store`, `nosniff`, `no-referrer`, and a `default-src 'none'` CSP on every response. No debug endpoints. |
| Engine config | `DATABASE_URL` (required), `BIND_ADDR` (default `127.0.0.1:3000`), `RUST_LOG` (one level, default `info`; dependencies fixed at `warn`). Invalid configuration or an unreachable database stops startup. The database URL is never logged. The database client has no TLS, so `sslmode=require` fails closed. |
| Engine database | The first migration creates a private `croffle` schema with no product tables and revokes access from `PUBLIC`. |
| Engine logs | One JSON line per request: method, route template (never the raw path or query), status, latency. No headers or bodies; database errors only as a category and SQLSTATE. |
| Compose stack | Only Caddy is published, on `127.0.0.1:8443`, with `tls internal` (Caddy's own local CA): no ACME, no HTTP redirect listener, admin API off, and the CA is not installed anywhere. The engine and PostgreSQL are on an internal network with no egress and no published ports. `POSTGRES_PASSWORD` and `CROFFLE_DB_PASSWORD` are required; [`.env.example`](../.env.example) holds placeholders only, and a local `.env` is never committed. |
| Containers | Engine: distroless non-root image (UID 65532), read-only root filesystem, all capabilities dropped, `no-new-privileges`. PostgreSQL: runs as `postgres`, all capabilities dropped, `no-new-privileges`. Caddy: image default root user but all capabilities dropped, read-only, `no-new-privileges`. |
| Database roles | The `postgres` superuser is used only for bootstrap and only over the local socket. The engine connects as `croffle_engine` (login, no superuser, create-database, create-role, replication, or RLS bypass), owner of database `croffle` only so that it can run migrations. `CONNECT`/`TEMP` on database `postgres` is revoked from `PUBLIC`. |
| Test database | Throwaway clusters on a private Unix socket with no TCP listener and trust authentication, removed after the run ([quality.md](quality.md#gate-commands)). |
| Wire schema | `croffle_proto` validates before trusting input: size limits before parsing, canonical encodings only, required fields (defaults in [ADR 0014](adr/0014-m1-workspace-and-tooling.md)). Nothing sends or receives these messages yet. |
| Node | Offline binary with no dependencies, network access, or capabilities. `croffle-node --version` prints the version; any other input prints usage to stderr and exits 64. |
| Web shell | Static sample content only (placeholder bots, a disabled composer and takeover, an empty preview, an About dialog), not connected to the engine or a node, and served by Vite, not by the engine. The light/dark choice is not persisted. |

The rows above describe the implementation. The quality runner tests the
engine HTTP behavior, configuration, wire validation, and node binary; it
does not start the Compose stack, so the container, TLS, and database-role
rows are checked only when someone runs the stack.

## Proposed mitigations (not decided)

These are candidates written while drafting the ADRs. None of them is an
owner decision or a requirement.

- Validate every message crossing a trust boundary before use.
- Treat UI hiding as no authorization: the engine enforces permissions, and
  the node checks its granted scopes again.
- End a revoked device's or node's live connections immediately.
- Relay the VNC stream through the engine behind device authentication
  instead of exposing VNC on its own port.
- Gate both screen control and live viewing with the node's `screen` scope.
- Fail engine startup clearly when the at-rest encryption key is missing.
- Filter telemetry and crash reports through a field allowlist before data
  leaves the engine or node, with extra filtering for crash reports.
- Keep push notification payloads to the minimum content needed.
- Encrypt channel bot tokens and CLI auth state on volumes at rest like other
  account tokens.
- Check every change for leaked secrets or internal data during review, and
  add automated secret scanning.
- Add a threat-model note here for each new feature that touches nodes,
  accounts, or external input.

## Open items

- Definition of "risky actions" that require approval.
- Key rotation and recovery for the at-rest encryption key.
- Certificate provisioning with a single exposed port
  ([ADR 0006](adr/0006-reverse-proxy-and-tls.md)).
- Mitigations for prompt injection from untrusted content.
- Which stored credentials count as account tokens: CLI auth state on volumes
  ([ADR 0002](adr/0002-engine-runtime.md)), channel bot tokens
  ([ADR 0009](adr/0009-channels-and-push.md)), or both.
- Which of the proposed mitigations above become decisions.
- Whether `croffle-proto` keeps rejecting unknown fields once a schema
  compatibility policy exists ([ADR 0003](adr/0003-transport-and-wire-format.md)).
