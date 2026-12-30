# 0367 — A new browser view

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): a new design of
  the bot's browser view, approved as pictures: tabs, address and buttons in one
  window, the window's color and a few words saying who is in control, on a
  phone all buttons at the bottom and the tabs as cards. On a desktop the view
  stands **beside the chat**, with a width changed like the other panes', and
  covers the page where there is no room. A page is fitted to a phone's width
  only if that does not change what the bot sees.
- Drafted for this change and not approved individually: everything else below,
  including the messages, the limits, what the menu holds, and every detail the
  pictures do not show.
- Amends in part [0082](0082-one-screen-for-computer-and-browser.md) (proposed):
  items 8, 9 and 10, how the window looks, where its buttons are, and that the
  large view always covers the chat; item 11, how an empty tab looks.
- Amends in part [0305](0305-real-time-live-browser-view.md) (proposed): items 1
  and 2, a viewer can look at another tab than the active one; item 3, three more
  messages.
- Amends in part [0079](0079-browser-for-bots-on-a-node.md) (proposed), item 7:
  a viewer in control can close a tab other than the active one.
- Amends in part [0043](0043-resizable-workspace-panes.md) (proposed): a third
  column and its divider, and one more entry in `localStorage`.

- Amended in part by [0378](0378-scroll-and-navigation-without-surprises.md)
  (proposed), item 5 and the empty-room consequence: a fitted browser picture
  is centered on both axes, like the computer's screen. Panel resizing and
  local picture zoom leave the shared Chromium viewport unchanged.

## Context

The large view was a dark stage over the chat, with its controls in several
groups around the picture. It took the chat away while a bot worked. Tabs could
only be switched in control, since the picture always followed the tab the bot
works in. Who was in control was one short line.

One Chromium page is shared by the bot and everyone who looks at it. Its
viewport is a property of the page: agent-browser's `set viewport`, which the
zoom of [0296](0296-zoom-in-the-live-browser-view.md) uses, changes the layout,
the screenshots and the pixels the bot clicks, in every tab.

## Decision

1. **One window in four layouts.** Its element and its connection stay the same
   in all of them.
   - *Small:* a card over the chat, with the picture and one row: the bot's face,
     what happens, enlarge, close. It moves, resizes and pins as before.
   - *Beside the chat:* the large view on a desktop. A third column with a divider
     like the bot list's (drag, arrows, Home, End, double click). The chat keeps at
     least 23rem and the view 28rem, or 23.5rem beside the Inbox; a widened bot
     list gives way, down to its default. The chat stays in use.
   - *Over the page:* where that room is missing, or by the enlarge button.
   - *Phone:* the whole screen, with every control at the bottom.

   Escape goes one step smaller. The width is kept on this device as
   `croffle.screen-width` in `localStorage`, also in the apps.
2. **Tabs.** The computer's screen is the first tab. The tab the bot works in
   has its face. The icon of a tab is the first letter of its title, colored by
   its site: neither the app nor the service fetches a site's icon.
3. **Looking at a tab does not touch the bot's.** Without control, pressing a
   tab shows it to this viewer alone. The bot stays in its own, and other viewers
   see what they chose. A background tab gives at most about 4 pictures per
   second. In control, pressing a tab switches the bot's as before. Taking
   control while looking at another tab makes that one the active tab, since it
   is what the user means to use. Closing and opening tabs needs control.
4. **In control** the window has a warm tint and border, "Return control to
   …" is its strongest button, and a pill says that the bot waits. View-only is
   still the start, only a large view can be controlled, and Shift+Esc returns it.
5. **The page keeps its size on a phone.** It is one page for the bot and
   everybody, so its viewport is not changed. The picture is fitted to the width;
   two fingers or a double tap enlarge it on that phone only.
6. **What has no button in the pictures** is in a menu behind the face and the
   words: another bot or browser, pin, make small, stop, and in the small view the
   change between browser and computer.
7. **Messages.** All optional, on the lanes of 0305:

   | From | Message | Meaning |
   |---|---|---|
   | engine | `id` and `url` of each tab; `shown`, `back`, `forward` beside `tabs` | name of a tab while this Chromium runs; the tab in the picture if it is not the active one; whether it can go there |
   | app | `{"type":"view","tab":id or null}` | show this tab, or follow the active one; not answered |
   | app | `{"type":"thumbnail","tab":id}` | one picture of a tab, for the cards; answered with `thumbnail` and one binary message |
   | app | `{"type":"close_tab","tab":id}` | close this one; needs control |

   The engine checks device, bot, grant and Vault for these pictures exactly as
   for the others, also right before each is sent. Neither `view` nor
   `thumbnail` counts as use for [0310](0310-end-unused-live-browser-views.md).
   The AI has none of them.
8. **An older browser service or node** sends no `id`. The app then offers no
   other tab without control and shows cards without pictures; the rest works
   as before.

## Alternatives considered

- **Switching the bot's tab when the user looks at another one.** Not chosen: the
  bot would go on in the wrong page.
- **Switching tabs only in control.** Not needed: Chromium gives screenshots of
  a background tab without showing it.
- **A phone-sized viewport.** Not chosen: sites would switch to their mobile
  layout under the bot, and everybody else's picture would change too.
- **The site's real icons.** Not chosen: fetching them from the app would tell
  the site who watches, and the service has no use for them.
- **Moving the window's element into the workspace.** Not chosen: moving it
  between two places ends the connection.

## Consequences

- On a desktop a large view no longer hides the chat. A window under about
  69rem has no room for both and is covered as before.
- A 16:9 page leaves empty room below it in a tall column or on a phone.
- The pictures of the design show the bot's pointer and a ring around what it
  presses. Neither exists: the bot acts by element, and its position is not sent.
- After a lost connection the last picture stays faintly only for a browser on a
  node. The default browser's page is dropped, as before, because the Vault may
  have been locked.
- While a background tab is watched, Chromium takes screenshots of it. Its page
  can notice that it is painted.
- A dialog in a background tab is not announced to whoever looks at that tab.
  Taking control there switches to it, which fails in agent-browser after about
  13 seconds while the dialog is open, also without a viewer.
- **What to update.** The app comes with the engine. The browser service image
  and nodes that offer a browser need the update for looking at other tabs, tab
  pictures, and closing a background tab.

## Verification

Tried on 2026-12-30 with a debug build of the engine and the service,
agent-browser 0.45.0 and Chromium on one computer, against a local site: three
tabs, looking at one while the bot stayed in another, taking control there,
clicks, the address, back, opening and closing tabs, the layouts and a phone's
size on one connection, a lost connection and connecting again, and the browser
service from before this change. Not verified: real phones and Safari, the
native apps, a browser on a node, and a real computer screen in the new window.

## Open questions

- Whether the owner accepts the drafted details.
- Whether the bot's pointer should be shown, which needs its position from
  agent-browser.
- Whether the width should also be kept by the native apps themselves.
