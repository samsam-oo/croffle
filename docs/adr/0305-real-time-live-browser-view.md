# 0305 — Real-time live browser view

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-29 (summarized from Korean): after a
  measured report on why the live view of a bot's browser is slow, make it
  real time. The report had named a pushed screencast, and that it touches the
  engine, the browser image and the app. Everything below is drafted by an
  agent and not approved individually.
- Amends in part [0079](0079-browser-for-bots-on-a-node.md) (proposed): item 7,
  how pictures reach the app; its rejection of a video stream, only for these
  pictures and without a new frame kind; and its rule against a CDP engine of
  our own, only for the fixed requests in item 1. agent-browser still carries
  out every action.
- Amends in part [0262](0262-one-desktop-identity-for-the-browser.md)
  (proposed), item 3: a second connection of the service to Chromium, which
  presents the same desktop.
- Amended in part by [0310](0310-end-unused-live-browser-views.md) (proposed),
  items 1 and 3: the engine ends a view that nobody uses for 10 minutes.
- Amended in part by [0367](0367-a-new-browser-view.md) (proposed), items 1 to
  3: a viewer can look at another tab than the active one, and three more
  messages.

## Context

The app asked for one picture at a time, at most every 280 ms, and sent input
on the same lane. Measured in the browser image with 2 CPUs, that gave 3.5
pictures per second and about 190 ms from a click to its picture. While any
browser command ran, no picture came at all: 3.2 s for a page that takes 3 s to
load, up to 7 s for a news site. Taking a picture was not the problem.

Chromium can push pictures as the page is painted (`Page.startScreencast`) over
the debugging connection it already has on loopback. agent-browser also has a
stream server of its own. It accepted connections and mouse input without a
secret and sent one picture while a page loaded.

Before each picture the engine checks the device, the bot, the node's grant and
the Vault. That took about 0.6 ms.

## Decision

1. **One capture per bot, in the browser service or node.** While somebody
   watches, it keeps a connection to that bot's Chromium on loopback. It sends
   only fixed requests: the screencast of the active tab at up to 30 pictures
   per second, a screenshot when that gives none, as for a hidden tab, the
   addresses and titles of tabs, news of dialogs, which it never answers, and
   the desktop from 0262. agent-browser alone says which tab is active. No
   page, bot or viewer chooses a request, and nothing new listens. It ends
   about 3 s after the last look. agent-browser's stream server is not used.
2. **`watch`, a look that waits.** The engine asks with
   `{"type":"watch","seen":"<token>"}` over the existing socket or node link.
   The answer comes as soon as there is a newer picture than `seen`, without a
   picture as soon as only the address or the tabs changed, or after a second
   with neither. It is always the latest picture; nothing queues. A look
   does not wait for running actions, and one that starts after an action ended
   never shows what was there before. Neither the AI nor the app can send
   `watch`.
3. **Two lanes in the app's connection.** Pictures are pushed at any time.
   Requests keep one answer each, in order. Neither waits for the other.

   | From | Message | Meaning |
   |---|---|---|
   | app | `watch`, `pause` | start and stop pictures; `pause` while the page is hidden |
   | app | `shown` | one picture was drawn |
   | engine | `frame` with `url` and `tabs`, then one binary message | a new picture |
   | engine | `page` with `url` and `tabs` | only the address or the tabs changed |
   | engine | `missed` with `code` | the browser gave no picture; the engine tries again |
   | engine | `alive` | every 2 s, so that the app notices a dead connection |

   The app's request `frame` is gone.
4. **A slow viewer gets fewer pictures, not older ones.** With 3 pictures not
   yet `shown` the engine stops looking until one is. Each viewer has a pace of
   its own.
5. **No click on a page nobody saw.** After taking control, after opening,
   switching, reloading or zooming a page, and after an action that failed, the
   app holds back clicks and typing until a newer picture. The engine sends one
   right after its answer, even if nothing changed, and no older one after that
   answer. Clicks, typing and scrolling on the same page are not held back.
6. **The checks stay, once per picture.** The engine looks only when the viewer
   has room, holds no lock while the look waits, checks when the picture has
   come, and then hands it to the connection without waiting for anything else.
   A picture that cannot be sent right after its check is checked again or
   thrown away. A Vault lock changes the epoch for good, so a picture from
   before a lock is not sent after it, not even once it is lifted. The view
   ends instead.
7. **Looks take no place from the bots.** They have 16 places per node, and for
   the default browser together, beside the 4 for other tasks. More viewers
   take turns.
8. **Older parts keep working, slower.** A service or node that refuses `watch`
   is asked for single pictures, about 10 per second. They still stop while an
   action runs.

## Alternatives considered

- Only shortening the 280 ms: not chosen. By calculation about 10 pictures per
  second, and still none while a page loads.
- agent-browser's stream server: not chosen, for the reasons above.
- A new frame kind on the node link for a stream: not needed. A waiting look
  gives the same pictures over what is there, and a slow reader is never
  flooded.
- WebRTC or a video codec: not evaluated in depth. It would need an encoder in
  the image and a second way through proxies.
- Holding the Vault lock during a look: not chosen. An open view would then
  delay every lock by up to a second.
- Checking only every 2 s instead of before each picture: not chosen. Pictures
  could then follow a lock.

## Consequences

- Measured with the real service, Chromium and a debug build of the engine in
  throwaway containers on one computer, by a small WebSocket client:

  | | Before (service only) | Now, through the engine | New engine, older service |
  |---|---|---|---|
  | Animated page | 3.5 per second | 30 per second | 10 per second |
  | While scrolling | about 4 per second | 29 per second | 10 per second |
  | Click to picture, p50 / p95 | 188 / 311 ms | 53 / 69 ms | 90 / 170 ms |
  | Longest gap during a 3 s load | 3.2 s | 0.14 s | 3.1 s |
  | Page that does not change | a picture each time | none | none |

  A restart of the service during a view left a gap of 2.6 s and kept control.
  A viewer that needed 400 ms per picture got 7.7 per second and did not slow
  down another one. A Vault lock ended the view with no picture after it.
- Drawing in the app, a real network, a proxy, a browser on a node and phones
  are not in these numbers. On a node link one look is under way at a time, so
  a long way to the node lowers the rate.
- Watching an animated page costs Chromium about 0.7 to 0.9 CPU cores, against
  up to 0.2 unwatched; a page that does not change next to nothing. More
  viewers of the same bot cost Chromium no more.
- Sites can't read the capture, but painting for it can change a page's timing.
- Still no sound. The picture is a series of JPEGs.
- **What to update.** The app comes with the engine. The browser service image
  and nodes that offer a browser need the update for the full speed; an older
  engine keeps asking a newer service for single pictures. The image pinned in
  the Dokploy template does not have it yet.

## Open questions

- Whether the owner accepts the drafted details.
- Whether a node far away needs more than one look at a time.
