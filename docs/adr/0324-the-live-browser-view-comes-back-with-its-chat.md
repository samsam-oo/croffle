# 0324 — The live browser view comes back with its chat

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-29 (summarized from Korean): if the browser
  was open, going to another chat and back shows it open again by itself. If a
  signal came that it was closed, it stays closed.
- Drafted, not approved individually: everything else below, including which
  signals count, how the app knows them, and what an address does.
- Amends in part [0082](0082-one-screen-for-computer-and-browser.md)
  (proposed), only for a browser: items 6, 7 and 9, where leaving the chat
  resets the pin, the width and the place.
- Amends in part [0310](0310-end-unused-live-browser-views.md) (proposed),
  item 6: a view can connect again when the user comes back to its chat, as
  long as its browser was used within the 10 minutes.

## Context

Leaving a chat ends its live view. Coming back showed nothing until the bot
acted again or the user opened the view by hand, although nobody had closed it.

Opening a view counts as use of the browser (0310). It would start a Chrome
again that closed because nobody used it. So the app has to know whether the
browser is still in use before it connects, not after.

## Decision

1. **A live browser opens again with its chat**, by whatever way the user comes
   back. The page remembers for each chat the bot and the place of the browser,
   small or large, the pin, and the small view's width and place. That is in
   the page's memory only and gone after a reload. It connects at once, without
   "Preview". The connection still ends when the user leaves, so nothing is
   sent for a chat that is not open.
2. **It is always view-only.** Control is not taken again. The small view takes
   no focus. The large one covers the chat and takes it, as ever.
3. **It stays closed when**
   - the user closed or stopped it;
   - the engine ended it as `idle`, or its browser was not used for 10 minutes
     when the user comes back;
   - it was small and unpinned, and the 30 seconds of 0082 item 7 are over. If
     some are left, it closes after those;
   - its bot is no longer in the chat, or the browser is not offered to that
     bot now;
   - the user closed the app's window meanwhile, which ends every view.
4. **The app works out the use by itself.** It notes when a view of a browser
   opened, and when the engine accepted input, taking or returning control. The
   bots' actions are the `ai_screen` events of any chat. Their time is the
   engine's. The app compares both clocks by events that arrive live, so a
   wrong clock on the device does no harm. Use it cannot see or date, such as
   somebody's on another device, does not count: then the view stays closed.
5. **What the bots did meanwhile counts as if the user had watched.** An
   unpinned small view goes where the bot works now, also to a computer. A
   pinned or large one stays on its browser. A large one that had gone inactive
   connects again if the bot used that browser.
6. **The address goes first.** One that names another view opens that one. At a
   message, or something opened from Inbox, a view that was large comes back
   small, so that it does not cover it. Coming back changes no address and adds
   no history entry. A link to a view that closed opens it anew. Back or
   Forward to the same page does not: that entry only tells what was open.
7. **While the engine is away nothing shows.** The view opens, or not, once it
   is back.

Computer screens are not remembered.

## Alternatives considered

- **Keeping the connection.** Not chosen: pictures would be sent for chats that
  are not open, and nothing would tell an unused browser from a watched one.
- **Asking the engine whether the browser is in use.** Not chosen: it needs a
  new message, and the app knows enough. It would also see other devices.
- **Counting from when the user left.** Not chosen: a browser unused for 9
  minutes by then would be started again up to 9 minutes too late.
- **Putting the view into the address on the way back.** Not chosen: Back
  within the chat would lead to the same view again.
- **Remembering it over a reload.** Not asked for. The address of a pinned view
  still does that.

## Consequences

- A page the bot is signed in to can show again by itself on a device whose user
  comes back to the chat, up to 10 minutes after the last use.
- Coming back counts as use of the browser, which then runs on for another 10
  minutes.
- After the way back, the address names a pinned view only once the user picks
  or pins one again. Until then a reload does not keep it, unless it was opened
  by its own address.
- A view that lost its connection connects again on the way back.
- Only the app changes. No engine, node or image update is needed.
- Tried in headless Chromium with sample data and a mocked engine, at desktop
  and phone size, not with a real browser service or phone.

## Open questions

- Whether the owner accepts the drafted details, above all that a pinned view
  also stays closed after 10 minutes without use.
- Whether computer screens should come back too. One viewer at a time can watch
  a node, so another device may have it by then.
