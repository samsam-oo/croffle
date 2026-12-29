# 0236 — Browser sandbox on Dokploy without a host profile

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)
- The owner asked to avoid installing a seccomp file on the host and to
  support Windows or Mac desktop sites. The launch method and defaults
  below are proposals, not accepted requirements.
- Proposed amendment: [0262](0262-one-desktop-identity-for-the-browser.md)
  replaces only item 3: the setting also covers `navigator.platform` and
  client hints, and `linux` is the default outside Dokploy.
- Proposed amendment: [0299](0299-the-default-browser-says-linux-everywhere.md)
  makes `linux` the default on Dokploy too.

## Context

The [Dokploy Raw template](../../deploy/dokploy/compose.yaml) runs the
[default browser](0079-browser-for-bots-on-a-node.md) separately from
the engine. Docker's default seccomp filter blocks namespace calls that
Chromium needs to sandbox hostile pages. Compose reads a `security_opt`
profile on the host before it creates the container. Without the file,
deployment fails before the browser can start.

## Decision

Extend [0079](0079-browser-for-bots-on-a-node.md) item 10 for the Linux
amd64 Dokploy browser only. Ordinary Compose and `pnpm dev` continue to
have Docker apply the JSON profile.

1. In a separate image build stage, use libseccomp via `python3-seccomp`
   to compile the [existing policy](../../deploy/browser/seccomp.json)
   for a process with no capabilities. Copy the BPF filter into the
   read-only runtime image.
2. Pair `seccomp:unconfined` with a fixed entrypoint in Raw Compose:
   `/usr/bin/setpriv --seccomp-filter /usr/share/croffle/browser-seccomp.bpf -- /usr/local/bin/croffle-browser`.
   Docker init starts `setpriv` without a shell. It installs the kernel
   filter before executing the service. Keep UID 65532, all capabilities
   dropped, `no-new-privileges`, a read-only root and Chromium's own
   sandbox. Never pass `--no-sandbox` to Chromium.
3. For desktop compatibility, `CROFFLE_BROWSER_PLATFORM` selects a
   Windows (`windows`, Dokploy default) or Mac (`macos`) HTTP user agent
   using the installed Chromium version. `linux` keeps Chromium's default,
   as does leaving the variable unset outside Dokploy. This does not
   change the underlying OS or provide a Windows or Mac browser.

## Alternatives considered

- A named volume or a file in the image cannot supply a host path to
  Compose before the container exists. Installing the file by hand also
  leaves the operator to keep it in sync with the image.
- Stacking a second filter cannot allow calls Docker already denied.
- Running without a replacement filter or disabling Chromium's sandbox
  removes a layer of protection against hostile pages.

## Consequences

The template pairs `ghcr.io/samsam-oo/croffle-browser:preview-ca7fd76ed7-2`
with engine `preview-ca7fd76ed7`. An older `CROFFLE_BROWSER_IMAGE`
override without the filter fails closed: remove or update the override,
not the entrypoint. No host profile or engine change is needed.

Unlike a Docker-applied profile, this filter covers the service and its
descendants, not the whole container. Docker init and `setpriv` are
trusted before installation. Docker init stays outside the filter, as do
independent `docker exec` commands and Docker health checks. The browser
service defines no health check. Overriding the entrypoint would remove
the protection. See [Browsers for bots](../security.md#browsers-for-bots).

## Open questions

Does the owner accept this narrower filter boundary for Dokploy Raw?
