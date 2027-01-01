# 0006 — Reverse proxy and TLS

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner
- Note (2026-12-19): for local and local-network use, the TLS requirement
  below is replaced by the owner's direction recorded in the proposed
  [0015](0015-local-network-transport-and-ingress.md): plain HTTP by
  default, HTTPS as an optional Compose profile. Caddy as the reverse proxy
  and TLS for public exposure still stand. The text below is unchanged.
- Note (2026-12-31): the proposed
  [0372](0372-public-domain-in-the-compose-stack.md) gets certificates in the
  Compose stack over ports 80 and 443, as an opt-in. The other options below
  stay open.
- Note (2027-01-01): proposed
  [0406](0406-one-caddy-in-every-ingress-mode.md) supersedes 0372's
  profile layout with explicit local-CA/public overrides of one `caddy`
  service. The earlier notes and decision below remain history.

## Context

The engine is the only component exposed to the network, through a single
port (see [0001](0001-product-scope-and-architecture.md)). Pairing tokens,
device keys, and live screen streams travel over that connection, so it must
use TLS (see [0007](0007-pairing-and-authentication.md)). Self-hosters should
not have to manage certificates by hand.

Nothing described here is implemented yet.

## Decision

- **Caddy** is the reverse proxy in front of the engine.
- Caddy's **automatic certificate** management provides TLS.

## Alternatives considered

- Other reverse proxies (for example nginx or Traefik): not evaluated in depth.
  Caddy was chosen together with its automatic certificates; no comparison was
  made.
- Terminating TLS inside the engine: not evaluated in depth.

## Consequences

- Certificate issuance and renewal are delegated to Caddy.
- Caddy is another component to configure and keep updated.
- The default ACME HTTP-01 challenge conflicts with the single-port rule; see
  Open questions.

## Open questions

- ACME HTTP-01 needs ports 80/443 to be reachable, which conflicts with
  exposing only the engine port. Options under consideration:
  - **DNS-01** challenge, which needs no inbound port but requires DNS provider
    credentials.
  - **Certificate provisioning by the OLLO platform** for OLLO cloud VMs.
- How self-hosters outside OLLO obtain certificates under whichever option is
  chosen.
- Whether Caddy runs as a container in the Compose stack
  ([0002](0002-engine-runtime.md)) or elsewhere.
