# 0212 — Windows desktop and screen sharing

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (Windows improvements requested; details drafted)
- Amended in part by [0297](0297-light-dark-and-system-on-every-device.md)
  (proposed): System is offered on every device, and the setup screen stays in
  the theme of the server left.

## Context

[0179](0179-windows-app.md) lets one Windows build pair with different
engines. The engine serves the page but must not get general clipboard
access, decide what runs at login, confirm its own node request or choose
an installer. A Windows node still needed a separate VNC server even for
a person to watch its screen. Building an installer alone does not test
first use.

## Decision

1. **Setup and appearance.** Extend 0179 and amend
   [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6.
   Only the bundled setup screen in the main window can ask for a full
   pairing link from the clipboard. **Paste link** fills the field;
   **Connect** is separate. Give a next step for a bad link, failed
   connection or failed startup. If WebView2 itself cannot start, offer
   Microsoft's repair page, a user-requested restart or quit outside the
   webview. Keep the native title bar and window controls. Amend
   [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md)
   item 5: default to **System** on Windows, without changing an explicit
   Light or Dark choice. Setup always follows Windows.
2. **Live alerts only.** Extend [0127](0127-notifications-on-mac-iphone-and-web.md)
   and [0170](0170-unread-messages-on-app-icons.md) to a running, connected
   Windows app. Use the paired device's opt-in, live previews and click
   destinations, and the live Chats total on the taskbar. No Web Push,
   gateway registration, count while closed, quick reply or approval from
   a toast.
3. **Tray.** Amend [0138](0138-desktop-menu-and-linked-node.md),
   [0143](0143-nodes-with-everything-on-by-default.md) and
   [0171](0171-this-computer-in-nodes-settings.md) for Windows. Keep setup
   and access changes in Settings. Also let the person there start a
   configured node after the same [local review](0165-people-and-node-controls.md)
   or stop it directly. Supersede only the no-login-start rule of
   [0149](0149-desktop-node-starts-again-with-the-app.md) item 4: allow
   the current Windows user to opt into starting the **app** at login.
   Warn that this can also resume a node left on. Do not change which
   nodes start again or the checks on a start.
4. **Viewing and control.** Supersede the Windows exclusion in
   [0008](0008-screen-control-and-viewing.md) and
   [0051](0051-built-in-screen-on-macos-nodes.md) and amend
   [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) item 7
   and 0143's VNC prerequisite. With effective Screen access and no
   `CROFFLE_VNC_PORT`, ask on the Windows computer before sharing its
   primary display and accepting input for a stream. Use the existing
   one-viewer relay, not a listening port. Keep the explicit loopback VNC
   alternative, refuse an invalid port and leave standalone node defaults
   and Cua Driver for AI actions unchanged.
5. **Distribution.** Amend 0179 item 4 and extend
   [0174](0174-native-app-updates.md). Keep unsigned x64 MSI and NSIS
   workflow artifacts. Exercise installation and pairing on a disposable
   Windows runner. Offer separate local Authenticode signing of the app,
   linked node and installers. Only a configured x64 NSIS install checks
   its built-in HTTPS feed at startup and from the tray. Ask locally
   before downloading and installing. Verify the package and version with
   the built-in Tauri public key before interrupting the node and handing
   off to the installer. Nothing publishes a release.

## Alternatives considered

- Reading the clipboard on launch could expose unrelated private text.
- Starting a service would outlive the app and the user's login session.
- A checksum beside an installer cannot authenticate its publisher. An
  engine-supplied feed would put desktop software under the engine's control.

## Consequences

An opt-in can expose previews on the lock screen. Anyone controlling a
shared desktop can act as its user. Preview is not a security boundary.
The update host sees startup requests even when the user declines an
update. See [Windows setup and release steps](../../README.md#windows-x64),
[security limits](../security.md#node-in-the-desktop-app) and
[Windows checks](../quality.md#windows-desktop). A test server on a
runner does not establish real-engine compatibility, interactive desktop
behavior, certificate trust or successful delivery of an update.

## Open questions

Which Windows versions to certify and who will hold the signing keys and
publish releases remain [open](../../CONTEXT.md#undecided-and-proposed).
