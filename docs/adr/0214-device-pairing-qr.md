# 0214 — Device pairing by QR code

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- User request: show a QR code for **Pair another device** and offer camera
  scanning when connecting. The interaction and safeguards below are drafted.
- Amends [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6
  only for camera permission, extends its item 3 and extends
  [0152](0152-pair-with-the-server-address.md) and [0179](0179-windows-app.md).

## Context

Moving a secret link from one device to another can mean sending it through
another service. A QR code avoids that transfer, but anyone who sees it can
use it. The [friend QR code](0210-friends-across-engines.md) is public and
[inviting a member](0180-member-invitations-in-settings.md) creates a
separate account. Neither is a way to add a device to your account.

## Decision

1. Show the same full link as text and a locally generated QR code under
   **Pair another device**. Both share one redemption and expire five
   minutes after issue. No new credential, endpoint or approval on the
   original device.
2. Start the camera only on **Scan QR code**. Decode locally, without
   uploading images or logging the result. Stop capture on a result,
   cancellation or leaving the scanner. Offer local photo capture if live
   video is unavailable. Keep manual link entry and the page's token option.
   In native apps allow camera prompts only on the bundled setup page
   on iOS, macOS and Windows or the fixed HTTPS engine on Android.
   Never allow microphone access. Linux retains its camera restriction.
3. For scans, require an HTTP(S) origin followed by `/#pair=` and
   64 hexadecimal digits. The slash is required. Never follow scanned
   URLs. Show only the origin for review. The page accepts its own origin only
   and waits for **Pair device**. Native server setup waits for **Connect**
   and applies the same server policy as for a pasted link.
4. Keep the existing [pairing protocol](0020-pairing-request-expected-kind.md),
   profile steps and consent before replacing a stored key. Only the engine
   knows the purpose of a particular token.

## Alternatives considered

- Opening a scanned link directly could pair the wrong browser or contact
  another server before the user has checked its address.
- A hosted QR service would receive the credential. No external service is
  needed to draw or read the code.

## Consequences

Keep the [pairing code](../security.md#identity-and-authority) off shared
screens and out of photo backups. Camera permission, secure context and
webview support vary. Real-device camera behavior is unverified. Building
server setup now requires Node.js 24 and installed workspace dependencies.

## Open questions

Which browsers and native webviews need photo capture rather than live video
on real devices?
