# 0131 — Automatic notification previews

- Status: proposed
- Date: 2026-12-23
- Deciders: project owner
- Owner clarification: include previews whenever notifications are enabled,
  without a separate setting. The API and migration below are drafted.
- Supersedes [0130](0130-notification-previews-and-opening-the-chat.md)
  in part: the second choice in item 1 and its effects on storage, routes
  and alert text in items 3–5. Its format, encryption and click rules stand.

## Context

The owner clarified that the name and the start of the reply or question
belong in the alert itself. A second switch would leave some enabled
notifications indistinguishable, including after an upgrade.

## Decision

1. **One choice per device.** “Replies and questions” stays off until the
   user enables it. Include previews on all opted-in devices, even if the
   user previously hid them. Do not change permissions, registrations,
   eligibility, receipts or replay rules from
   [0127](0127-notifications-on-mac-iphone-and-web.md).
2. **Read the binding, not a preference.** Paired
   `GET /api/notifications/binding` returns only `{"binding":"<BINDING>"}`.
   It replaces both `GET` and `POST` on `/api/notifications/preferences`.
   There is no write route. A new migration removes `notification_previews`
   without changing migration `0075` or any existing `notification_binding`.
3. **Include both title and body.** Keep the paired cursor lookup at
   `POST /api/notifications/preview`. Every eligible alert includes both
   fields for live Mac and HTTP notices, encrypted Web Push and the encrypted
   Apple envelope. Never send the text or chat destination in the clear to
   a push service. Without an Apple preview key, send only the generic push.
   An unavailable extension, failed decryption or older payload without text
   still leaves a generic alert. Open a chat only for a valid destination
   whose binding matches the current pairing, never a URL from a push.

## Alternatives considered

- Keep the preview switch and default it to on: rejected by the owner.
  Honoring an earlier off value would also keep hiding text after upgrade.

## Consequences

- Names and excerpts may now appear on a lock screen or in notification
  history where previously only generic text appeared. Use system display
  controls or turn off notifications on that device. Encryption protects
  the push in transit, not the screen. See [setup](../../README.md#notifications-optional)
  and [security](../security.md#notifications).
- Clients using the old preference routes must switch to the binding lookup.
  Existing pairings need no new permission prompt or pairing link.

## Open questions

None yet.
