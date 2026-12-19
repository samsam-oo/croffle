# Security notes and threat model

- Status: living skeleton
- Date: 2026-12-19

Only the M1 skeleton and the M2 engine core described under
[Implementation boundaries](#implementation-boundaries) exist; rules and
mitigations not listed there are not implemented. This document records the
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
| Local network ↔ Caddy ↔ engine | Plaintext HTTP and `ws://` read or changed by anyone on the LAN; forged `X-Forwarded-For`; requests that reach the engine around Caddy; outside traffic that looks local through NAT, VPNs, or tunnels; DNS rebinding from a website open on a LAN device. See [Local network transport](#local-network-transport). |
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
  require approval. The owner directed on 2026-12-19 that approval follows
  a risk classification, not every shell command or write, and that any
  active device may decide; the classification itself is a proposed
  default ([M2 risky actions](#m2-risky-actions)).
- One engine holds one conversation: every active device sees every bot,
  session, and event (owner direction, 2026-12-19).

### Telemetry

- Telemetry and crash reports are on by default, and the user is asked at
  first start with an explicit opt-out.
- Reports never contain secrets, tokens, keys, or user content (chat
  messages, screen contents, files, command output).

## Implementation boundaries

What the code exposes. These are implementation defaults from
[ADR 0014](adr/0014-m1-workspace-and-tooling.md),
[ADR 0015](adr/0015-local-network-transport-and-ingress.md), and
[ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md) (all
proposed), not decisions. There are no node capabilities, screen control,
channels, push, or telemetry yet, so none of those boundaries exist.

| Surface | Behavior |
|---|---|
| Engine ingress | Before routing, the client address must be loopback, private IPv4 (the three RFC 1918 ranges), link-local (IPv4 RFC 3927, IPv6 `fe80::/10`), or IPv6 ULA (`fc00::/7`); IPv4-mapped IPv6 is checked as IPv4. Unspecified, multicast, and broadcast addresses are always rejected. With `CROFFLE_PROXY_KEY`, non-loopback peers must send exactly one matching `X-Croffle-Proxy-Key` (constant-time compare) and exactly one `X-Forwarded-For` holding one bare IP; peer and client both pass the policy. Without a key, any `X-Croffle-Proxy-Key` or `X-Forwarded-For` is rejected. `Forwarded` and `X-Real-IP` are always rejected. A loopback request without proof or `X-Forwarded-For` is allowed (health check). Every rejection is the same `403` `{"error":"forbidden"}`. Proxy headers are stripped after admission. |
| Engine HTTP | `GET`/`HEAD /healthz`: `200` when a database check succeeds within 2 s, otherwise `503` without error details. `POST /api/pair`, `GET`/`POST /api/bots`, and `GET /ws` are described below. Only the two `POST` routes accept a body: `application/json` (else `415`), at most 1 KiB (else `413`), unknown fields rejected. On `POST /api/*` and `GET /ws`, an `Origin`, when present, must equal the request origin (scheme `http`, or `https` when Caddy with a valid proxy key sends `X-Forwarded-Proto: https`; `Host` authority, default ports normalized), else `403`; an absent `Origin` (non-browser client) is allowed. API errors are `{"error":"<code>"}` with `400`, `401`, `403`, `409`, `429`, or `503`. Everything else gets a fixed JSON error (`400` query string, `404`, `405`, `413` body, `414` URI over 2 KiB, `431` over 64 headers or 16 KiB head, `503` after 10 s). HTTP/1.1 only, 10 s header-read timeout, at most 512 connections. No CORS headers; `no-store`, `nosniff`, `no-referrer`, and a `default-src 'none'` CSP on every response. No debug endpoints. |
| Pairing and device keys | `croffle-engine pair <device\|node> <base-url>` prints `<origin>/#pair=<token>` on stdout only. The base URL must be `http(s)://host[:port]` without credentials, path, query, or fragment; plain `http` only for `localhost` or loopback, private, link-local, or ULA IP literals. Tokens: 32 random bytes (64 lowercase hex), single-use, 5-minute TTL by the database clock, bound to their kind, stored only as SHA-256. `POST /api/pair` `{"token"}` returns `{"id","key","kind"}`; the key (32 random bytes, hex) is shown once and stored only as SHA-256. Every attempt, including malformed ones, counts against fixed 60 s windows in PostgreSQL: 10 per source (IPv4 address or IPv6 /64) and 100 in total, then `limited` without touching the token. Keys are checked against the database on every use: unknown or revoked → `unauthorized`, wrong kind → `forbidden`. Nodes can pair but have no scopes or capabilities. |
| Operator CLI | `croffle-engine devices` prints `id kind active\|revoked` per line, no keys; `croffle-engine revoke <id>` revokes once (idempotent; unknown ID fails); `croffle-engine import <codex\|claude>` reads credentials from stdin (at most 64 KiB), never from arguments. Every command needs `DATABASE_URL`, applies migrations first, and exits `0`, `1` (failure), or `2` (usage). The CLI talks to the database directly and is trusted. No device can list, revoke, or manage another device. |
| Shared conversation | One bot and session roster and one event log per engine; every active device sees all of it. `GET /api/bots` returns `[{"id","name","session_id"}]` (creating the default bot and session once) and `POST /api/bots` `{"name"}` returns `201` `{"session_id"}`; both need `Authorization: Bearer <key>` of a device (a node key gets `403`). Bot names are 1 to 64 characters without control characters; at most 64 bots (else `limited`). One reply at a time per session, held by a database lease (a concurrent send gets `conflict`); an AI reply is cut off after 300 s. Every stored event carries `actor_id`, set by the engine from the authenticated device. |
| Event log | `croffle.events` is append-only: a trigger refuses updates and deletes. A transaction-scoped advisory lock taken before cursor allocation keeps one writer across instances. Events are validated against the wire schema before storage. Token deltas are not stored. |
| WebSocket `/ws` | Upgrade with subprotocol `croffle.v1` required (else `400`), no query string, `Origin` checked as above. The first frame must be a binary `Authenticate` within 10 s (else `unauthorized`, close 1008). Text, malformed, non-canonical, or unexpected frames (including a second `Authenticate`) get `invalid` and close 1007; frames over 64 KiB drop the connection. Unknown or revoked key → `unauthorized`, node key → `forbidden`, cursor beyond the log → `conflict`, each with close 1008. The device is checked again before every delivery (each wake and each 2 s poll) and every action, so a revoked device is closed within about 2 s. Replay in pages of 100, then `Ready`. One reply at a time per connection (a further `SendChat` waits until the previous reply is delivered), at most 32 queued deltas, 256 KiB write buffer, 10 s send timeout per frame. Deltas go only to the sending connection, before the stored event they complete; disconnecting does not cancel a reply. Errors carry only a code. |
| Actions and approvals | `/run`, `/write`, and `/read` chat text is classified by the `risk` module (see [M2 risky actions](#m2-risky-actions)). Risky actions wait for approval; any active device decides, the first decision wins, later ones get `conflict`, and the deciding device is recorded. Authorization is checked again before dispatch. The engine never executes action text; every authorized action ends with a "node unavailable" `result` event. |
| AI adapters | `CROFFLE_AI` selects `echo` (default), `codex`, or `claude`; `codex` and `claude` need the CLI on `PATH` and `CROFFLE_ACCOUNT_KEY`, or startup fails. Imported credentials (Codex `auth.json`, a Claude Code OAuth token from `claude setup-token`) are sealed with AES-256-GCM under `CROFFLE_ACCOUNT_KEY` with a random 96-bit nonce and the provider as associated data, one row per provider in `croffle.accounts`. Each run: one at a time, no shell, prompt on stdin (at most 64 KiB), output at most 16 KiB, 180 s timeout, stderr discarded. A fresh 0700 directory `croffle-ai-<random>` under `CROFFLE_AI_RUNTIME_DIR` (default `/dev/shm`; must be tmpfs or ramfs, checked every run) holds a 0700 `home/` (`HOME`, `TMPDIR`, tool config, Codex `auth.json` with mode 0600) and an empty 0700 `work/` (working directory); the whole directory is removed after the run, without overwriting. The environment is cleared except `PATH` (CLI directory, `/usr/local/bin:/usr/bin:/bin`), `HOME`, `TMPDIR`, and provider variables. Codex: `codex --disable shell_tool --disable unified_exec exec --sandbox read-only --skip-git-repo-check --ephemeral --ignore-user-config --ignore-rules --color never -` with `CODEX_HOME`; a refreshed `auth.json` is sealed again. Claude Code: `claude --print --tools "" --output-format text --no-session-persistence --strict-mcp-config --disable-slash-commands` with `CLAUDE_CODE_OAUTH_TOKEN`, `CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`, and `DISABLE_AUTOUPDATER=1`. Limits: the Codex shell-disabling flags come from the upstream source and are untried against a real CLI; prompt injection is not contained; the CLI still reaches its vendor over the network; processes it spawns are not killed with it. The CLIs are not in the engine image, and the Compose engine network has no egress: using them needs an operator-built image and an egress network override. Tests use fake executables only; the real CLIs are untested. |
| Engine config | `DATABASE_URL` (required), `BIND_ADDR` (default `127.0.0.1:3000`), `RUST_LOG` (one level, default `info`; dependencies fixed at `warn`), `CROFFLE_ALLOW_PUBLIC` (unset or `0`; only `1` admits public addresses; anything else fails), `CROFFLE_PROXY_KEY` (optional, exactly 64 hex characters; never logged or echoed), `CROFFLE_AI` (`echo` default, `codex`, `claude`; anything else fails), `CROFFLE_ACCOUNT_KEY` (exactly 64 hex characters; needed for `codex`, `claude`, and `import`), `CROFFLE_AI_RUNTIME_DIR` (default `/dev/shm`). Invalid configuration or an unreachable database stops startup. The database URL is never logged. The database client has no TLS, so `sslmode=require` fails closed. |
| Engine database | The first migration creates a private `croffle` schema and revokes access from `PUBLIC`; later migrations add pairing tokens, pair attempts, devices, events, bots, sessions, approvals, and sealed accounts in that schema. |
| Engine logs | One JSON line per request: method, route template (never the raw path or query), status, latency; a rejected request logs only `403` and a reason category, never addresses or header values. No headers or bodies; database errors only as a category and SQLSTATE. Keys, tokens, credentials, chat text, and action text are never logged. |
| Compose stack | Only Caddy is published: service `caddy`, plain HTTP on `${CROFFLE_BIND_ADDR:-127.0.0.1}:8080`. Profile `https` adds `caddy-https` on the same address, port `8443`, with `tls internal` for `localhost` only: no ACME, no redirect, CA not installed anywhere. Both set the proxy key at runtime, replace `X-Forwarded-For` with the peer address, and drop other forwarding headers; admin API, config persistence, and access logs are off. The engine and PostgreSQL are on an internal network with no egress and no published ports. `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`, `CROFFLE_PROXY_KEY`, and `CROFFLE_ACCOUNT_KEY` are required, and `CROFFLE_AI` defaults to `echo`; Caddy also forwards `X-Forwarded-Proto`, which the engine trusts only with a valid proxy key. [`.env.example`](../.env.example) holds placeholders only, and a local `.env` is never committed. |
| Containers | Engine: distroless non-root image (UID 65532), read-only root filesystem, all capabilities dropped, `no-new-privileges`. PostgreSQL: runs as `postgres`, all capabilities dropped, `no-new-privileges`. Caddy: image default root user but all capabilities dropped, read-only, `no-new-privileges`. |
| Database roles | The `postgres` superuser is used only for bootstrap and only over the local socket. The engine connects as `croffle_engine` (login, no superuser, create-database, create-role, replication, or RLS bypass), owner of database `croffle` only so that it can run migrations. `CONNECT`/`TEMP` on database `postgres` is revoked from `PUBLIC`. |
| Test database | Throwaway clusters on a private Unix socket with no TCP listener and trust authentication, removed after the run ([quality.md](quality.md#gate-commands)). |
| Wire schema | `croffle_proto` validates before trusting input: size limits before parsing (64 KiB envelope, 16 KiB text), canonical encodings only (byte-compared round trip), no unknown fields, required positive IDs (defaults in [ADR 0014](adr/0014-m1-workspace-and-tooling.md) and [ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md)). Used by `/ws`; `ChatMessage` stays an interop fixture only. |
| Node | Offline binary with no dependencies, network access, or capabilities. `croffle-node --version` prints the version; any other input prints usage to stderr and exits 64. |
| Web shell | Static sample content only (placeholder bots, a disabled composer and takeover, an empty preview, an About dialog), not connected to the engine or a node, and served by Vite, not by the engine. The light/dark choice is not persisted. |

The rows above describe the implementation. The quality runner tests the
engine HTTP and ingress behavior, configuration, pairing, the event log,
chat, approvals, the WebSocket, AI adapters against fake executables, wire
validation, and the node binary; it does not start the Compose stack, so
the Caddy, container, TLS, and database-role rows are checked only when
someone runs the stack.

## M2 risky actions

The `risk` module (`engine/src/risk.rs`, whose module documentation is the
detailed reference) classifies actions with
[ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md) item 6 as
the default. The owner directed that only classified risks need approval,
not every shell command or write.

- **Syntax.** `/run <command>`, `/write <path>` plus a newline and the
  contents, and `/read <path>`, optionally with `@<node-id>` (a positive
  integer) after the verb. Anything else, including malformed commands, is
  plain chat and is never gated.
- **Allowed without approval:** ordinary commands such as `pwd`, `ls`,
  `echo`, `printf`, `cat`, `git status`, pipelines and lists such as
  `ls | grep x` or `cd web && pnpm test`, running a project program such
  as `python3 app.py`, writes to project-relative paths (and `/tmp`), and
  reads of anything except credentials.
- **Approval required** (POSIX and Windows forms):
  - deletion: `rm`, `del`, `Remove-Item`, `find -delete`, `git clean`,
    `git reset --hard`, disk tools;
  - credentials: key files, `.env*` (except `.example`, `.sample`,
    `.template`, `.dist`), `.ssh`, `.aws`, `.gnupg`, `.kube`, `.docker`,
    `.netrc`, `.npmrc` and similar, `/proc/*/environ`, credential stores,
    environment dumps, secret-named variables;
  - system writes: absolute, home, `..`, drive, UNC, registry, or
    variable paths, `.git`, and writes after `cd` out of the project;
  - external transfer: `curl`, `wget`, `ssh`, `scp`, `nc`,
    `Invoke-WebRequest` and similar, any URL or UNC path, `git push`,
    publishing, `npx` and `dlx`;
  - privilege: `sudo`, `su`, `doas`, `runas`, setuid `chmod`, `chown`,
    system administration;
  - opaque execution: `eval`, `source`, `$(…)`, backticks, `<(…)`,
    `sh -c`, inline interpreter code, interpreters reading stdin, `cmd`,
    `iex`, `Start-Process`, dynamic command names, unbalanced quotes, and
    control characters.

  Each segment of a pipeline or list is classified on its own; operators
  alone are not a risk. Uncertain text is gated.
- **Limitations.** The classifier reads text; it is a heuristic, not a
  sandbox. Granting a node shell scope (M3) is a deliberate trust grant:
  allowed scripts, programs, and package installs run whatever they
  contain. It cannot see aliases, shell functions, `PATH` shadowing,
  symlinks, git hooks or config, package scripts, or programs passed to
  `awk`, `sed`, or containers. Backslashes are taken literally and heredoc
  bodies are classified as commands, which errs toward approval.
- **No execution in M2.** No node exists; the engine never executes
  action text and reports "node unavailable" instead.
- **Shared approval.** Any active device can approve, including a stolen
  but not yet revoked one; the operator CLI is the only revocation path.

## Local network transport

[ADR 0015](adr/0015-local-network-transport-and-ingress.md) (proposed)
trades transport security for easy local access. Known risks:

- **Plaintext.** HTTP and `ws://` on the LAN can be read and changed by
  anyone on the same network or Wi-Fi, or by ARP or DNS spoofing. Pairing
  tokens, device keys, chat, and approvals travel in clear; a captured key
  sees the whole shared conversation and can approve actions.
  Use it only on a trusted network; it is not safe on a hostile, shared,
  guest, or public LAN. The HTTPS profile covers only `localhost` on the
  host.
- **Not authentication.** The address policy keeps public addresses out;
  every device on the LAN still passes it. `/healthz` and `POST /api/pair`
  need no key; every other route needs a device key.
- **Source rewriting.** Docker's userland proxy (for example an IPv6
  client reaching the IPv4 bridge) and rootless Docker can show Caddy a
  private gateway address instead of the client. Router NAT with hairpin or
  source rewriting, VPN subnet routers, and tunnels on the LAN can make
  outside traffic look local. The bind address is the primary control; the
  address check is defense in depth. Never forward a router port to it.
- **DNS rebinding.** A website open on any LAN device can rebind its name
  to the engine address; the request comes from a private address and
  passes the policy. `POST /api/*` and `/ws` reject a browser `Origin`
  that differs from the request origin, but a rebound name makes the
  origins match; `Host` allowlisting is open (ADR 0015).
- **Proxy key.** The key travels in clear between Caddy and the engine on
  the internal Compose network. It lives only in `.env` and container
  environments: `docker compose config` and `docker inspect` print it, so
  do not share their output. Rotate it by replacing the value and
  recreating the containers. It proves only that a request passed Caddy.
- **`CROFFLE_ALLOW_PUBLIC=1`.** Admits any address, including the public
  internet, over plaintext. Use it only behind your own TLS terminator
  that forwards with the proxy key; never publish the plain HTTP port to
  the internet.
- **iOS.** An iOS app connecting over `http://` or `ws://` needs an App
  Transport Security exception: `NSAllowsLocalNetworking` covers `.local`
  names, unqualified names, and IP addresses (iOS 17 and later no longer
  allow IP addresses by default). It also needs
  `NSLocalNetworkUsageDescription` and the user's local network
  permission. Browsers treat a LAN `http://` origin as an insecure
  context, so APIs such as Web Crypto `subtle` and service workers are
  unavailable there; `localhost` is exempt. Not verified on a device.

## Proposed mitigations (not decided)

These are candidates written while drafting the ADRs. None of them is an
owner decision or a requirement.

- Validate every message crossing a trust boundary before use.
- Treat UI hiding as no authorization: the engine enforces permissions, and
  the node checks its granted scopes again.
- End a revoked node's live connections immediately (devices: closed
  within about 2 s in M2).
- Relay the VNC stream through the engine behind device authentication
  instead of exposing VNC on its own port.
- Gate both screen control and live viewing with the node's `screen` scope.
- Filter telemetry and crash reports through a field allowlist before data
  leaves the engine or node, with extra filtering for crash reports.
- Keep push notification payloads to the minimum content needed.
- Encrypt channel bot tokens at rest like other account tokens.
- Check every change for leaked secrets or internal data during review, and
  add automated secret scanning.
- Add a threat-model note here for each new feature that touches nodes,
  accounts, or external input.

## Open items

- Completeness of the risky-action classification
  ([M2 risky actions](#m2-risky-actions)), and how it treats untrusted
  content such as web pages or channel messages.
- Key rotation and recovery for `CROFFLE_ACCOUNT_KEY`.
- In-app device listing and revocation; M2 has only the operator CLI.
- Certificate provisioning for public exposure
  ([ADR 0006](adr/0006-reverse-proxy-and-tls.md)).
- `Host` checks against DNS rebinding, and whether the iOS app
  connects by IP address or `.local` name
  ([ADR 0015](adr/0015-local-network-transport-and-ingress.md)).
- Mitigations for prompt injection from untrusted content.
- Whether channel bot tokens ([ADR 0009](adr/0009-channels-and-push.md))
  count as account tokens. M2 seals imported Codex and Claude Code
  credentials in PostgreSQL instead of keeping CLI auth state on volumes
  ([ADR 0002](adr/0002-engine-runtime.md)).
- Which of the proposed mitigations above become decisions.
- Whether `croffle-proto` keeps rejecting unknown fields once a schema
  compatibility policy exists ([ADR 0003](adr/0003-transport-and-wire-format.md)).
