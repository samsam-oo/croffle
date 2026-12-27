# 0179 — Windows app

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner
- User request (summarized from Korean): support Windows in the app too.
  The implementation and distribution choices below are drafted, not
  individually approved.
- [0212](0212-windows-desktop-and-screen.md) (proposed) extends
  setup, appearance and the tray and adds live alerts and screen sharing.
  It amends item 4 with local signing, signed NSIS updates and a Windows
  installation and pairing check. Workflow artifacts remain unsigned.

## Context

The Tauri app already has a Windows tray, linked node, Credential Manager
entries and per-server preferences. But it opens a configured engine or
loopback, so someone installing the app cannot choose a remote engine in
it. This revisits [0018](0018-m4-app-client-shell-and-device-credentials.md)
item 6 and [0138](0138-desktop-menu-and-linked-node.md) section 6 on Windows.

## Decision

1. Extend [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md),
   [0124](0124-open-the-saved-server-directly.md), and
   [0152](0152-pair-with-the-server-address.md) to Windows, superseding the
   Windows exclusions in 0114 item 12 and 0152 item 8. Use the same bundled
   setup screen in WebView2. Only that screen can choose the engine. Only
   the active engine can use its device key or request a return to setup.
   The separate local node review can do neither.
2. A build-time `CROFFLE_ENGINE_ORIGIN` suggests an address. At run time
   it overrides the saved server for one start only. Check `/healthz` and
   `/` for setup, changes, retries and overrides. Send no token in these
   checks. A full device link pairs through the engine's page; an entered
   address alone needs a stored key. Keep existing keys per origin in
   Windows Credential Manager. Save only the origin, after `server_ready`
   and a stored key. Open the saved origin directly with its saved theme
   as the initial background. If the page does not signal ready within
   12 seconds, return to setup without replacing the saved address.
3. Keep the tray and the linked node. Changing servers stops the old node.
   Its credentials and the app's
   [view settings](0150-mac-app-without-the-keychain-and-saved-view-settings.md)
   stay with the old origin. Do not change the engine or other platforms.
4. Build unsigned x64 MSVC installers with the bundled node and licence
   notices, locally or through a manual GitHub Actions workflow. Offer MSI
   and NSIS as run artifacts, not published releases. See the
   [Windows instructions](../../README.md#windows-x64).

## Alternatives considered

- A build per server still requires a developer to change an address.
- A Windows-only pairing form would duplicate origin and key checks.

## Consequences

A single installer can reach different engines. The setup checks do not
prove ownership, and a service taking over a saved origin can use its key.
Use HTTPS and only a pairing link from your own engine. See the
[security notes](../security.md#m4-app-and-device-keys).

WebView2 is required. Windows may block unsigned downloads. The workflow
cannot establish that the installed app works on a real desktop. Installation,
pairing, tray and node behavior remain unverified there. No Windows signing,
publication, native push or automatic updates are part of this change.

## Open questions

Whether to adopt these details, which Windows versions to certify, and who
would sign and publish builds ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
