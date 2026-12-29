# 0161 — Android pairing and push

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (Android pairing and push requested; details proposed)
- Amended in part by
  [0308](0308-hold-phone-alerts-while-using-a-computer.md) (proposed), item 2:
  a push waits while a computer is in use.

## Context

[0018](0018-m4-app-client-shell-and-device-credentials.md) defers Android
pairing until there is a secure store. The gateway contract in
[0107](0107-phone-notifications-without-an-account.md) names FCM but no
Android app registered. A background WebView cannot reliably receive
replies over its live connection.

## Decision

Supersede those Android deferrals, not the requirement to fail closed.

1. Build for one HTTPS engine. Pair on its page, not through a server
   chooser. Encrypt the device key for that origin with Android Keystore
   protection. Neither browser storage nor plaintext is a fallback.
2. Extend [0127](0127-notifications-on-mac-iphone-and-web.md) to Android.
   Only turning on notifications can prompt. Use the same gateway as the
   engine and the proof, send and revoke tokens of
   [0121](0121-send-tokens-that-carry-the-phones-address.md). Sync when
   the app returns or the FCM token changes. A timely receipt from this
   pairing suppresses its gateway push.
3. Receive [data-only FCM messages](../security.md#android-push). The app,
   not Firebase's notification UI, checks registration and permission and
   displays the alert. Use the authenticated preview of
   [0130](0130-notification-previews-and-opening-the-chat.md) automatically
   as in [0131](0131-automatic-notification-previews.md). A generic alert
   has no chat destination. A tap can navigate on the matching pairing,
   never send a reply or decide an approval.

## Alternatives considered

- Browser storage would bypass the native credential boundary.
- An FCM notification payload can be displayed in the background without
  the app verifying the preview or checking local opt-out.

## Consequences

[Pairing](../../README.md#android) needs no Firebase project. Push needs
Google Play services, client configuration and an independently operated
FCM HTTP v1 gateway. Neither sending credentials nor gateway deployment
belongs in this repository. Delivery metadata is visible to Google and
the gateway; Android can retain decrypted previews. No engine migration
or new notification endpoint is needed.

## Open questions

[Real-device checks](../quality.md#android-pairing-and-push) remain open,
including background delivery and notification taps across process death.
