# 0015 — Local network transport and ingress policy

- Status: proposed
- Date: 2026-12-19
- Deciders: project owner
- Note: the project owner directed this change on 2026-12-19 (plain HTTP
  by default, local network only, HTTPS as an option). The details below
  are the implementation defaults drafted for it; the ADR is not accepted.
- Note (2026-12-26): [0159](0159-independent-accounts.md) (proposed)
  keeps the ingress policy and adds a stricter check for a room exchange:
  HTTPS between installations, not plain HTTP on the LAN. Only loopback
  testing uses HTTP. This does not make the app's own connection secure.
- Note (2026-12-31): [0372](0372-public-domain-in-the-compose-stack.md)
  (proposed) adds an opt-in profile for a public domain. The defaults and the
  engine's address policy below are unchanged.
- Note (2027-01-01): proposed
  [0406](0406-one-caddy-in-every-ingress-mode.md) supersedes 0372 and
  replaces the second-service/profile layout in item 2 with an override
  of the single `caddy` service. Base HTTP and trusted-LAN binding, local-CA
  localhost TLS, proxy headers and engine address policy remain. Public
  mode forces the plain app HTTP publication to loopback. The original
  profile references below are historical.

## Context

[0006](0006-reverse-proxy-and-tls.md) requires TLS on the engine connection.
The M1 Compose stack met it with Caddy's internal CA on loopback
([0014](0014-m1-workspace-and-tooling.md), item 7). A certificate from a
private CA is a blocker for iOS clients: installing and trusting a local
root on every device is hard, and public certificates are still an open
question in 0006. The owner chose to reach the engine without TLS, but only
from the local network.

## Decision

This replaces the TLS requirement of 0006 for local and local-network use.
Caddy stays the reverse proxy; public exposure still needs TLS.

1. **Plain HTTP by default.** The Compose service `caddy` serves HTTP on
   `${CROFFLE_BIND_ADDR:-127.0.0.1}:8080`. To reach it from the LAN the user
   sets `CROFFLE_BIND_ADDR` to the host's LAN interface address. There is
   no `0.0.0.0` default. Clients use `http://` and `ws://`.
2. **HTTPS as an option.** The Compose profile `https` adds a second
   service, `caddy-https`, on `${CROFFLE_BIND_ADDR:-127.0.0.1}:8443` with
   `tls internal` for `https://localhost:8443` only. The HTTP service keeps
   running. No ACME, no redirect, and the CA is not installed anywhere.
3. **Address policy in the engine.** The engine accepts a client only if
   its address is loopback, private IPv4 (RFC 1918), IPv6 unique local, or
   link-local. IPv4-mapped IPv6 addresses are checked as IPv4.
   `CROFFLE_ALLOW_PUBLIC=1` also admits public addresses; unset or `0`
   keeps the default, and any other value stops startup. Unspecified,
   multicast, and broadcast addresses are always rejected. Every rejection
   is the same `403` with `{"error":"forbidden"}`, before routing.
4. **Trusted proxy proof.** With `CROFFLE_PROXY_KEY` set (exactly 64
   hexadecimal characters), every request from a non-loopback peer must
   carry that key in `X-Croffle-Proxy-Key`, and the client address is taken
   from its single `X-Forwarded-For` value. Both the peer and the forwarded
   address must pass the policy. Missing or wrong proof, duplicate
   headers, lists, ports, and malformed addresses are rejected. A direct
   loopback request without proof and without `X-Forwarded-For` (the
   container health check) is allowed. The key is compared in constant
   time, never logged, and invalid values stop startup. It is optional for
   a bare engine and required by Compose (`openssl rand -hex 32`).
5. **Caddy owns forwarding headers.** Both Caddy services set
   `X-Croffle-Proxy-Key` from `{env.CROFFLE_PROXY_KEY}` at runtime, replace
   `X-Forwarded-For` with the peer address Caddy sees, and remove
   `Forwarded`, `X-Forwarded-Host`, `X-Forwarded-Proto`,
   `X-Forwarded-Port`, `X-Forwarded-Server`, and `X-Real-IP`. Config
   persistence, the admin API, and access logs are off, so the key is not
   written by Caddy.
6. **Without a key** the engine checks only the direct peer address and
   rejects requests that carry `X-Croffle-Proxy-Key` or `X-Forwarded-For`.
   `Forwarded` and `X-Real-IP` are always rejected. After admission the
   engine strips the proxy headers and attaches the client address to the
   request for later rate limiting.

## Alternatives considered

- Keep HTTPS with the internal CA as the only mode: rejected by the owner;
  iOS clients need the local root installed and trusted.
- Public certificates (ACME HTTP-01 or DNS-01): still open in 0006; they
  need public DNS, open ports, or provider credentials.
- Bind to `0.0.0.0` by default: rejected; it exposes the engine on every
  interface, including public ones.
- Trust `X-Forwarded-For` from any private peer: rejected; any LAN host
  could forge it.
- Address checks only in Caddy: not chosen; the engine checks again as
  defense in depth.

## Consequences

- Traffic on the LAN is plaintext. Anyone on the same network can read or
  change it, including pairing tokens and device keys once they exist. The
  address policy is not authentication and does not protect against a
  hostile LAN; see [security.md](../security.md#local-network-transport).
- The bind address is the primary control. The address check can be
  weakened when Docker rewrites source addresses (userland proxy, rootless
  Docker) or when NAT, VPN, or tunnels make outside traffic look local.
- iOS apps need an App Transport Security exception for local networking
  and the local network permission; browsers treat `http://` LAN origins as
  insecure contexts.
- The HTTPS profile works only for `localhost` on the host itself.
- M1 behavior from 0014 item 7 is kept in that ADR as history.

## Open questions

- Certificate provisioning for public exposure, still open in
  [0006](0006-reverse-proxy-and-tls.md).
- Host and `Origin` checks against DNS rebinding and cross-site WebSocket
  use, once routes beyond `/healthz` exist.
- Whether the iOS app may connect by IP address or only by `.local` name.
