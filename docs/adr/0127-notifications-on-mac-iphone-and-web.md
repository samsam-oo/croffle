# 0127 — Notifications on Mac, iPhone, and the web

- Status: proposed
- Account choice alerts added by 0140 superseded by
  [0235](0235-use-assigned-app-accounts-by-id.md) (proposed).
- Date: 2026-12-23
- Deciders: project owner
- Owner direction: notify for finished replies and waiting questions. Ask for
  permission when the user turns notifications on and explain how to recover
  from a refusal. Use the live connection and local alerts on a running Mac,
  Apple's push service (APNs) through the existing gateway when closed and on
  iPhone, direct Web Push in HTTPS browsers, and only an in-page notice in an
  open HTTP tab, including on localhost.
- Drafted, not approved individually: the commands, routes, storage, limits,
  delivery checks, worker scope, and wording below.
- Supersedes [0107](0107-phone-notifications-without-an-account.md) item 12
  in part: the switch is no longer exclusive to the iOS app. Its gateway and
  receipt rules apply to Apple push, not browser delivery.
- Amends [0116](0116-the-ai-asks-the-user-with-ask.md) item 11 for the same
  choices, [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md) item 9
  for Mac, [0018](0018-m4-app-client-shell-and-device-credentials.md) items
  4 and 6 and [0007](0007-pairing-and-authentication.md) (Web storage) for
  the local choices and Mac commands, and
  [0037](0037-send-during-a-reply-and-paged-history.md) item 7 for the first
  snapshot of running turns. Uses the engine key of
  [0078](0078-one-engine-secret-key.md) and keeps the gateway contract of
  [0121](0121-send-tokens-that-carry-the-phones-address.md).
- Superseded in part by [0130](0130-notification-previews-and-opening-the-chat.md)
  (proposed): items 2–5 gain previews and chat destinations, including a
  new local alert command shape, encrypted Web Push content and an optional
  encrypted envelope for Apple push. Eligibility and receipts are unchanged.
- Amended in part by:
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  (proposed): waiting approvals and account choices notify too.
- Extended by [0212](0212-windows-desktop-and-screen.md) (proposed):
  a running Windows app can also deliver live alerts without push.
- Amended in part by
  [0308](0308-hold-phone-alerts-while-using-a-computer.md) (proposed), items
  3 and 4: phone alerts wait while a computer is in use, and a browser on a
  phone registers with `push_only`.
- 2026-12-31: amended in part by [0393](0393-send-a-real-test-notification.md) (proposed): a test the user asks for is sent without an event.

## Context

A phone can get a push while croffle is closed. A Mac with the chat open
already receives the event, but the user may be working in another window.
The engine skips Apple push for a device that acknowledges the event, so
that Mac needs a local alert. A browser can receive push without the app
publisher's Apple credentials, but an ordinary LAN page has no secure
context for a push subscription.

## Decision

1. **One switch per paired device.** Settings → Notifications → “Replies and
   questions” starts off. Only an explicit action to enable it can request
   system permission. Loading the app, opening Settings, and renewing a
   registration cannot. If permission is denied, direct the user to the app's
   notification settings or the browser's site permissions, then let them
   retry. Neither the AI nor another device can opt this device in.
2. **Two fixed alerts.** A visible finished reply in a direct or group chat
   (including a scheduled prompt), or a question waiting for the user. No
   partial, failed, stopped, channel, or bot-to-bot replies, approvals, or
   reminders. Send no chat text, question, names, or chat links. Live notices
   use only fresh events, not initial history or a replay after reconnecting.
   To recognize an assignment or an image-only reply that finishes **after**
   the snapshot, cursor zero also brings back the assignment trigger and at
   most the latest `assistant_images` event for each still-running visible
   turn if older than the newest 100 events. No wire or history API change.
3. **Apple apps.** Keep `ios_notifications` and the paired
   `GET`/`POST /api/notifications` with a send token. `macos_notifications`
   uses the same actions (`enable`, `disable`, `sync`, `renew`). When the
   engine or Mac build lacks a gateway, enabling gives local alerts alone.
   Neither `sync` nor `renew` upgrades a local choice to push: turn it off
   and on again with matching gateways to register. Two different gateway
   origins are refused for push. `macos_notify` takes only
   `kind` and never requests permission. Receiving the live event on this
   device suppresses its APNs send when acknowledged in time; merely having
   a socket open does not. A Mac that is closed needs the same signed push
   setup and gateway as an iPhone. No new gateway route or platform value.
   Changing servers ends notifications for the earlier server on both apps.
4. **HTTPS browser.** The engine sends directly to a supported browser push
   service, without the notification gateway. A paired device gets its
   status and the engine's public application key from
   `GET /api/notifications/web`. `POST` there replaces its own subscription
   (`endpoint` and `keys` with `p256dh` and `auth`) or removes it with
   `{"subscription":null}`. The engine encrypts the subscription at rest,
   derives a stable VAPID signing key separately from the engine secret,
   and sends an encrypted `kind` and opaque `id`. The public operator
   contact `CROFFLE_WEB_PUSH_SUBJECT` is required for Apple's browser push
   service and optional elsewhere. Migration `0072` keeps
   Apple and Web Push registrations separate. A WebSocket receipt **does not**
   suppress Web Push: it is the browser's only notification path, even with a
   tab open. The service worker at `/assets/notifications.js`, scoped to
   `/assets/`, handles push and clicks, not fetches or caching. The kind
   selects fixed text, the ID tags the alert, and a click focuses or opens
   croffle, not a URL from the payload.
5. **HTTP browser.** Only an open, connected tab can show a notice. No
   notification permission, system alert, service worker, or push subscription,
   even where a browser treats `http://localhost` as secure. The browser may
   remember this choice or, for HTTPS renewal, a fingerprint of the opted-in
   pairing. Neither stores messages. Disconnect clears the choice.

## Alternatives considered

- Use the gateway everywhere: browsers already have their own push services,
  and the gateway would learn about more devices and activity.
- Also notify from a live HTTPS tab: it would compete with its worker and
  duplicate alerts. Suppressing push after a socket receipt instead would
  leave a background tab with no system alert.
- Prompt when the app starts, or make an exception for HTTP localhost:
  neither matches the requested permission boundary.

## Consequences

- APNs needs a matching app identifier, signing profile, environment, and
  publisher credentials at a separately operated gateway. Web Push needs
  trusted HTTPS and engine egress. Only live Mac alerts and HTTP notices
  need neither push service.
- A browser push endpoint is a secret and a proposed outbound address, not
  a trusted URL. Restrict providers and destination addresses. The service
  sees delivery times and the engine's public signing identity. See
  [security boundaries](../security.md#notifications) and
  [setup](../../README.md#notifications-optional).
- Delivery is best effort. A sleeping tab can miss events, and late receipts
  or pushes can cause a duplicate or stale alert. Neither a real device nor a
  deployed service is verified by this record.

## Open questions

- Whether to support more browser push services or additional native shells.
- Whether to allow separate choices for questions and replies (0116).
