# 0296 — Zoom in the live browser view

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-29 (summarized from Korean): ⌘ with `+`
  and `-` must change the resolution, since it is a browser. That it means
  the live view of a bot's browser, and everything below, is drafted by an
  agent and not approved individually.
- Amends in part: [0079](0079-browser-for-bots-on-a-node.md) (proposed),
  only item 7: one more action for a viewer in control.

## Context

In the live view ([0079](0079-browser-for-bots-on-a-node.md)) a user in
control types on the page. ⌘ or Ctrl with `+` and `-` was left to the browser
or app around, which zoomed croffle. With `0` it was sent as a key press that
does nothing, because Chrome zooms in its own window, not through the
debugger.

The page is 1280 pixels wide. Dense pages are hard to read there on a phone,
and wide ones show little.

The bot shares this browser. Its screenshots, the pixels it clicks and the
layout a site chooses all depend on the resolution.

agent-browser 0.45.0 has `set viewport <width> <height> [scale]`. Its source
and a real Chromium showed that it stays through navigations and reloads and
is repeated for tabs agent-browser opens. It also changes the window, whose
size every other tab follows, except one that already has a viewport of its
own.

## Decision

1. **Keys.** While the user has control and the picture has the focus, ⌘ or
   Ctrl with `+` or `=`, `-` or `_`, and `0`, also on the number pad, zooms
   the page in steps: 50, 67, 75, 80, 90, 100, 110, 125, 150, 175 and 200 %.
   `0` is 100 %. The browser or app around does not zoom then. Without control
   or focus, and on an empty tab's address, the keys stay with it.
2. **A real resolution.** The viewer action `{"type":"zoom","percent":80}`
   gives the page a viewport of its size at 100 % divided by the zoom, in the
   same proportions: 2560 pixels wide at 50 %, 640 at 200 %. Any other percent
   is `invalid`. Service and node map it to `set viewport` with a scale of 1.
   It applies to every tab of that bot's browser.
   *Amended 2026-12-31 by [0401](0401-browser-view-with-a-tab-per-chat.md): the
   page is 1536 pixels wide at 100 %.*
3. **Only a person zooms.** The engine refuses `zoom` from the bot and needs
   control for it like any other action of a viewer.
4. **The bot's next look sets it back to 100 %.** After a person had control
   the bot must look at the page before it acts
   ([0079](0079-browser-for-bots-on-a-node.md) item 8), and service and node
   set the zoom back before that look. So nothing the bot sees or clicks
   depends on it. Until then the zoom stays, also for the user who comes back.
5. **The app** sends one action at a time as before, and of several zooms only
   the last one waits. It reads the current zoom off the width of the picture,
   which is right after a reconnect and for a second viewer too. The new
   percent shows on the picture for a moment. No button is added.

## Alternatives considered

- Enlarging only the picture in the app: not chosen. It shows no more of a
  page and makes text blurred.
- Setting it back when control ends: not chosen. That needs one more command
  after a connection was lost, the Vault was locked or a dialog opened, when it
  can't be sent or fails. The bot's look comes after all of these.
- Keeping the zoom for the bot: not chosen. A small viewport turns many sites
  into their mobile layout, and the bot's pictures would change size without
  its knowing.
- `scale` of `set viewport`: not chosen. It changes the pixels per point,
  so pixels of the picture would no longer be the ones that a click names.
- Ctrl with the wheel, a pinch, or buttons for touch: left out for now. A
  pinch sends many small steps, and the bar is full on a phone.

## Consequences

- Phones without a keyboard cannot zoom the page.
- A site can see the viewport change, as with a resized window.
- A larger viewport makes larger pictures: at 50 % up to four times the pixels,
  so the view can be slower.
- If the page opens a window of its own size, zooming gives it the size of the
  others.
- While a dialog is open the page cannot be zoomed, and a bot's look can only
  set it back once the dialog is answered.
- Engine, browser service image and each node that offers a browser need the
  update. With an older one the app says that the browser could not do that,
  and nothing else changes. The image pinned in the Dokploy template does not
  have it yet.

## Open questions

- Whether the owner accepts the drafted details.
- Whether phones need a way to zoom.
