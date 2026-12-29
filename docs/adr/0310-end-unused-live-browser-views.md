# 0310 — End unused live browser views

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (translated from Korean): when the browser has
  had no activity for some minutes, it should become inactive by itself. Maybe
  its window can close too; the owner was not sure about that.
- Drafted, not approved individually: everything else below, including the 10
  minutes, what counts as activity, that the small view closes while the large
  one stays, and that a user who left loses control.
- Amends in part [0305](0305-real-time-live-browser-view.md) (proposed),
  items 1 and 3: a view that stays open no longer keeps the browser running
  without end, and the engine can end it with the code `idle`.
- Amends in part [0079](0079-browser-for-bots-on-a-node.md) (proposed), items 7
  and 8: control also ends after 10 minutes without input.
- Amends in part [0082](0082-one-screen-for-computer-and-browser.md)
  (proposed), only for a browser: a view the user pinned or made large can end
  by itself.
- Amended in part (2026-12-29) by
  [0324](0324-the-live-browser-view-comes-back-with-its-chat.md) (proposed),
  item 6: a view that ended because the user left the chat connects again when
  they come back, if the browser was used within the 10 minutes. One that ended
  as `idle` still does not.

## Context

agent-browser closes a bot's Chrome after 10 minutes without a command. While
somebody watches, the browser service or node lists the tabs once a minute, and
that is a command. A live view left open therefore kept Chrome running and
sending pictures for as long as the page stayed open.

A user who took control and left also kept the bot out for as long as the view
was open.

Browser services and nodes that are already installed should not need an update
for this.

## Decision

1. **The engine ends the view after 10 minutes without activity**
   (`INACTIVE_AFTER`). It keeps one clock for each bot's browser in each place,
   the default one or that on a node. All devices that watch the same browser
   follow it and end together.
2. **What counts as activity:**

   | Counts | Does not count |
   |---|---|
   | opening a view | pictures and page animation |
   | any action of the bot there, also a look or a secure form | tab lists, `alive`, `shown`, `watch` and `pause` |
   | input a person in control sends | requests refused because somebody has no control |
   | taking or giving back control | a bot waiting for a person to give back control |

   An action counts for as long as it runs or waits behind another one. The 10
   minutes start when it ends.
3. **A waiting bot does not keep the view.** If the person in control has gone,
   the end of the view is what gives control back and lets the bot go on.
4. **It ends with `{"type":"error","code":"idle"}`** and a normal close frame.
   Control goes back exactly as when the view is closed, and that counts as no
   activity for other devices. The engine then asks for no more pictures.
   Nothing tells Chrome to close: agent-browser does that by itself after its
   own 10 minutes.
5. **The small view closes, the large one stays.** Small, it closes even when
   pinned, and leaves the address. Large, it says that the browser is inactive
   and offers "Reconnect", which starts another 10 minutes. Making it small
   closes it.
6. **It is no dismissal.** The bot's next action in that browser opens the view
   again as before, or connects the large one that is still open, view-only.
   Nothing connects only because a view ended, also not after the page was
   hidden or the engine was away.

Desktop screens (VNC) are unchanged.

## Alternatives considered

- **Removing the tab list once a minute.** Not chosen: every service image and
  node would need an update, and Chrome would close under somebody watching.
- **Ending it in the app.** Not chosen: the app does not see what other devices
  do, and an older app would never end it.
- **Closing Chrome at once.** Not chosen: it needs a new command, and somebody
  may come back within minutes.
- **Counting a bot that waits.** Not chosen: a person who left would block the
  bot until its turn ends.
- **Closing the large view too.** Not chosen: a page somebody made large would
  be gone without a word.

## Consequences

- Chrome runs for up to about 20 minutes after the last activity: 10 with the
  view, then agent-browser's own 10.
- Somebody who only watches, for example a long video, has to press "Reconnect"
  after 10 minutes.
- Somebody who took control and only reads for 10 minutes loses it.
- An older app shows the end as a view that was refused, with "Reconnect".
- After Chrome has closed, "Reconnect" starts it again. The profile stays, its
  open tabs may not.
- The clock is in the engine's memory. A restart ends every view anyway.
- Only the engine and the app it serves need the update.
- Not tried with a real agent-browser: that Chrome closes after the view ended
  follows from its idle limit and was not measured.

## Open questions

- Whether the owner accepts the drafted details, above all the 10 minutes and
  that the small view closes.
