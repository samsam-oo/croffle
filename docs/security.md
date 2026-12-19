# Security notes and threat model

- Status: living skeleton
- Date: 2026-12-19

Only the M1 skeleton, the M2 engine core, and the M3 self-hosted node
described under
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
[ADR 0015](adr/0015-local-network-transport-and-ingress.md),
[ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md), and
[ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
(all proposed; the owner approved parts of 0016 and 0017 as defaults),
not decisions. There are no channels, push, telemetry, or web client yet,
so none of those boundaries exist. Node risks are summarized under
[M3 nodes](#m3-nodes).

| Surface | Behavior |
|---|---|
| Engine ingress | Before routing, the client address must be loopback, private IPv4 (the three RFC 1918 ranges), link-local (IPv4 RFC 3927, IPv6 `fe80::/10`), or IPv6 ULA (`fc00::/7`); IPv4-mapped IPv6 is checked as IPv4. Unspecified, multicast, and broadcast addresses are always rejected. With `CROFFLE_PROXY_KEY`, non-loopback peers must send exactly one matching `X-Croffle-Proxy-Key` (constant-time compare) and exactly one `X-Forwarded-For` holding one bare IP; peer and client both pass the policy. Without a key, any `X-Croffle-Proxy-Key` or `X-Forwarded-For` is rejected. `Forwarded` and `X-Real-IP` are always rejected. A loopback request without proof or `X-Forwarded-For` is allowed (health check). Every rejection is the same `403` `{"error":"forbidden"}`. Proxy headers are stripped after admission. |
| Engine HTTP | `GET`/`HEAD /healthz`: `200` when a database check succeeds within 2 s, otherwise `503` without error details. `POST /api/pair`, `GET`/`POST /api/bots`, `GET /ws`, `GET /api/nodes`, `POST /api/nodes/{id}/scopes`, `GET /api/nodes/{id}/screen`, and the node link `GET /node` are described below. Only the three `POST` routes accept a body: `application/json` (else `415`), at most 1 KiB (else `413`), unknown fields rejected. On `POST /api/*`, `GET /ws`, and `GET /api/nodes/{id}/screen`, an `Origin`, when present, must equal the request origin (scheme `http`, or `https` when Caddy with a valid proxy key sends `X-Forwarded-Proto: https`; `Host` authority, default ports normalized), else `403`; an absent `Origin` (non-browser client) is allowed. API errors are `{"error":"<code>"}` with `400`, `401`, `403`, `409`, `429`, or `503`. Everything else gets a fixed JSON error (`400` query string, `404`, `405`, `413` body, `414` URI over 2 KiB, `431` over 64 headers or 16 KiB head, `503` after 10 s). HTTP/1.1 only, 10 s header-read timeout, at most 512 connections. No CORS headers; `no-store`, `nosniff`, `no-referrer`, and a `default-src 'none'` CSP on every response. No debug endpoints. |
| Pairing and device keys | `croffle-engine pair <device\|node> <base-url>` prints `<origin>/#pair=<token>` on stdout only. The base URL must be `http(s)://host[:port]` without credentials, path, query, or fragment; plain `http` only for `localhost` or loopback, private, link-local, or ULA IP literals. Tokens: 32 random bytes (64 lowercase hex), single-use, 5-minute TTL by the database clock, bound to their kind, stored only as SHA-256. `POST /api/pair` `{"token"}` returns `{"id","key","kind"}`; the key (32 random bytes, hex) is shown once and stored only as SHA-256. Every attempt, including malformed ones, counts against fixed 60 s windows in PostgreSQL: 10 per source (IPv4 address or IPv6 /64) and 100 in total, then `limited` without touching the token. Keys are checked against the database on every use: unknown or revoked → `unauthorized`, wrong kind → `forbidden`. A node starts pending, with no scopes, until it is granted some (see Node grants). |
| Operator CLI | `croffle-engine devices` prints `id kind active\|revoked` per line, no keys; `croffle-engine revoke <id>` revokes once (idempotent; unknown ID fails); `croffle-engine grant <id> <shell,files,screen\|none>` sets the scopes of an active node (distinct lowercase names, comma-separated; `none` withdraws all; any other ID fails with `invalid`); `croffle-engine import <codex\|claude>` reads credentials from stdin (at most 64 KiB), never from arguments. Every command needs `DATABASE_URL`, applies migrations first, and exits `0`, `1` (failure), or `2` (usage). The CLI talks to the database directly and is trusted. No device can list, revoke, or manage another device. |
| Shared conversation | One bot and session roster and one event log per engine; every active device sees all of it. `GET /api/bots` returns `[{"id","name","session_id"}]` (creating the default bot and session once) and `POST /api/bots` `{"name"}` returns `201` `{"session_id"}`; both need `Authorization: Bearer <key>` of a device (a node key gets `403`). Bot names are 1 to 64 characters without control characters; at most 64 bots (else `limited`). One reply at a time per session, held by a database lease (a concurrent send gets `conflict`); an AI reply is cut off after 300 s. Every stored event carries `actor_id`, set by the engine from the authenticated device. |
| Event log | `croffle.events` is append-only: a trigger refuses updates and deletes. A transaction-scoped advisory lock taken before cursor allocation keeps one writer across instances. Events are validated against the wire schema before storage. Token deltas are not stored. |
| WebSocket `/ws` | Upgrade with subprotocol `croffle.v1` required (else `400`), no query string, `Origin` checked as above. The first frame must be a binary `Authenticate` within 10 s (else `unauthorized`, close 1008). Text, malformed, non-canonical, or unexpected frames (including a second `Authenticate`) get `invalid` and close 1007; frames over 64 KiB drop the connection. Unknown or revoked key → `unauthorized`, node key → `forbidden`, cursor beyond the log → `conflict`, each with close 1008. The device is checked again before every delivery (each wake and each 2 s poll) and every action, so a revoked device is closed within about 2 s. Replay in pages of 100, then `Ready`. One reply at a time per connection (a further `SendChat` waits until the previous reply is delivered), at most 32 queued deltas, 256 KiB write buffer, 10 s send timeout per frame. Deltas go only to the sending connection, before the stored event they complete; disconnecting does not cancel a reply. Errors carry only a code. |
| Actions and approvals | `/run`, `/write`, `/read`, and `/computer` chat text is classified by the `risk` module (see [M2 risky actions](#m2-risky-actions)); every `/computer` action needs approval. Risky actions wait for approval; any active device decides, the first decision wins, later ones get `conflict`, and the deciding device is recorded. Authorization is checked again before dispatch. The engine never executes action text itself: a released action becomes one MCP `tools/call` task for a node (see [M3 nodes](#m3-nodes)). The node's text becomes a `result` event (at most 16 KiB); a failure becomes an `error` event whose text is a fault code: `invalid` (malformed action or JSON, or the node rejected the request), `unauthorized` (device revoked), `forbidden` (the named node lacks the scope), `conflict` (no `@<id>` and more than one eligible node), `unavailable` (no eligible online node, timeout, disconnect, or a malformed or failed reply), or `limited`. Either carries the releasing device as actor and keeps the approval ID. At most 4 approved actions run in the background per connection; more get `limited`. |
| AI adapters | `CROFFLE_AI` selects `echo` (default), `codex`, or `claude`; `codex` and `claude` need the CLI on `PATH` and `CROFFLE_ACCOUNT_KEY`, or startup fails. Imported credentials (Codex `auth.json`, a Claude Code OAuth token from `claude setup-token`) are sealed with AES-256-GCM under `CROFFLE_ACCOUNT_KEY` with a random 96-bit nonce and the provider as associated data, one row per provider in `croffle.accounts`. Each run: one at a time, no shell, prompt on stdin (at most 64 KiB), output at most 16 KiB, 180 s timeout, stderr discarded. A fresh 0700 directory `croffle-ai-<random>` under `CROFFLE_AI_RUNTIME_DIR` (default `/dev/shm`; must be tmpfs or ramfs, checked every run) holds a 0700 `home/` (`HOME`, tool config, Codex `auth.json` with mode 0600), an empty 0700 `tmp/` (`TMPDIR`), and an empty 0700 `work/` (working directory); the whole directory is removed after the run, without overwriting. The environment is cleared except `PATH` (CLI directory, `/usr/local/bin:/usr/bin:/bin`), `HOME`, `TMPDIR`, and provider variables. Codex: `codex --disable shell_tool --disable unified_exec exec --sandbox read-only --skip-git-repo-check --ephemeral --ignore-user-config --ignore-rules --color never -` with `CODEX_HOME`; a refreshed `auth.json` is sealed again. Claude Code: `claude --print --tools "" --output-format text --no-session-persistence --strict-mcp-config --disable-slash-commands` with `CLAUDE_CODE_OAUTH_TOKEN`, `CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`, and `DISABLE_AUTOUPDATER=1`. Limits: the Codex shell-disabling flags come from the upstream source and are untried against a real CLI; prompt injection is not contained; the CLI still reaches its vendor over the network; processes it spawns are not killed with it. The CLIs are not in the default engine image, and the default Compose engine network has no egress: using them needs a private build with `INSTALL_CODEX_CLI=1` or `INSTALL_CLAUDE_CLI=1` and the `deploy/compose.egress.yaml` override (see [Opt-in AI CLIs](#opt-in-ai-clis)). Tests use fake executables only; the real CLIs are untested. |
| Engine config | `DATABASE_URL` (required), `BIND_ADDR` (default `127.0.0.1:3000`), `RUST_LOG` (one level, default `info`; dependencies fixed at `warn`), `CROFFLE_ALLOW_PUBLIC` (unset or `0`; only `1` admits public addresses; anything else fails), `CROFFLE_PROXY_KEY` (optional, exactly 64 hex characters; never logged or echoed), `CROFFLE_AI` (`echo` default, `codex`, `claude`; anything else fails), `CROFFLE_ACCOUNT_KEY` (exactly 64 hex characters; needed for `codex`, `claude`, and `import`), `CROFFLE_AI_RUNTIME_DIR` (default `/dev/shm`). Invalid configuration or an unreachable database stops startup. The database URL is never logged. The database client has no TLS, so `sslmode=require` fails closed. |
| Engine database | The first migration creates a private `croffle` schema and revokes access from `PUBLIC`; later migrations add pairing tokens, pair attempts, devices, events, bots, sessions, approvals, sealed accounts, and node grants in that schema. |
| Engine logs | One JSON line per request: method, route template (never the raw path or query), status, latency; a rejected request logs only `403` and a reason category, never addresses or header values. No headers or bodies; database errors only as a category and SQLSTATE. Keys, tokens, credentials, chat text, and action text are never logged. |
| Compose stack | Only Caddy is published: service `caddy`, plain HTTP on `${CROFFLE_BIND_ADDR:-127.0.0.1}:8080`. Profile `https` adds `caddy-https` on the same address, port `8443`, with `tls internal` for `localhost` only: no ACME, no redirect, CA not installed anywhere. Both set the proxy key at runtime, replace `X-Forwarded-For` with the peer address, and drop other forwarding headers; admin API, config persistence, and access logs are off. The engine and PostgreSQL are on an internal network with no egress and no published ports; only the optional override `deploy/compose.egress.yaml`, which must be passed on every `up`, adds an unfiltered outbound `egress` network to the engine (no ports). `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`, `CROFFLE_PROXY_KEY`, and `CROFFLE_ACCOUNT_KEY` are required, and `CROFFLE_AI` defaults to `echo`; Caddy also forwards `X-Forwarded-Proto`, which the engine trusts only with a valid proxy key. [`.env.example`](../.env.example) holds placeholders only, and a local `.env` is never committed. |
| Containers | Engine: distroless non-root image (UID 65532), read-only root filesystem, all capabilities dropped, `no-new-privileges`. PostgreSQL: runs as `postgres`, all capabilities dropped, `no-new-privileges`. Caddy: image default root user but all capabilities dropped, read-only, `no-new-privileges`. |
| Database roles | The `postgres` superuser is used only for bootstrap and only over the local socket. The engine connects as `croffle_engine` (login, no superuser, create-database, create-role, replication, or RLS bypass), owner of database `croffle` only so that it can run migrations. `CONNECT`/`TEMP` on database `postgres` is revoked from `PUBLIC`. |
| Test database | Throwaway clusters on a private Unix socket with no TCP listener and trust authentication, removed after the run ([quality.md](quality.md#gate-commands)). |
| Wire schema | `croffle_proto` validates before trusting input: size limits before parsing (64 KiB envelope, 16 KiB text), canonical encodings only (byte-compared round trip), no unknown fields, required positive IDs (defaults in [ADR 0014](adr/0014-m1-workspace-and-tooling.md) and [ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md)). Used by `/ws`; `ChatMessage` stays an interop fixture only. The node link uses `NodeFrame` (`proto/croffle/v1/node.proto`) through the engine's `node_wire` module; the node has its own hand-written codec (`node/src/wire.rs`) with the same rules, checked against shared byte fixtures written into each side's tests. |
| Node link `/node` | WebSocket for nodes only: any `Origin` → `403`, any query string → `400`. The first frame must be a binary `auth` frame with an active node key within 10 s. The engine answers `ready` with the granted scopes intersected with the scopes the node offers; 0 means pending, and the link stays open. Frames are protobuf `NodeFrame`s of at most 131072 bytes, canonical, with unused fields empty; a bad frame closes with 1007, a database failure with 1011. The node and its grant are read again every 2 s: a changed grant closes the link with 1013 (the node reconnects), a revoked node with 1008; an approval in the app closes it at once. A newer link of the same node replaces the older one (1008). The engine pings every 15 s and drops a link silent for 45 s. Per node: a 64-frame queue, a 10 s send timeout, at most 4 tasks in flight (else `limited`), 30 s per task, task and result text at most 32768 bytes, and result text kept to 12 KiB. Links live in one engine process; a node connected to another instance counts as offline. The key is never logged. |
| Node grants | Table `croffle.node_grants` (migration `0006`): scopes 0 to 7 per node ID (1 `shell`, 2 `files`, 4 `screen`), the granting device (`NULL` for the CLI), and the time. No row means pending with scope 0. A node that pairs again gets a new ID and starts pending. `GET /api/nodes` (device key) returns `[{"id","scopes","online"}]` for every active node, pending ones included. `POST /api/nodes/{id}/scopes` `{"scopes":0..7}` (device key, JSON rules above) sets the grant and returns `{"id","scopes","online"}`; scopes above 7, unknown fields, and unknown, revoked, or non-node IDs get `400`. Node keys get `403` on both. Any active device may grant, the same trust as approvals. |
| Screen relay | `GET /api/nodes/{id}/screen` follows the `/ws` rules: subprotocol `croffle.v1`, no query, same-origin check, and a binary `Authenticate` with an active device key and cursor `0` within 10 s. The engine then opens a stream on the node, which needs the node's effective `screen` scope; one stream per node (`conflict` otherwise), 10 s for the node's `opened`. Failures are one `Error` envelope and a close. On success the engine sends the binary message `ready`, then relays raw RFB bytes (messages of at most 65536 bytes) without reading or logging them. Device and grant are checked again every 2 s. No VNC port is exposed and no VNC credential passes through a URL; a VNC password, if the server asks for one, travels inside the relayed RFB stream. |
| Node program | `croffle-node --version` prints the version; `pair` and `run` are below; anything else prints `usage: croffle-node [--version \| pair \| run]` and exits 64. Failures print `croffle-node: <message>` on stderr and exit 1. The node opens no listening socket and writes only short status lines to stderr; it never prints or logs its key. |
| Node pairing and state | `croffle-node pair` reads one line from stdin, the full `<origin>/#pair=<token>` link (at most 2048 bytes), posts the token to `<origin>/api/pair`, requires kind `node`, and prints `paired node <id> with <origin>; approve it in the app before it can act`. `CROFFLE_NODE_STATE` (required, absolute) names the state file `{"engine","id","key"}` (at most 4 KiB). Its directory must exist and, on Unix, not be writable by group or others. `pair` refuses an existing file and creates it with mode 0600 atomically; `run` refuses a symbolic link, a non-regular file, or any group or other permission bits. On Windows permissions are not checked: keep the file in a per-user directory such as one under `%LOCALAPPDATA%`. |
| Node connection | `croffle-node run` connects to `ws(s)://<origin>/node`. `https`/`wss` are verified against the operating system's trust store (rustls with the native roots; `SSL_CERT_FILE` and `SSL_CERT_DIR` are honored). Plain `http`/`ws` only for `localhost` resolving to loopback only, or loopback, private IPv4, link-local, or IPv6 ULA literals: trusted LAN only. No proxies, no redirects (a non-`200` pair answer or non-`101` upgrade fails). Timeouts: TCP connect 10 s, TLS plus HTTP or WebSocket handshake 10 s, pairing 15 s in total, `ready` 10 s after `auth`. The node pings every 20 s and drops a link silent for 60 s. Reconnects back off from 1 s, doubling to 60 s, and restart at 1 s after a session that reached `ready` (for example one closed by a grant change). A pending node stays connected. A close with 1008 at any time (key revoked or not a node's, or another process connected with the same key) ends the program (exit 1) without retry; 1013 (grant changed) or any other close after `ready` reconnects after 1 s. `SIGINT` or `SIGTERM` closes the link, prints `croffle-node: stopped`, and exits 0. `CROFFLE_NODE_SCOPES` set but empty is an error. |
| Node scopes | `CROFFLE_NODE_SCOPES` (comma-separated `shell`, `files`, `screen`, or `none`; `shell,files` when unset; an empty value or unknown, duplicate, or empty names fail) lists what the node offers. Effective scopes are the engine's `ready` scopes intersected with that list, and every MCP call checks them again. At most 4 MCP tasks run at a time per link (more get JSON-RPC error `-32000`), with a 32-frame outbound queue. |
| Node MCP server | JSON-RPC 2.0, MCP `2025-06-18`: `initialize`, `ping`, `tools/list` (only the tools the effective scopes allow; `computer` only when a backend is configured), and `tools/call` with `shell` `{command}` (scope `shell`), `read_file` `{path}` and `write_file` `{path,content}` (scope `files`), and `computer` `{action}` (scope `screen`). Unknown fields are rejected. Results are `content[0]` text of at most 12 KiB or `isError` with a short fixed message; the engine shows an `isError` result as `error: <text>`. |
| Node shell | Runs `/bin/sh -c` (Windows: `cmd.exe` from the system directory) in `CROFFLE_NODE_ROOT` (required, absolute, existing; the state file may not be inside it) as the node's OS user. Commands of at most 8 KiB; stdin closed; environment cleared except a minimal `PATH` (Unix `/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin`); stdout and stderr drained together, the first 12 KiB kept, followed by the exit status. A 10 s limit, or a dropped task, kills the whole process group (Unix) or job object (Windows). Not a sandbox: see [M3 nodes](#m3-nodes). |
| Node files | Paths are relative portable names below `CROFFLE_NODE_ROOT`: no absolute, drive, or UNC paths, no `.` or `..`, no backslashes, wildcards, control characters, Windows device or stream names, or trailing dots or spaces. Every lookup is resolved beneath the root with `cap-std`, so symbolic links, hard links, and special files are refused even if the tree changes concurrently. UTF-8 only, at most 12 KiB per read or write; a write needs an existing parent directory. |
| Computer Use | Off unless `CROFFLE_CUA_DRIVER` holds the absolute path of a `cua-driver` executable. Each action starts `<path> mcp --text-only`, sends `initialize` and one `tools/call`, and closes stdin; 15 s limit, the child killed on timeout or drop, stderr discarded, `CROFFLE_*` variables removed from its environment (the rest, such as `DISPLAY`, is inherited). Actions (`type` field): `click` `{x,y,button?,count?}` (`left`, `right`, `middle`; 1 to 3), `move` `{x,y}`, `scroll` `{x,y,direction,amount?}` (`up`, `down`, `left`, `right`; 1 to 50), `type` `{text}` (1 to 2048 bytes), `key` `{key}`, `hotkey` `{keys}` (2 to 4); keys are 1 to 16 printable ASCII characters named as in Cua Driver; `x` and `y` are 0 to 16383 desktop pixels. No screenshot or other capture; images from the driver are dropped. |
| Node screen link | `open` is answered with `close` unless the effective scopes include `screen` and `CROFFLE_VNC_PORT` names a port; the node then connects only to that port on `127.0.0.1` (5 s limit) and answers `opened`. One stream at a time; a second `open` gets `close`. RFB bytes are relayed both ways in chunks of at most 65536 bytes and never logged; ending the session or dropping the stream closes the local connection. |
| Node installer | `image/install.sh --source <file\|https-url> --sha256 <64-hex> [--bin-dir <dir>]` (Linux and macOS): both arguments are mandatory and there is no default download location. The file is copied or downloaded (`https` only, TLS verified, `https`-only redirects; plain `http`, `file`, other schemes, and URLs with credentials are refused) into a private temporary directory, checked for size (at most 256 MiB), SHA-256, and executable format (ELF on Linux, Mach-O on macOS), and renamed atomically to `<bin-dir>/croffle-node` with mode 0755 (default `$HOME/.local/bin`, or `/usr/local/bin` for root). It never pairs, starts, installs a service, or edits `PATH` or profiles. The hash protects the binary, not the script: piping a downloaded script into `sh` runs whatever the server sent, so download it, read it, then run it. |
| VM image | `image/build.sh` builds a NoCloud seed for a Debian 13 cloud image from a clean commit: `artifacts` (Docker, network, operator machine) builds the node and the default engine image with both opt-in CLI arguments `0`, pulls PostgreSQL and Caddy by digests from an operator-reviewed pins file, and adds the commit's source archive and licenses; `seed` (offline, deterministic) writes `SHA256SUMS` and a `user-data` that pins its hash, the first-boot script, and one SSH public key (password login and root login off); `iso` packs it. First boot (root, once) verifies the manifest hash and every file (no unlisted, missing, symbolic-link, special, or out-of-tree files), generates fresh engine secrets on the VM into `/etc/croffle/engine.env` (0600), loads the bundled images, and starts the stack on `127.0.0.1` with `CROFFLE_AI=echo`. It installs `croffle-node` for a system user `croffle-node` (not in the `docker` group) with `/var/lib/croffle-node/{work,state}` (0700) and the wrapper `croffle-node-session`, which runs the node as that user with a fixed environment (`CROFFLE_NODE_SCOPES=shell,files`); it never pairs or starts the node and installs no VNC server or Cua Driver. Debian packages (`docker.io`, `docker-compose`) come from apt's signed repositories. |
| Web shell | Static sample content only (placeholder bots, a disabled composer and takeover, an empty preview, an About dialog), not connected to the engine or a node, and served by Vite, not by the engine. The light/dark choice is not persisted. |

The rows above describe the implementation. The quality runner tests the
engine HTTP and ingress behavior, configuration, pairing, the event log,
chat, approvals, the WebSocket, AI adapters against fake executables, wire
validation, node grants, the node link and screen relay against mock nodes
on loopback, and the node program (pairing and the link against a mock
engine, shell and files in throwaway directories, the MCP server, Computer
Use against a fake driver executable on Unix, and the screen link against
a mock VNC server on loopback). It does not start the Compose stack, a real
desktop, a real VNC server, or a real Cua Driver, so the Caddy, container,
TLS, database-role, and real-screen behavior is checked only when someone
runs it. The installer and VM image rows are tested offline by
`bash image/tests/run.sh`, which is not part of the quality runner and
does not build, download, or boot anything; the image build and first
boot are unverified.

## M2 risky actions

The `risk` module (`engine/src/risk.rs`, whose module documentation is the
detailed reference) classifies actions with
[ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md) item 6 as
the default. The owner directed that only classified risks need approval,
not every shell command or write.

- **Syntax.** `/run <command>`, `/write <path>` plus a newline and the
  contents, `/read <path>`, and `/computer <JSON object>` (M3), optionally
  with `@<node-id>` (a positive integer) after the verb. Anything else,
  including malformed commands and a `/computer` argument that does not
  start with `{`, is plain chat and is never gated. Every `/computer`
  action needs approval.
- **Allowed without approval:** ordinary commands such as `pwd`, `ls`,
  `echo`, `printf`, `cat`, `git status`, pipelines and lists such as
  `ls | grep x` or `cd web && pnpm test`, running a project program such
  as `python3 app.py`, writes to project-relative paths (and `/tmp`), and
  reads of anything except credentials. Allowed by the classifier does not
  mean possible on the node: `/write` and `/read` paths are still confined
  to the node's root, so absolute paths such as `/tmp/x` are refused there.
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
- **Execution.** In M2 no node existed and every authorized action ended
  with "node unavailable". Since M3 the engine still never executes action
  text itself; it sends released actions to a node
  ([M3 nodes](#m3-nodes)). Approval never widens a node's scopes or root.
- **Shared approval.** Any active device can approve, including a stolen
  but not yet revoked one; the operator CLI is the only revocation path.

## M3 nodes

[ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
(proposed; node trust, transport, and viewing defaults approved by the
owner) adds self-hosted nodes. The details are in the
[implementation table](#implementation-boundaries). Known risks:

- **Shell scope is the OS user's authority.** A granted and locally
  offered `shell` scope lets every active device run any command as the
  user running `croffle-node`; only classified risks wait for approval.
  The cleared environment, closed stdin, 10-second limit, process-group or
  job cleanup, and output bound limit one command; they do not stop it
  from reading or changing anything that user can, using the network, or
  starting processes that leave the group or job. The root directory is
  only the working directory for shell commands. Run the node as a
  dedicated, unprivileged user on a machine you are willing to hand over,
  and offer `shell` only where that is acceptable (`CROFFLE_NODE_SCOPES`).
- **Files scope is confined to the root.** It is the narrower capability,
  but anything inside `CROFFLE_NODE_ROOT` can be read and replaced. Keep
  credentials and the node state file out of it (the node refuses a state
  file inside the root).
- **Screen scope.** `computer` actions are input to the logged-in desktop:
  typing and clicking can do anything that user can, including in signed-in
  browsers. Every one needs approval, but an approver sees only the JSON,
  not the screen. The live view relays everything on that screen to every
  active device that opens it; the RFB stream may carry keystrokes and,
  depending on the VNC server, a VNC password. The VNC server should listen
  on loopback only and require its own authentication; any local user can
  reach a loopback port. One viewer at a time per node; there is no
  exclusive control, so a viewer and `computer` actions can act at once.
- **Cua Driver.** It is a separately installed, MIT-licensed program that
  runs with the node user's desktop rights. Its upstream telemetry is on by
  default (turn it off with `cua-driver telemetry disable`) and its default
  permission mode (`standard`) is promptless. croffle does not install,
  update, pin, or verify it, and does not use the AGPL `cua-perception`
  extension or SoM package, Cua Spaces, or `cuabot`.
- **Node key.** The state file holds the engine URL and the node key in
  clear text, protected only by file permissions (mode 0600 checked on
  Unix, not checked on Windows). Anyone who reads it can act as the node
  and receive its tasks. Revoke a lost node with `croffle-engine revoke
  <id>` and pair it again; there is no key rotation.
- **Transport.** On plain `http`/`ws` the node key, tasks, results, and the
  screen stream travel in clear (see
  [Local network transport](#local-network-transport)). Use `https`/`wss`
  outside a trusted LAN.
- **A compromised engine or device** can use every granted scope. The
  node's own scope list, root confinement, and the absence of any inbound
  listener are the node's defenses; nothing on the node asks its user
  before acting.
- **Grant changes** take effect when the node reconnects: the engine
  closes the link within about 2 seconds of a change made by the CLI and
  at once for one made in the app. When a link ends, the node abandons the
  tasks of that link, which kills a running command's process group or
  job.
- **Platforms.** Shell, file, and process-cleanup code has Unix and
  Windows branches. Which of them the quality runner executes depends on
  its host (Linux in CI); Windows and macOS paths and every real-desktop
  path are unverified.

## Opt-in AI CLIs

The owner approved installing the Codex and Claude Code CLIs only into a
private operator build
([ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md) item 8).

- **Build arguments.** `INSTALL_CODEX_CLI` and `INSTALL_CLAUDE_CLI`, each
  `0` (default) or `1`; any other value fails the build. Compose passes
  only these two from the env file. The default build downloads nothing
  extra.
- **Sources and checks.** Codex (OpenAI, Apache-2.0, with bundled
  third-party components such as ripgrep, bubblewrap, and GStreamer
  libraries) comes from the official GitHub release package for
  `x86_64` or `aarch64` Linux, checked against a SHA-256 pinned per
  architecture in `deploy/engine.Dockerfile`, and is installed to
  `/opt/codex`. Claude Code (Anthropic, proprietary) comes from Anthropic's
  release bucket; its release manifest signature is verified against
  Anthropic's signing key fingerprint pinned in the Dockerfile, then the
  binary against the SHA-256 in that manifest. Versions are pinned as
  build arguments (`CODEX_CLI_VERSION`, `CLAUDE_CLI_VERSION`); a version
  change needs matching digests. Only `amd64` and `arm64` are supported.
  Build-only tools (curl, gpg, jq, and others from Debian, unpinned) stay
  in a throwaway stage. The build runs each CLI's `--version` as the
  non-root user; it performs no login.
- **No redistribution.** An image built with either argument is for the
  operator's own use: do not push, publish, or share it. The VM image
  build passes no build arguments, so its bundle never contains these
  CLIs.
- **Egress.** The build needs HTTPS access to the vendors' download hosts
  and Debian mirrors only when opted in. At run time the engine reaches
  the providers only with `deploy/compose.egress.yaml`, which gives it
  unfiltered outbound access; that also widens what a compromised engine
  can reach.
- **Credentials.** Unchanged from M2: imported with `croffle-engine
  import`, sealed in PostgreSQL under `CROFFLE_ACCOUNT_KEY`, and decrypted
  only into a RAM-backed directory for one run. croffle performs no vendor
  login; subscription terms remain the operator's risk.
- **Unverified.** No opted-in image was built or run as part of this
  work, and no real CLI was called.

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
  the node checks its granted scopes again (implemented in M3 as a
  default, [ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)).
- End a revoked node's live connections immediately (M3 closes a node link
  within about 2 s, like devices in M2).
- Relay the VNC stream through the engine behind device authentication
  instead of exposing VNC on its own port (implemented in M3; the owner
  approved it as a default).
- Gate both screen control and live viewing with the node's `screen` scope
  (implemented in M3 as a default).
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
  credentials in PostgreSQL instead of keeping CLI auth state on volumes,
  which the owner approved as a refinement of
  [ADR 0002](adr/0002-engine-runtime.md).
- Which of the proposed mitigations above become decisions.
- Node key rotation, a node-side confirmation before shell or screen
  actions, and whether a VNC server's own password should be required by
  croffle ([ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)).
- Whether croffle should pin Cua Driver's permission mode or version, and
  how its Windows and Linux support is verified.
- Whether a legal review of the Apache-2.0 node's independent wire
  implementation and of the VM image's AGPL binaries is wanted.
- Whether `croffle-proto` keeps rejecting unknown fields once a schema
  compatibility policy exists ([ADR 0003](adr/0003-transport-and-wire-format.md)).
