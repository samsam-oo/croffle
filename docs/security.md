# Security notes and threat model

- Status: living skeleton
- Date: 2026-12-19

Only the M1 skeleton and the ingress policy described under
[Implementation boundaries](#implementation-boundaries) exist; none of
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
  require approval. Which actions count as risky is still to be defined.

### Telemetry

- Telemetry and crash reports are on by default, and the user is asked at
  first start with an explicit opt-out.
- Reports never contain secrets, tokens, keys, or user content (chat
  messages, screen contents, files, command output).

## Implementation boundaries

What the code actually exposes. These are implementation defaults from
[ADR 0014](adr/0014-m1-workspace-and-tooling.md) and
[ADR 0015](adr/0015-local-network-transport-and-ingress.md) (both proposed),
not decisions. There is no authentication, pairing, bots, node capabilities,
screen control, channels, push, or telemetry yet, so none of those
boundaries exist.

| Surface | Behavior |
|---|---|
| Engine ingress | Before routing, the client address must be loopback, private IPv4 (the three RFC 1918 ranges), link-local (IPv4 RFC 3927, IPv6 `fe80::/10`), or IPv6 ULA (`fc00::/7`); IPv4-mapped IPv6 is checked as IPv4. Unspecified, multicast, and broadcast addresses are always rejected. With `CROFFLE_PROXY_KEY`, non-loopback peers must send exactly one matching `X-Croffle-Proxy-Key` (constant-time compare) and exactly one `X-Forwarded-For` holding one bare IP; peer and client both pass the policy. Without a key, any `X-Croffle-Proxy-Key` or `X-Forwarded-For` is rejected. `Forwarded` and `X-Real-IP` are always rejected. A loopback request without proof or `X-Forwarded-For` is allowed (health check). Every rejection is the same `403` `{"error":"forbidden"}`. Proxy headers are stripped after admission. |
| Engine HTTP | Only `GET`/`HEAD /healthz`: `200` when a database check succeeds within 2 s, otherwise `503` without error details. Everything else gets a fixed JSON error (`400` query string, `404`, `405`, `413` any body, `414` URI over 2 KiB, `431` over 64 headers or 16 KiB head, `503` after 10 s). HTTP/1.1 only, 10 s header-read timeout, at most 512 connections. No CORS headers; `no-store`, `nosniff`, `no-referrer`, and a `default-src 'none'` CSP on every response. No debug endpoints. |
| Engine config | `DATABASE_URL` (required), `BIND_ADDR` (default `127.0.0.1:3000`), `RUST_LOG` (one level, default `info`; dependencies fixed at `warn`), `CROFFLE_ALLOW_PUBLIC` (unset or `0`; only `1` admits public addresses; anything else fails), `CROFFLE_PROXY_KEY` (optional, exactly 64 hex characters; never logged or echoed). Invalid configuration or an unreachable database stops startup. The database URL is never logged. The database client has no TLS, so `sslmode=require` fails closed. |
| Engine database | The first migration creates a private `croffle` schema with no product tables and revokes access from `PUBLIC`. |
| Engine logs | One JSON line per request: method, route template (never the raw path or query), status, latency; a rejected request logs only `403` and a reason category, never addresses or header values. No headers or bodies; database errors only as a category and SQLSTATE. |
| Compose stack | Only Caddy is published: service `caddy`, plain HTTP on `${CROFFLE_BIND_ADDR:-127.0.0.1}:8080`. Profile `https` adds `caddy-https` on the same address, port `8443`, with `tls internal` for `localhost` only: no ACME, no redirect, CA not installed anywhere. Both set the proxy key at runtime, replace `X-Forwarded-For` with the peer address, and drop other forwarding headers; admin API, config persistence, and access logs are off. The engine and PostgreSQL are on an internal network with no egress and no published ports. `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`, and `CROFFLE_PROXY_KEY` are required; [`.env.example`](../.env.example) holds placeholders only, and a local `.env` is never committed. |
| Containers | Engine: distroless non-root image (UID 65532), read-only root filesystem, all capabilities dropped, `no-new-privileges`. PostgreSQL: runs as `postgres`, all capabilities dropped, `no-new-privileges`. Caddy: image default root user but all capabilities dropped, read-only, `no-new-privileges`. |
| Database roles | The `postgres` superuser is used only for bootstrap and only over the local socket. The engine connects as `croffle_engine` (login, no superuser, create-database, create-role, replication, or RLS bypass), owner of database `croffle` only so that it can run migrations. `CONNECT`/`TEMP` on database `postgres` is revoked from `PUBLIC`. |
| Test database | Throwaway clusters on a private Unix socket with no TCP listener and trust authentication, removed after the run ([quality.md](quality.md#gate-commands)). |
| Wire schema | `croffle_proto` validates before trusting input: size limits before parsing, canonical encodings only, required fields (defaults in [ADR 0014](adr/0014-m1-workspace-and-tooling.md)). Nothing sends or receives these messages yet. |
| Node | Offline binary with no dependencies, network access, or capabilities. `croffle-node --version` prints the version; any other input prints usage to stderr and exits 64. |
| Web shell | Static sample content only (placeholder bots, a disabled composer and takeover, an empty preview, an About dialog), not connected to the engine or a node, and served by Vite, not by the engine. The light/dark choice is not persisted. |

The rows above describe the implementation. The quality runner tests the
engine HTTP and ingress behavior, configuration, wire validation, and node
binary; it does not start the Compose stack, so the Caddy, container, TLS,
and database-role rows are checked only when someone runs the stack.

## Local network transport

[ADR 0015](adr/0015-local-network-transport-and-ingress.md) (proposed)
trades transport security for easy local access. Known risks:

- **Plaintext.** HTTP and `ws://` on the LAN can be read and changed by
  anyone on the same network or Wi-Fi, or by ARP or DNS spoofing. Once
  pairing exists, pairing tokens and device keys would travel in clear.
  Use it only on a trusted network; it is not safe on a hostile, shared,
  guest, or public LAN. The HTTPS profile covers only `localhost` on the
  host.
- **Not authentication.** The address policy keeps public addresses out;
  every device on the LAN still passes it. Until pairing exists, anything
  on the LAN can reach every engine route.
- **Source rewriting.** Docker's userland proxy (for example an IPv6
  client reaching the IPv4 bridge) and rootless Docker can show Caddy a
  private gateway address instead of the client. Router NAT with hairpin or
  source rewriting, VPN subnet routers, and tunnels on the LAN can make
  outside traffic look local. The bind address is the primary control; the
  address check is defense in depth. Never forward a router port to it.
- **DNS rebinding.** A website open on any LAN device can rebind its name
  to the engine address; the request comes from a private address and
  passes the policy. Host and `Origin` checks are open (ADR 0015).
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
- Certificate provisioning for public exposure
  ([ADR 0006](adr/0006-reverse-proxy-and-tls.md)).
- Host and `Origin` checks against DNS rebinding, and whether the iOS app
  connects by IP address or `.local` name
  ([ADR 0015](adr/0015-local-network-transport-and-ingress.md)).
- Mitigations for prompt injection from untrusted content.
- Which stored credentials count as account tokens: CLI auth state on volumes
  ([ADR 0002](adr/0002-engine-runtime.md)), channel bot tokens
  ([ADR 0009](adr/0009-channels-and-push.md)), or both.
- Which of the proposed mitigations above become decisions.
- Whether `croffle-proto` keeps rejecting unknown fields once a schema
  compatibility policy exists ([ADR 0003](adr/0003-transport-and-wire-format.md)).
