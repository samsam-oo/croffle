# 0033 — Remember the theme on this device

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0007](0007-pairing-and-authentication.md) (owner
  clarification of 2026-12-19, "Web": nothing but the device key is
  persisted), [0013](0013-design-system.md#m1-implementation-status) M1
  implementation status (light theme at startup with a session-only
  toggle), [0014](0014-m1-workspace-and-tooling.md) item 11 (the dark
  toggle lasts for the session only),
  [0018](0018-m4-app-client-shell-and-device-credentials.md) item 4
  (in the browser, nothing but the device key is persisted), and
  [0026](0026-settings-window-and-autosave.md) item 6 and its open
  question (the theme stays session-only). The rest of each stands; their
  text is unchanged and keeps the session-only theme and the device-key-only
  web storage as history.
- Note: on 2026-12-20 the user reported as a bug that a chosen theme
  resets to light on every reload, and asked that the choice stay on this
  browser or device through a reload, in both directions, in the whole app
  and in the design previews (summarized). How and where the choice is
  stored is drafted for this change and not approved by the owner.
- Note (2026-12-24): the proposed
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md) amends
  item 2 in the Mac and Windows apps, which keep the theme themselves instead
  of in `localStorage`. The text below is unchanged.
- Superseded in part by
  [0297](0297-light-dark-and-system-on-every-device.md) (proposed; the owner
  asked on 2026-12-29 for a mode that follows the system and a theme that
  survives a restart of the phone app): in items 1 and 2, light as the start,
  no system detection and only two values. Every app keeps the choice itself.
  The text below is unchanged.

## Context

Since M1 ([0014](0014-m1-workspace-and-tooling.md), noted in the M1
implementation status of [0013](0013-design-system.md#m1-implementation-status))
the app starts in the light theme and the dark toggle lasts only while the
page is loaded. [0026](0026-settings-window-and-autosave.md) kept that and
left open whether the theme should be remembered per device. On the web,
[0007](0007-pairing-and-authentication.md) and
[0018](0018-m4-app-client-shell-and-device-credentials.md) item 4 persist
the device key and nothing else.

## Decision

1. **Remembered on this device.** The light or dark choice survives a
   reload on the same browser profile or device: on the pairing page, in
   the workspace, in Settings, and in `#design-preview` and
   `#design-preview-app`. Light stays the start state when nothing is
   remembered; there is no system preference detection.
2. **Storage (drafted).** One `localStorage` entry, `croffle.theme`, with
   the value `light` or `dark`, written only when the user switches the
   theme, in the browser and in the native shell's web view alike. The
   saved theme is applied before the first render. A missing
   or other value starts in light; if storage is refused, the app starts
   in light and a switch lasts only for that page load.
3. **Local only (drafted).** The choice is a preference of this browser
   or device, not of the pairing or the account: Disconnect, revocation,
   and pairing again leave it in place, and it is never sent to the
   engine. No engine, API, or wire change.

## Alternatives considered

- An engine setting: not chosen; it would apply to every device and is
  not readable on the pairing page.
- `sessionStorage`: not chosen; it is lost when the browser closes, and
  [0007](0007-pairing-and-authentication.md) and
  [0018](0018-m4-app-client-shell-and-device-credentials.md) item 4 do not
  use it.
- IndexedDB: not chosen; it is read asynchronously, so the first render
  could show the wrong theme. Not evaluated in depth.
- Clearing the theme on Disconnect: not chosen; it is not account data.

## Consequences

- `localStorage` may hold `croffle.theme` next to the device key's
  fallback entry. It is not a secret: same-origin script can read or
  change it, which reveals or changes only the theme.
- Like every web storage it is bound to the exact origin; another
  address, port, or scheme starts in light.
- The end-to-end storage checks allow this one entry in `localStorage`.

## Open questions

- Whether this ADR is accepted.
