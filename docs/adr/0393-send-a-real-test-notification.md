# 0393 — Send a real test notification

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner decision: Settings → Notifications gets “Send a test notification”
  in place of its preview. The engine sends a real notification to this
  device through the existing delivery path, the page shows why one was not
  sent, and a simple interval limits abuse. Platforms without a push path use
  the alerts they already have. The RPC change is backward compatible, and
  there is no new database table.
- Drafted, not approved individually: the method and its answers, the alert it
  is sent as, the 8-second wait for phone apps, the 30-second interval, the
  local test on Mac, Windows and in a tab, and the wording.
- Amends in part [0127](0127-notifications-on-mac-iphone-and-web.md) items 2–5
  (an alert that is about no event) and
  [0384](0384-settings-as-a-wide-screen.md) item 3 (the page's action).

## Context

The page had a preview that only showed a sentence on the page itself. It
could not tell whether permission, registration, gateway or push service
worked, which is what someone who presses it wants to know.

Real alerts pass through delivery policy, foreground views, receipts and the
hold for phones ([0308](0308-hold-phone-alerts-while-using-a-computer.md)).
Each would stop a test, since the user presses the button with croffle open.
Installed iPhone and Android apps, and the Mac app, also drop a push that
arrives while they are in front. The gateway accepts only the kinds
`reply_finished` and `answer_needed`, and installed apps know no others.

## Decision

1. **One call, one push, one device.** The additive method
   `NotificationTest` (108) takes `{"web":bool}`: Web Push, or the gateway.
   It needs an active device key, and the engine takes the device from the
   connection, never from the argument. It uses the stored registration, its
   encryption and the push service of real alerts. A test is tried once. It is
   not queued, sets no cursor or receipt, and neither reads nor changes
   preferences, foreground views or withheld alerts.
2. **It says what is known.** The answer is one of `sent` with
   `generic`, `not_configured`, `not_enabled`, `gone`, `refused`,
   `unavailable` and `too_soon` with `retry_after` in seconds. `sent` means
   that the push service took it, not that the device showed it, and the page
   says no more than that. After `gone` the engine removes the registration,
   as for a real alert, and the page registers the device again. The page adds
   what only it can know: permission denied, offline, not supported, or no
   answer.
3. **Sent as an Inbox alert.** The test has the kind `answer_needed`, the
   `inbox` destination and a fixed text in the device's language, without
   anything from a chat. All current apps and the browser's worker show it and
   open Inbox on a tap. The gateway needs no change and cannot tell a test
   from another alert. A device without a preview key can only show the
   gateway's general “Answer needed”; `generic` makes the page say so.
4. **Time to leave a phone app.** For a phone registered with the gateway, the
   engine waits 8 seconds before it sends, and the page asks the user to go to
   the home screen. The send goes on when the app loses its connection
   meanwhile, but not when the registration ends. Browsers show a push while
   they are open, so Web Push does not wait.
5. **An interval in the engine.** A device can have one test sent every 30
   seconds, whatever its result. An answer that sent nothing does not count.
   The times are kept in memory, for each engine process.
6. **Mac, Windows and tabs test their own alerts.** While they run, these show
   real alerts themselves, so the page hands the same Inbox alert to
   `macos_notify` or `windows_notify`, or shows it as the notice of the tab.
   No push is sent, and the page says that the test was handed to this
   computer or tab. This needs no new command or permission.
7. **Older engines.** An engine that does not know a method closes the
   connection. `NotificationsGet` therefore answers `"test":true` where the
   method exists, and the page asks for that first. Without it, the page asks
   to update the engine.

## Alternatives considered

- **Show the test inside an open phone app.** This would need a changed native
  handler and new app builds on iPhone and Android. Waiting works with the
  installed apps.
- **A `test` kind.** Clearer for the gateway and for devices without a preview
  key, but it needs the gateway, both phone apps and the worker to be updated
  first; until then the test would be refused or dropped.
- **Push to the Mac as well.** An open Mac app drops it, so the test would seem
  to fail while alerts work.
- **Queue the test as an event.** It would then be held, silenced or repeated
  like any other, and be visible in the log.

## Consequences

- The engine alone has to be deployed, since it also serves the web client. No
  app has to be rebuilt.
- On a Mac the test does not check Apple push for a closed app.
- Several engine processes on one database each keep their own interval.
- A phone user who stays in the app sees nothing. The page says why.
- Not tried with a real gateway, push service or device.

## Open questions

- Should a later app build show a test while the app is open, so that phones
  need no wait?
- Should the gateway get a kind of its own for tests, for devices without a
  preview key?
