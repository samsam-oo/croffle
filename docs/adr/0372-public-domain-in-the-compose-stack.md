# 0372 — Public domain in the Compose stack

- Status: superseded by 0406
- Date: 2026-12-31
- Deciders: project owner
- The owner approved the change on 2026-12-31: a self-hoster serves croffle
  on a public domain with automatic HTTPS, and uses the published browser
  image, through `.env` alone, with unchanged defaults.
- Drafted for this change and not approved individually: everything else
  below.
- Note (2027-01-01): [0406](0406-one-caddy-in-every-ingress-mode.md)
  supersedes this ADR with one `caddy` service and explicit ingress
  override files. The original decision and verification below are retained
  as history.

## Context

[0006](0006-reverse-proxy-and-tls.md) chose Caddy with automatic certificates
for public exposure but left open how to get them, because the ACME HTTP-01
challenge needs port 80. [0015](0015-local-network-transport-and-ingress.md)
then shipped plain HTTP for the local network and HTTPS for `localhost` only.
Whoever wanted a public name had to write a Caddy site and a Compose override
by hand, where a mistake in the forwarding headers or the site address opens
more than intended. The browser image could not be chosen either: the local
name was fixed in `deploy/compose.browser.yaml`.

## Decision

1. **Profile `public`.** `deploy/compose.yaml` gets a third Caddy service,
   `caddy-public`, with the hardening and proxy headers of the other two. It
   serves `https://$CROFFLE_DOMAIN` and publishes ports 80 and 443 on every
   interface. Caddy gets and renews the certificate with its default ACME
   authorities over those two ports. Port 80 otherwise only redirects to
   HTTPS. No DNS provider credentials and no ACME e-mail address.
2. **One name, or nothing.** The service starts Caddy only if
   `CROFFLE_DOMAIN` is one full DNS name. An empty value, a list, a wildcard,
   a port, a URL or an IP address ends it with a message that names the
   variable. The variable is not required by Compose itself, which would
   demand it from stacks without the profile too.
3. **The address policy stays the engine's.** `CROFFLE_ALLOW_PUBLIC` keeps its
   default `0`. The profile does not change it: opening the engine to the
   internet stays a separate, explicit setting.
4. **Certificates on their own volume,** `caddy-public-data`, not the volume
   of the `https` profile. The public service never holds the private key of
   the local CA that devices were told to trust.
5. **`CROFFLE_BROWSER_IMAGE`** selects the browser image, as
   `CROFFLE_ENGINE_IMAGE` does the engine's: unset means the local build, and
   `up` never pulls either.

This settles certificate provisioning for the Compose stack only. Dokploy
keeps [0230](0230-direct-traefik-ingress-on-dokploy.md).

## Alternatives considered

- **DNS-01 challenge.** Needs no open port 80, but credentials for the DNS
  provider and a Caddy build with that provider's module.
- **`${CROFFLE_DOMAIN:?}` in Compose.** Compose evaluates disabled profiles as
  well, so every existing stack would stop with an error.
- **A separate Compose file.** One more `-f` on every command, although a
  profile can be switched on in `.env`.
- **Sharing `caddy-data`.** Works, but puts the local CA's key into the
  service that faces the internet.
- **Setting `CROFFLE_ALLOW_PUBLIC=1` with the profile.** Not chosen: Compose
  cannot tie a variable to a profile, and the setting affects every route.

## Consequences

- The whole app is reachable from the internet, not single paths. Whoever
  wants only webhooks or federation exposed still needs a site of their own.
  See [security](../security.md#public-domain).
- Ports 80 and 443 of the host must be free and reachable, which departs from
  the single exposed port of [0001](0001-product-scope-and-architecture.md)
  for those who choose the profile.
- With a wrong domain the container keeps restarting and repeats its message
  in the log; `up` itself reports no error.
- Checked with a local CA and a stand-in for the engine only. No certificate
  from a public authority has been requested, and no real domain, IPv6
  client or renewal was tried.

## Open questions

- Certificates where ports 80 and 443 cannot be opened, and for OLLO cloud VMs
  ([0006](0006-reverse-proxy-and-tls.md)).
- Whether the engine should learn the real address of IPv6 clients, which
  Docker's proxy hides.
