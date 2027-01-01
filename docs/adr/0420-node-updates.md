# 0420 — User-requested standalone node updates

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (direction); implementation choices drafted
- Amends [0264](0264-direct-node-commands-and-background-service.md) for
  Linux/macOS standalone service updates only.

## Context

The owner requested a GitHub Releases update when a user presses the app's
button, never a silent installation. A node can have shell commands,
background jobs, screen/browser streams and ACP coding sessions in flight.
An update must preserve its pairing, saved settings and selected scopes.
The desktop app's embedded node and the Windows scheduled task are not
standalone Unix binaries that can use this replacement path.

**Publication evidence, inspected 2027-01-02:** the public
[latest release API](https://api.github.com/repos/samsam-oo/croffle/releases/latest)
reported [v1.0.4](https://github.com/samsam-oo/croffle/releases/tag/v1.0.4).
It has a Mac app archive, its updater signature, a DMG, `latest.json` and
`SHA256SUMS`, but **no standalone node artifact**. The public v1.0.5 tag
API returned 404. The repository's `macos-node` workflow builds a node
bundle and its SHA-256 as temporary workflow artifacts (14 days), not as
GitHub Release assets. Its Cua Driver signature authenticates Cua's
separately bundled driver, not Croffle's executable. Croffle's ad-hoc Mac
node signature is not an independent publisher identity. No standalone
node publisher signature or pinned node-update verification key exists.

## Decision

Owner direction: authorized users request an update explicitly; report
availability, busy work, progress, success and failure. Refuse an older
version and refuse busy work unless explicitly forced. Replace atomically,
restart as the existing user service and roll back when the replacement
cannot reconnect. Preserve the pairing and saved service configuration.

Draft implementation contract:

- Product version is `node/Cargo.toml` and `CARGO_PKG_VERSION`, the same
  product number as the app, not the historical Rust `0.0.0`. Release
  preparation must bump the node alongside the app; the 1.0.6 preparation
  must set the node to 1.0.6 too. `croffle --version`, node status and node
  package names use that source. No dependency on native-app source files
  crosses the node's Apache-2.0 licensing/build boundary.
- Stable tags are `vX.Y.Z`; wire versions are canonical `X.Y.Z`, three
  numeric components of at most nine digits, without leading zeros,
  prereleases or build metadata. Only a strictly greater numeric version
  is an upgrade, including with `force`.
- Platform identifiers are `linux-x86_64`, `linux-aarch64`,
  `macos-x86_64`, `macos-aarch64`. Each release supplies a **raw binary**
  `croffle-node-X.Y.Z-PLATFORM` and one companion `.sha256` containing
  exactly one lowercase SHA-256 record, two spaces and that binary's
  filename. No archive is extracted on the node. Windows, other platforms,
  foreground runs and app-managed nodes cannot self-update this way.
- The engine discovers releases from `samsam-oo/croffle` and caches them.
  Missing platform assets mean unavailable, not permission to download
  an app archive or run an installer. The node independently fetches
  `/repos/samsam-oo/croffle/releases/tags/vX.Y.Z`, rejects drafts,
  prereleases, wrong tags, duplicate/unpublished assets and noncanonical
  asset URLs. It derives official URLs locally; no RPC supplies a URL.
- Download only over HTTPS with bundled Mozilla roots and AWS-LC TLS,
  ignoring proxy/system certificate overrides, without retries or content
  decompression. Metadata may not redirect. Asset redirects are bounded
  to three and exact HTTPS GitHub asset hosts
  `release-assets.githubusercontent.com` and `objects.githubusercontent.com`,
  without userinfo, nondefault ports or fragments. Never forward node keys
  or app authorization to GitHub. Limits: 256 KiB metadata, 4 KiB checksum,
  128 MiB binary, five-second connect and 180-second whole staging deadline.
  Enforce byte limits while streaming, not only from Content-Length.
- Require the published checksum, exact metadata size and full binary
  SHA-256 equality. If GitHub supplies its binary `digest`, require it to
  agree too. Stage with exclusive creation in an owner-only directory on
  the executable's filesystem, initially nonexecutable; sync verified
  file before returning it owner-executable. Errors, timeout and cancellation
  remove partial files. Never execute an unverified download.
- **There is no standalone-node signature to verify.** This implementation
  verifies the existing SHA-256 mechanism and official GitHub HTTPS. It
  does **not** claim an independently signed node update: compromise of
  the repository/release account or trusted HTTPS publisher can replace
  both binary and checksum. App updater signatures are not reused or
  treated as node signatures. Adding signed node manifests requires an
  explicit publisher key, pinned verifier and rotation/revocation policy.

The negotiated outbound node capability is `x-croffle-node-update`.
`NodeFrame` kind `update_status`, id 0, has JSON text with every field
always present: `{version,platform,daemon,can_update,busy,state,target,error}`.
`daemon`, `can_update`, `busy` are booleans; the rest are strings.
`state` is `idle|busy|downloading|verifying|restarting|done|failed`, with
empty `target` and `error` when absent. The engine sends kind `update`,
id 0, text `{version,force}` only. Unnegotiated peers receive no new
frames. The engine enforces node owner/admin access; the node enforces
its local service capability and busy policy independently.

## Alternatives considered

- Treat the existing Mac app or Cua signature as a node signature: wrong
  artifact and identity, rejected.
- Download arbitrary engine-provided URLs or run an install script: widens
  the trust boundary and bypasses platform/version verification, rejected.
- Extract release tarballs in the running node: unnecessary path traversal,
  symlink and decompression surface; use bounded raw binaries instead.
- Silently update, downgrade on request or interrupt a busy node by default:
  contrary to the owner's direction. Recovery to the already-installed
  previous binary after failed startup is rollback, not an offered downgrade.

## Consequences

The feature is unavailable until the publisher attaches matching standalone
node assets to an official stable release. `image/package-node-update.sh`
provides a local native Linux/macOS packaging procedure, producing the raw
binary, checksum and license notices without publishing, installing,
pairing or touching services. It does not update Cua Driver. See the
[operator and publisher steps](../../README.md#background-service).

The Unix daemon keeps a supervisor at the service manager's PID, starts
children with the saved settings and uses private Unix IPC with a
per-child nonce. Once an update is accepted, new task, Vault and screen
admission stops. Busy includes tasks, relay MCP, background shell jobs,
active or warm/waiting ACP sessions and screen streams. Only after the
download verifies does force abort and join link work, drain/kill
background and ACP work and close browsers. The old child has at most
15 seconds to drain cleanly; failure installs nothing.

Replacement uses a same-filesystem atomic rename, hardlinked old inode
and fsynced journal in `<executable>.update`. The new child must reach a
normal authenticated engine `ready` within 60 seconds. Spawn failure,
early exit or timeout restores the old binary and starts it with a failed
update result. Supervisor startup rolls back an uncommitted journal after
a crash. The already-running supervisor stays on its old code until the
next service-manager restart; serving children use the new executable.
The update issues no systemd/launchd manager command and changes no unit,
plist or service settings. Non-owned or unsafe executable paths refuse
self-update.

No database table or migration is needed. Unit tests use fake release
metadata and loopback HTTP behind a test-only transport seam; production
has no URL override. Real publication, GitHub CDN downloads, Linux service
replacement, macOS service behavior, rollback on real machines and native
builds for each architecture require separate verification. Test code is
not evidence that those scenarios passed.

## Open questions

Which independent signing identity and key-rotation procedure should be
used for future standalone node signatures? No signing key is invented or
fetched from the same release as its own trust anchor.
