# 0230 — Direct Traefik ingress on Dokploy

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)

## Context

Dokploy already routes domains and terminates TLS with Traefik. Putting
Caddy between Traefik and the engine adds a second proxy that must decide
which forwarding headers to trust. Traefik's container address can change.
The engine's normal keyless mode deliberately rejects forwarded addresses.

## Decision

For [Dokploy Raw Compose](../../deploy/dokploy/compose.yaml) only, use
Dokploy Domains to route HTTPS and secure WebSockets through Traefik to
`engine:3000` over HTTP. Do not publish the engine port. This is an
alternative to the Caddy path in [0006](0006-reverse-proxy-and-tls.md)
and [0015](0015-local-network-transport-and-ingress.md), not a replacement
for the defaults in other deployments.

- Set `CROFFLE_TRAEFIK_HOST` to the single bare DNS hostname from
  `CROFFLE_DOMAIN`. It cannot be combined with `CROFFLE_PROXY_KEY`.
  Leaving it unset preserves the existing direct and Caddy modes.
- Traefik must be the outermost proxy and replace untrusted forwarding
  headers. Only trusted workloads may reach the engine. Its immediate peer
  must be loopback, private IPv4, IPv6 unique local or link-local, even
  when public clients are allowed. The only unforwarded exception is a
  loopback `GET /healthz` without a query for the container health check.
- Require one `Host` and one `X-Forwarded-Host` matching the configured
  name without a port, ignoring ASCII case. Require one bare IP each in
  `X-Real-IP` and `X-Forwarded-For`, equal after normalization. Require
  one `X-Forwarded-Proto`: `https`, or `wss` only for a GET WebSocket
  upgrade. Both count as secure. Reject `Forwarded` and
  `X-Croffle-Proxy-Key`. Strip forwarding and proxy proof headers before
  routing, including `X-Real-IP`, `X-Forwarded-Server` and `X-Forwarded-Port`.
- Apply the existing address policy to the forwarded client. Keep
  `CROFFLE_ALLOW_PUBLIC=0` unless public access is intentional. Separately,
  `CROFFLE_PUBLIC_HOOKS=1` allows public clients for HTTPS `POST /hooks/{id}`
  only (32 lowercase hex digits, no query). Webhook signatures still apply.

## Alternatives considered

- Keep Caddy behind Traefik: retains the keyed hop but still requires
  trusting the client address supplied to Caddy by the first proxy.
- Pin Traefik's IP: a container replacement can break ingress.
- Add a shared secret at Traefik: requires configuring and rotating a
  secret outside the Raw Compose file and Domains route.

## Consequences

The network, not the hostname or matching headers, establishes trust.
Any workload that can reach the engine over an allowed address can forge
both the client address and the secure transport indication. The internal
hop is plaintext. Do not use this mode on an untrusted shared network.
Application authentication remains necessary. See [security](../security.md).

Both the CLI installer and engine require `CROFFLE_ENGINE_IMAGE` pointing
to a compatible build. Build the current Dockerfile locally or supply such
an image; `preview-7af502fffa` does not implement this mode.

## Open questions

None yet.
