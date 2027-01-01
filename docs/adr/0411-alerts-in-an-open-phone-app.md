# 0411 — Alerts in an open phone app and after leaving it

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner
- Owner directions, 2027-01-01 (summarized from Korean):
  - A test notification must arrive as a push on the phone's home screen.
  - While the app is open, an alert shows unless its own chat is on screen.
- Drafted details, not individually owner-approved: that Android gets the same,
  the existing notice of a browser tab as its look, how a phone learns the result
  of a test, and when a view stops counting.
- Amends in part [0127](0127-notifications-on-mac-iphone-and-web.md) (phones
  were alerted by push alone) and
  [0393](0393-send-a-real-test-notification.md) items 2 and 4.

## Context

Both phone apps drop a push that arrives while they are in front, and the page
showed nothing in its place. So a message in another chat went unnoticed.

Two things kept alerts from a phone that had been left:

- The engine keeps an alert quiet for the chat that is on screen. A page renews
  that view while it is open and withdraws it when it is hidden. But a phone app
  closes its connection at that moment and is suspended before it can withdraw
  anything. So the view counted for up to 45 seconds more, and the reply that
  the user went to the home screen to wait for was dropped, not delayed.
- The test asks the user to leave the app, which ends the request that waits for
  the result. So it always said that the test could not be confirmed, and never
  why the push service had refused it. Before that the page first asked the
  engine whether it knows the test, and leaving during that question sent
  nothing at all.

## Decision

1. **The page shows alerts in an open phone app.** They use the notice of an
   open browser tab, for the same alerts a push would bring: replies, questions,
   approvals, posts of friends and Inbox activity. There is none for the chat on
   screen, none while the Inbox is, and none while the app is hidden. The switch
   and the categories of the device apply.
2. **What a phone shows counts while it is visible.** The web view of an app has
   no focus before the first tap in it, so focus is not asked for.
3. **The view of a phone ends with its last connection.** The engine removes it
   when it sees the connection closed, within its check every 2 seconds. Only
   registrations with `push_only` are affected: a computer's page that reloads
   stays quiet as before.
4. **A test tells its result after the return.** The engine keeps the result of
   each device's last test for 10 minutes in memory. `NotificationsGet` answers
   it as `tested`, in the form of `NotificationTest`, and leaves it out while the
   test is on its way. A phone that lost its request asks there once it is back.
5. **The test is the first thing sent** when it is pressed, and the engine
   finishes it whenever the connection ends.
6. **Who stays in the app sees the test there,** in place of the push that the
   app drops.

## Alternatives considered

- **Have the system show the push in the open app.** It needs new app builds and
  cannot tell which chat is on screen.
- **Withdraw the view before closing the connection.** The system decides how
  long the app still runs, so the answer may never come.
- **A shorter life of a view.** It would only make the gap shorter, at the cost
  of more requests.

## Consequences

- It works with the installed apps. The engine, which also serves the page, has
  to be updated.
- The rest of the way is unchanged and was only read, not tried: registration
  with Apple, the gateway and the push itself. Turning on “Notify this device”
  already sends a real push to the phone and waits for it, so a switch that
  stays on shows that Apple, the gateway and the app fit together.
- Regular Compose has no gateway by default. Without `CROFFLE_GATEWAY_URL` no
  phone gets a push.
- A phone still waits while a computer that alerts itself is in use
  ([0308](0308-hold-phone-alerts-while-using-a-computer.md)). A test does not.
- Not tried on a real iPhone or Android device.

## Open questions

- Should a phone that is in use be alerted at once although a computer is too?
