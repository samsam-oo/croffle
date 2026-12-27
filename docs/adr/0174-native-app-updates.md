# 0174 — Native app updates

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (platform flows requested; details proposed)
- [0212](0212-windows-desktop-and-screen.md) (proposed) extends
  signed desktop updates to configured Windows x64 NSIS installs.
  The startup check is Windows only. Local confirmation still applies.

## Context

The [engine serves the page](0005-client-app-and-ui-stack.md), not the
installed shell. A release can need newer native features on one phone
platform without changing the other. A self-hosted engine must not get to
choose software to install.

## Decision

- Each engine release declares separate minimum iOS and Android app
  versions at `GET /api/app-versions`. The phone checks its own version
  against its platform's minimum independently of the page. Below it,
  offer the App Store on iOS or Google Play In-App Updates (Immediate)
  on Android. Limit repeats and resume interrupted Play updates. A missing
  check or a declined offer never blocks access.
- On directly distributed Macs only, the user checks from the
  [menu bar](0138-desktop-menu-and-linked-node.md). With a feed and
  public key built into the app, Tauri Updater can replace the signed
  bundle in place after confirmation and restart the app. No engine
  version check or automatic poll.
  For open-source distribution, offer a disk image for first installs
  and a static feed on GitHub Releases. Follow the latest stable release
  for the feed only; pin each archive to a versioned release in that
  repository. Keep custom HTTPS feeds available.
- Installing software changes what runs on the device, so consent stays
  with the person there ([0104](0104-the-ai-manages-croffle-itself.md)
  item 4). No update command for bots or the page. Browsers are unchanged.

## Alternatives considered

Matching the engine's own version would prompt for unrelated server
changes. Letting the engine supply an installer would give a server the
user connects to authority over the installed app.

## Consequences

Install a supporting build once through the normal distribution channel.
Make phone updates available before raising a minimum. Direct Mac releases
need a trusted feed and protected signing key. See [release steps](../../README.md#native-app-updates)
and [trust boundaries](../security.md#native-app-updates).

## Open questions

[Device and distribution checks](../quality.md#native-app-updates) remain open.
