# 0291 — Motion that holds in WebKit

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner report, given in chat on 2026-12-29 (summarized from Korean), after
  [0268](0268-smooth-following-pane-slides-and-exits.md) was built: messages
  still stutter as they are sent and arrive, and moving between screens is
  very janky, above all in the app. Everything below is drafted and not
  approved individually.
- Amends in part (all proposed):
  - [0268](0268-smooth-following-pane-slides-and-exits.md): how the view
    follows (item 2), how many rows a chat opens with (item 3), covered
    panes and the fade of wide panes (item 4), and their constants;
  - [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md)
    item 6: the pace of a reply's text;
  - [0204](0204-mobile-conversation-details.md) item 4: the chat under
    **Chat details** is parked, not `inert`.

## Context

0268 was checked in Chromium only. The iPhone and Mac apps run on WebKit,
where measuring showed other costs:

- **Covered panes.** Each switch of `content-visibility`, `inert` or
  `visibility` restyled everything in a pane, about 70 to 190 ms for a chat or
  list of 3,000 elements. 0268 did that at both ends of every slide.
- **The keyboard.** Each change of the visible height restyled the whole page.
  In WebKit a size container also restyled the whole chat inside it.
- **A tap did everything before anything moved.** It took the old chat apart,
  mounted the new one and rendered the whole list.
- **Two motions per send.** The thread slowed down, then jolted when the dots
  appeared. On wide screens it jumped.
- **Text stopped and surged.** Each piece had 400 ms to show, whatever came
  next.
- **iPhones drew the app at 60 Hz at most,** for want of a key in the app.

## Decision

1. **Covered panes stay rendered.** A phone pane at rest is parked: hidden
   from assistive technology, and turning focus and clicks away. It becomes
   `inert` only when Tab or a shortcut key is pressed. Each pane that slides
   has a layer of its own. Endless animations in a parked pane pause, because
   WebKit combines everything above them again for each frame.
2. **Move first, then mount.** A chat opened by a tap mounts in pieces after
   the first frame. What it covers is taken down once the slide is over. The
   chat under Friends and Inbox stays mounted and keeps its position. The
   list renders only the rows that change.
3. **No fade of wide panes.** Another chat shows at once, at its latest
   message. The fade began with an empty pane.
4. **One motion for the thread.** Sending and following share one spring. The
   scroller is at its end at once, and the rows in view glide there by
   `transform`, which the browser can go on with while the page works.
   While a reply is written, scrolling up stops the following until the reader
   scrolls back down. Once it is over, being near the end is enough again, so
   that the next message shows. Only the reader stops it: WebKit also moves the
   scroller up when what it shows is shorter for a moment.
5. **An even flow of text.** The pace adapts to how far apart the pieces come.
   Unfinished Markdown reads as it will when whole, so that no mark shows and
   vanishes.
6. **The keyboard moves only what it must.** Lengths that follow the visible
   height are declared only where they are used, and only while that height
   differs from the page's. A long list never sits in a size container.
7. **120 Hz on iPhones.** The app sets `CADisableMinimumFrameDurationOnPhone`.
   Only what the browser animates by itself gains from it. Scripts still run
   at about 60 Hz.

The constants that change, all drafted:

| Motion | Value | Before |
|---|---|---|
| Following | a spring at a rate of 16 per second, at rest after about 560 ms; a send sets off at half speed | 40 per second |
| Pace of the text | what is at hand takes 1.5 times the usual wait for the next piece, 250 to 900 ms, or 200 ms once the reply is complete | 400 ms |
| A sent message | 240 ms, fading and scaling, at every width | 320 ms, on phones |
| Opening a chat | all rows up to 25; otherwise the latest 10 | 30 and 20 |
| What a slide has covered | taken down after 200 ms | at the tap |

## Alternatives considered

- **Keeping covered panes asleep but waking them early.** The cost is in the
  switch itself, so it would only move.
- **Rendering only the rows in view.** Not evaluated in depth, as in 0268.
- **Following by `scrollTop` in each frame.** Used until now. WebKit has whole
  pixels only, and each step waits for the page.
- **More frequent pieces from the engine.** Not needed: the 100 ms between
  them is not a cause.

## Consequences

- In WebKitGTK, main-thread work before the first frame of Back fell from
  181–205 to 41–66 ms, and for first opening a long chat from 323 to 83 ms.
  In Chromium at 4 times CPU throttling the first moved frame came after
  80–149 ms instead of 108–179 for Back, and 287 instead of 428 ms for the
  long chat.
- One open and close of the keyboard restyled 905 elements instead of 8,755
  (Chromium).
- The largest step of a send fell from 133 to 17 px on wide screens and from
  45 to 17 px on phones, and pieces at uneven times no longer stop the text
  for more than 100 ms (Chromium, frame by frame).
- **Not everything got cheaper.** Opening another long chat needs more work
  before the first frame in WebKitGTK (130 instead of 96 ms). Closing a bot
  profile and opening a Settings page need somewhat more too. A few tasks
  over 50 ms still fall into a slide.
- Covered panes that stay rendered use more memory. How much isn't measured.
- Text can lag further behind the engine than the 400 ms of before.
- A pause of about 0.9 s between pieces still shows as a stop.
- The browser's own search, opened from a menu, can match text in a covered
  pane.
- **Not verified:** any real iPhone, Mac, Windows or Android device, and
  VoiceOver or TalkBack. WebKitGTK is of the same family as the apps' engine
  but draws in software here. An installed iPhone app needs a new build for
  120 Hz; everything else comes with the engine's web client.

## Open questions

- How it feels on a real iPhone and Mac
  ([checks](../quality.md#phone-motion-checks)).
- Whether the project owner accepts the drafted details, above all wide panes
  without a fade.
- The engine sends the web client uncompressed (about 1.9 MB of script), and
  the app keeps no web cache between starts. That slows the start of the app,
  not moving around in it, and is not changed here.
