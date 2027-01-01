# 0406 — One Caddy in every ingress mode

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner
- Owner direction: merge the Caddy containers into one in every ingress mode.
  This direction does not individually approve the implementation details below.
- Supersedes [0372](0372-public-domain-in-the-compose-stack.md). Amends only
  the service/profile layout of
  [0015](0015-local-network-transport-and-ingress.md); its base HTTP,
  trusted-LAN opt-in and engine address policy remain.

## Context

The base Compose stack runs `caddy` for plain HTTP. The old `https` and
`public` profiles add `caddy-https` and `caddy-public` beside it. The owner
requires one Caddy container, not a second proxy for each TLS mode.

Public ingress must retain plain app HTTP on host `127.0.0.1:8080` without
exposing it on another interface, even if an existing environment selects a
LAN or wildcard `CROFFLE_BIND_ADDR`. Public port 80 must serve only ACME
challenges and HTTPS redirects, never the app in clear. It cannot share
container port 8080 with the existing plain app HTTP listener.

Existing certificates and trust must survive the layout change. The volume
`caddy-public-data` holds public certificates and the ACME account;
`caddy-data` holds the local CA private key. A public-facing Caddy must never
mount that local CA key. Existing commands must not silently lose TLS when
the old profiles disappear.

## Decision

The following is the proposed implementation of the owner's consolidation:

1. **One service, `caddy`.** Keep `deploy/compose.yaml` as the base. It serves
   plain HTTP on `${CROFFLE_BIND_ADDR:-127.0.0.1}:8080`, with the existing
   explicit trusted-LAN opt-in. Do not add another Caddy service for TLS.
2. **Choose exactly one TLS override, or neither.**
   - `deploy/compose.https.yaml` changes `caddy` to serve local-CA
     `https://localhost:8443` on the existing `CROFFLE_BIND_ADDR` binding,
     while retaining the base HTTP listener and binding. There is no ACME,
     HTTP-to-HTTPS redirect or automatic installation of the local CA into
     a trust store. The certificate still names only `localhost`.
   - `deploy/compose.public.yaml` changes that same service to serve the
     public name on host TCP 443 → container 8443. Host TCP 80 → container
     8081 is only for ACME and redirects. Host `127.0.0.1:8080` → container
     8080 remains plain app HTTP, forced to loopback regardless of
     `CROFFLE_BIND_ADDR`.
   - Do not combine the two ingress files. Either may be combined with
     `deploy/compose.browser.yaml` and other applicable overrides. Pass the
     complete chosen file list on every later Compose command.
3. **Replace lists explicitly.** Use `!override` where ports, data mounts and
   temporary mounts need replacement rather than Compose's list merging.
   Require Docker Compose **2.24.4 or newer**. In particular the public
   override must not inherit a LAN HTTP publication or a local CA mount.
4. **Keep certificate storage and trust separate.** Local-CA TLS reuses
   `caddy-data`; public TLS reuses `caddy-public-data`, never `caddy-data`.
   Keep all existing named volumes and their names. Do not rename the
   Compose project during the transition. Plain HTTP needs no certificate
   volume. Do not combine or copy the two certificate stores.
5. **Keep domain validation and admission unchanged.** Retain the shell
   guard that starts public Caddy only for one full bare DNS name in
   `CROFFLE_DOMAIN`, rejecting an empty value, URL, port, IP, wildcard or
   list. Public certificates remain Caddy's automatic ACME certificates,
   with direct DNS and reachable ports 80/443, not DNS-provider credentials.
   Keep `CROFFLE_ALLOW_PUBLIC=0` by default: admitting public client
   addresses remains the operator's separate explicit choice of `1`.
   Do not change the engine's address policy, proxy key or the shared
   `engine-proxy.caddyfile` header contract.
6. **Reject the retired profiles before starting containers.** Commands
   with `--profile public`, `--profile https`, or either name in
   `COMPOSE_PROFILES` fail Compose validation, including `config -q` and
   before `up` can start anything. Do not leave a successful command that
   merely starts plain HTTP. Remove these names from the env file, shell
   and CLI, without dropping unrelated profiles.
7. **Upgrade without discarding the installation.** Follow the
   [exact upgrade commands](../../README.md#upgrade-an-existing-ingress-installation):
   preserve the original project name, env file and shell environment,
   engine/browser image selections and **all original unrelated `-f`
   overrides**, including the browser file when it was used. Remove only
   the legacy ingress profile and add the chosen ingress file. Run
   `config -q`, then `up -d --no-build --remove-orphans`, using the same
   complete invocation for each. Do not use `-v` or `down --volumes`.
   Inspect the orphan-removal scope first: leaving out an unrelated file
   can remove its services. Remove the old `caddy-public`/`caddy-https`
   containers as orphans, then inspect `logs caddy` and the relevant HTTP
   and HTTPS health endpoints. Use service name `caddy` for log and local
   root-certificate export commands in every mode.

`CROFFLE_BROWSER_IMAGE` still selects a prebuilt browser image, and `up`
still does not pull it or the engine image. This changes Compose ingress
only, not [Dokploy's Traefik ingress](0230-direct-traefik-ingress-on-dokploy.md),
Rust, the database or its migrations.

## Alternatives considered

- **Keep separate TLS services:** conflicts with the owner's one-container
  direction and retains duplicate ingress services.
- **Switch sites within profiles on one service:** profiles select services,
  not a mutually exclusive replacement of their ports, command and mounts.
  Explicit override files follow the existing browser-override convention.
- **Keep public port 80 on container 8080:** conflicts with the retained
  plain app HTTP listener. Container 8081 separates redirect/ACME traffic.
- **Append public ports to the base list:** can retain a LAN/wildcard app
  HTTP publication. Public mode must replace the list and force loopback.
- **Share the local CA data with public Caddy:** exposes a trusted CA's
  private key to the internet-facing container. The stores stay separate.
- **Silently ignore the retired profiles:** can leave an existing HTTPS
  installation running only HTTP. Validation failure requires migration.

## Consequences

- Every supported ingress choice has one Caddy container, one service name
  for operations, and the existing proxy-header and engine-admission policy.
- TLS mode is now part of the Compose file list, not an env-only profile
  selection. Both ingress overrides together are unsupported. A later custom
  override can undo the port or volume isolation; operators must preserve
  those boundaries when composing their own files.
- Public HTTPS still exposes the whole app, not just webhooks or federation.
  The address policy is not authentication, and Docker source rewriting can
  make an external client look private even with public admission disabled.
  See the [threat model](../security.md#public-domain). Stopping `caddy`
  closes public and local ingress together.
- The local-CA mode still leaves base HTTP available, including its explicit
  trusted-LAN binding when selected. It does not make hostile LANs safe or
  issue certificates for LAN names or IP addresses.
- Preserving the project and volume names reuses public certificates, ACME
  state and local trust rather than requesting new certificates or creating
  a new local CA. `--remove-orphans` removes legacy service containers, not
  a reason to delete their volumes.
- Public ACME issuance, IPv6 clients and certificate renewal remain
  unverified.

## Open questions

- Public certificate provisioning where ports 80/443 cannot be opened,
  including DNS-01 and OLLO platform provisioning, remains open under
  [0006](0006-reverse-proxy-and-tls.md) and
  [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
- Docker source rewriting and how to retain a real IPv6 client address
  remain outside this service-layout change. No new proxy trust is added.
