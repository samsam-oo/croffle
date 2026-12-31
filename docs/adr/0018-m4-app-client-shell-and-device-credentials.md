# 0018 — M4 app: engine-served web client, native shell, and device credentials

- Status: proposed
- Date: 2026-12-19
- Deciders: project owner
- Note: on 2026-12-19 the project owner directed that paired device keys
  survive a browser or app restart, stored as described in item 4, and
  recorded that clarification with its reason and risks in
  [0007](0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys).
  The other items are implementation defaults drafted for M4; the ADR is
  not accepted.
- Note: on 2026-12-20 the project owner approved that the native shell
  fails closed on Android in M4 (item 6): Android is a target platform,
  but the key commands fail there until an Android Keystore store exists,
  which is remaining roadmap work. There is no plaintext or web storage
  fallback. That approval does not accept this ADR as a whole.
- Note (2026-12-20): since M6
  ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md),
  proposed) the client builds a reply from stored `ai_delta`,
  `assistant_part`, and `assistant` events per session, on every device
  and on replay, instead of accumulating `Delta` frames sent only to
  the requesting connection (item 3). The text below is unchanged.
- Note (2026-12-20): the proposed
  [0042](0042-device-list-details.md) amends item 2, following the
  owner's direction that revoked devices are not listed and are
  deleted from the database: a revoke deletes the device's or node's
  row, the list returns active entries only, without `revoked`, as
  `[{"id","kind","paired_at","last_ip","client","last_connected_at"}]`,
  the revoke answers `{"id"}`, and the app shows those details with no
  revoked section. Who may list and revoke, the confirmation, and the
  end of a revoked key's connections are unchanged. The text below is
  unchanged.
- Note (2026-12-22): the proposed
  [0071](0071-nodes-in-settings-and-a-floating-screen.md) amends item 5:
  nodes are approved and edited in Settings → Connections → Nodes, and
  the screen floats over the open chat instead of a right panel. The
  three levels, the viewer, and the relay are unchanged. The text below
  is unchanged.
- Note (2026-12-22): the proposed
  [0095](0095-composio-pages-from-the-app-window.md) amends item 6: the
  shell gets one more command, which opens only Composio's key pages and
  sign-in links in the system's browser. Its trust in the page and what it
  refuses are unchanged. The text below is unchanged.
- Note (2026-12-22): the proposed
  [0107](0107-phone-notifications-without-an-account.md) amends item 6:
  on iOS the shell gets one more command, `ios_notifications`, which turns
  notifications on and off for that phone. The text below is unchanged.
- Note (2026-12-22): the proposed
  [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md) amends item 6:
  on iOS and macOS the user chooses the engine's address on a setup screen
  inside the app, and `CROFFLE_ENGINE_ORIGIN` at build time is only a
  suggestion there. What counts as a valid origin, one trusted origin at a
  time, and a key per origin are unchanged, and so are the other platforms.
  The text below is unchanged.
- Note (2026-12-23): the proposed
  [0127](0127-notifications-on-mac-iphone-and-web.md) amends items 4 and 6:
  a browser can remember its notification choice and the Mac shell gains
  `macos_notifications` and `macos_notify`.
- Note (2026-12-23): the proposed
  [0130](0130-notification-previews-and-opening-the-chat.md) amends item 6
  for the Apple preview key and notification clicks. Browsers and systems
  may retain displayed notifications; this adds no web storage of chats.
- Note (2026-12-24): the proposed
  [0134](0134-mcp-sign-in-from-the-app-window.md) amends item 6: the shell
  gets `mcp_sign_in` and `cancel_mcp_sign_in`, which open the sign-in page of
  a registered MCP server in the system's browser (on iOS its Safari view)
  and take its callback on `127.0.0.1`. The text below is unchanged.
- Note (2026-12-24): [0143](0143-nodes-with-everything-on-by-default.md)
  (accepted) amends item 6 on macOS and Windows: the one window can show a
  page of the app's own over the engine's page, for the node on this computer.
  The text below is unchanged.
- Note (2026-12-24): the proposed
  [0146](0146-desktop-node-uses-the-home-folder-and-the-web-ui.md)
  replaces that page with a dialog of the web app, which may ask the app for
  the state of that node and to start, stop, or cancel it. All but stopping
  need a confirmation of the operating system. The text below is unchanged.
- Note (2026-12-24): the proposed
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md)
  supersedes item 4 on macOS only: the device key is in a private file, not in
  the Keychain. It also amends item 6 on macOS and Windows with two commands
  for three view settings. The text below is unchanged.
- Note (2026-12-27): [0212](0212-windows-desktop-and-screen.md)
  (proposed) extends item 6 on Windows with a setup-only pairing link
  paste command and native live notification commands.
- Note (2026-12-27): [0214](0214-device-pairing-qr.md) (proposed)
  extends item 3 with QR pairing and amends item 6 only for camera
  prompts in native server setup and on Android's fixed HTTPS engine.
- Note (2026-12-29): [0267](0267-show-sent-messages-at-once.md)
  (proposed) amends "Actions are shown when the engine confirms them" in
  item 3 for one case: a chat message shows as soon as it is sent. For
  approvals, deletes, renames and everything else the sentence stands.
- Note (2026-12-29): the proposed
  [0293](0293-links-that-open-from-the-app.md) amends item 6: the window
  still refuses other origins and new windows, but the shell hands links out
  of the app to the system. The text below is unchanged.
- Note (2026-12-31): the proposed [0392](0392-zoom-the-desktop-app.md) amends item 6: one command for zoom on computers.

## Context

M1 to M3 built the engine, the node, and a static web shell that talks to
neither ([0014](0014-m1-workspace-and-tooling.md) item 9 kept the web UI on
the Vite dev server). M4 connects them in the app, the first demo target
"chat with a bot in the app and run a command on the VM" (proposed,
[CONTEXT](../../CONTEXT.md#undecided-and-proposed)).

Earlier decisions constrain it:

- The app is a Tauri v2 shell around the engine-served web UI, one React
  and Vite codebase ([0005](0005-client-app-and-ui-stack.md)).
- Devices pair by link and are listed and revoked in the app; nodes are
  approved in the app with per-node scopes
  ([0007](0007-pairing-and-authentication.md)). M2 left device management
  to the operator CLI ([0016](0016-m2-core-pairing-events-chat-approvals.md)
  item 3).
- Live viewing uses a noVNC client
  ([0008](0008-screen-control-and-viewing.md)) over the authenticated
  screen relay of [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
  item 7.
- Local use runs over plain HTTP on loopback or a trusted LAN
  ([0015](0015-local-network-transport-and-ingress.md)). Browsers treat a
  LAN `http://` origin as an insecure context, without Web Crypto.
- The layout and look follow the proposed
  [0013](0013-design-system.md).

## Decision

Defaults for M4 until the owner accepts or replaces them.

1. **One origin.** The engine serves the built web UI itself, so the UI,
   `/api/*`, `/ws`, and the screen relay share one origin behind the same
   ingress (Caddy in Compose). `CROFFLE_WEB_ROOT` names the build output
   (default `web/dist`). Only `/` (the `index.html` page) and regular files
   below `/assets/` are served, with their media type and `HEAD`; there is
   no directory listing, no fallback from unknown paths to the page or to
   the API, no path traversal, and no CORS. Every response keeps a content
   security policy; the page's policy allows scripts, styles, images, and
   fonts from its own origin only, connections to its own origin over
   HTTP and WebSocket, and no inline scripts or third-party resources.
   Without a web root the engine still runs, without the UI.
2. **Device management in the app.** `GET /api/devices` lists every
   paired device and node, revoked ones included, as
   `[{"id","kind","revoked"}]`, and `POST /api/devices/{id}/revoke` with
   the body `{}` revokes one. Both need a device key; a node key is
   refused. Any active device may revoke any device or node, itself
   included, the same trust as approvals and node grants
   ([0016](0016-m2-core-pairing-events-chat-approvals.md) item 6). The
   app asks for confirmation before revoking. A revoked key's live
   connections end through the existing checks.
3. **Web client.** The client pairs from the one-time link's `#pair=`
   fragment or from a pasted link or 64-hex token. The fragment is read
   and removed from the address before the app renders, and a token is
   redeemed at most once. An existing stored key is never replaced
   without the user's consent. The client posts the token to
   `POST /api/pair`, then uses `Authorization: Bearer <key>` for
   `/api/bots`, `/api/nodes`, and `/api/devices`, and authenticates `/ws`
   with a first binary `Authenticate` frame carrying the key and its last
   cursor. Before posting a token it checks that its key store can be
   read, so a refused store (including Android) leaves the token unused;
   if saving the new key fails afterwards, it revokes the new device with
   that key, and if the revoke fails it names the device to revoke by
   hand. Keys never appear in URLs, logs, or the page. It reconnects
   with backoff (1 s doubling to 30 s) and resumes from its cursor,
   accumulates streamed deltas until the stored reply or an error,
   refreshes the roster when a bot event arrives, and polls nodes and
   devices every 15 seconds. Actions are shown when the engine confirms
   them, not optimistically. Chat and events live in memory only. An
   `unauthorized` answer clears the stored key and the events and returns
   to pairing; "Disconnect" clears only this device's stored key and does
   not revoke it.
4. **Device key storage** (owner-directed, 2026-12-19; see
   [0007](0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys)).
   - Browser: when the page is a secure context (`https`, `localhost`, or
     a loopback address) with IndexedDB and Web Crypto, a non-extractable
     256-bit AES-GCM key generated in the browser stays in IndexedDB and
     encrypts the device key, which is stored there as ciphertext.
     Otherwise, for example on a LAN `http://` origin, the device key alone
     is stored in `localStorage`. Nothing else is persisted, and
     `sessionStorage` is not used. Stored data that cannot be read or
     decrypted is an error that asks the user to pair again, not a reason
     to switch stores; clearing removes the key from both stores.
   - Native shell: the device key goes only to the operating system's
     credential store (Keychain on Apple platforms, Secret Service on
     Linux, Credential Manager on Windows) through three commands,
     `load_key`, `save_key`, and `clear_key`. If the store fails, the app
     reports the failure and stores nothing in web storage.
5. **Node approval and the screen panel.** The right panel shows the
   nodes with their state. A pending node is approved with every scope
   preselected, and scopes can be edited or withdrawn later through
   `POST /api/nodes/{id}/scopes`. The panel has three levels: status, a
   view-only preview, and a deliberate interactive takeover with an exit
   control. The viewer is noVNC 1.7.0, loaded on demand before the screen
   socket opens. After the relay's `ready` message the client hands the
   authenticated socket to noVNC, so no RFB byte is lost. The app stores
   no VNC password. The relay allows one viewer per node; takeover does
   not lock out `computer` actions.
6. **Native shell.** A Tauri v2 shell in `native/` (a Cargo workspace
   member, AGPL-3.0-or-later, the same lint settings) opens one window on
   one configured engine origin (`CROFFLE_ENGINE_ORIGIN`, default
   `http://127.0.0.1:8080`; plain `http` only for local addresses). It
   refuses navigation to other origins, new windows, downloads, and web
   permission requests other than notifications, and grants the three
   keychain commands only to its main window showing that exact origin.
   It has no other native capabilities and reads no key or token from its
   environment. Android is a target platform, but M4 has no Android
   credential store: the key commands fail there with `unsupported`, so a
   device key cannot be stored on Android, the app refuses to pair there
   before using the token, and there is no plaintext or
   web storage fallback (owner-approved, 2026-12-20). An Android Keystore
   store is remaining roadmap work. The quality runner compiles and tests
   the crate for its host; bundling, signing, and mobile builds are
   manual and unverified, and the shell has run only as a release build
   on Linux under Xvfb with a throwaway Secret Service, where it paired
   and stayed paired across a restart.
7. **Quality.** The quality runner also runs the offline image tests and
   a browser end-to-end demo against freshly built release binaries, a
   fresh database, an isolated home directory, and random loopback ports.
   The demo pairs a device through the pairing form, pairs a node through
   the operator CLI, approves it in the app, chats with the `echo`
   adapter, runs one command on the node, checks basic accessibility, and
   checks that a closed and reopened page stays paired without the key in
   `localStorage`.

## Alternatives considered

- Keep the key only for the browser session (`sessionStorage`): the
  earlier M4 plan, replaced by the owner because a restart lost the
  pairing.
- Always store the key in clear in `localStorage`: not chosen; where Web
  Crypto exists, the encrypted form keeps the raw key out of the stored
  data, although same-origin script can still decrypt it.
- An `HttpOnly` cookie session: not evaluated in depth; it would add
  server-side sessions and cross-site request protection to every route.
- Web storage as a fallback in the native shell: rejected by the owner.
- Serving the UI from a separate origin (the Vite server or a CDN): not
  chosen; it would need CORS and a wider content security policy.
- A single-page fallback for every unknown path: not chosen; the app has
  one page, and unknown paths stay errors so they never reach the API.

## Consequences

- The engine gains a static file boundary and device management routes;
  both are listed in [security.md](../security.md#implementation-boundaries).
- Same-origin script can use the stored key: an injected script, a
  malicious build, or a browser extension with page access defeats the
  non-extractable key. On plain HTTP a network attacker can also inject
  such script. See [security.md](../security.md#m4-app-and-device-keys).
- Keys are bound to one origin, including scheme and port. Changing the
  engine address means pairing again; the old key stays valid until it is
  revoked in the app.
- Any active device can revoke every other device, including the
  operator's other devices; a stolen key can lock out the owner's devices
  until the operator pairs a new one with the CLI.
- [0014](0014-m1-workspace-and-tooling.md) item 9 (web served separately)
  no longer describes the code. [0008](0008-screen-control-and-viewing.md)'s
  open question on how the VNC stream reaches the app is answered by the
  relay plus noVNC, as a default.
- Not part of M4: telemetry, push, channels, per-bot node sessions,
  external-event marking in the chat, a signed or published app, and a
  run of the native shell on a real device. Telemetry, a proposed push
  interface, channels, and external-event marking came with M5
  ([0019](0019-m5-channels-hosted-push-and-telemetry.md)).

## Open questions

- Whether this ADR is accepted.
- The Android Keystore implementation of the native key store (Android
  is a target platform; M4 fails closed there).
- The Tauri spike on a real iOS device
  ([0005](0005-client-app-and-ui-stack.md)), and whether the iOS app
  reaches the engine by IP address or `.local` name
  ([0015](0015-local-network-transport-and-ingress.md)).
- Whether every active device should be able to revoke every other
  device, or only some.
- Expiry, rotation, or local unlock for stored device keys
  ([0007](0007-pairing-and-authentication.md)).
- `Host` checks against DNS rebinding
  ([0015](0015-local-network-transport-and-ingress.md)), which matter more
  now that the engine serves script.
