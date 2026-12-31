# 0392 — Zoom the desktop app with the keyboard

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner direction, 2026-12-31 (summarized from Korean): in the Mac app ⌘ with
  `-` does nothing. ⌘ with `+`, `-` and `0` are to zoom the app, on computers
  only; the size is to outlive a restart without relying on web storage; and
  the live browser view keeps its own zoom keys.
- Drafted for this change and not approved individually: everything else
  below.
- Amends in part [0018](0018-m4-app-client-shell-and-device-credentials.md)
  item 6 (one more command on computers),
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md) item 5
  (one value in `preferences.json` that belongs to no server) and
  [0355](0355-a-menu-on-every-right-click-and-shortcuts-to-change.md) (keys
  that no command can get). [0296](0296-zoom-in-the-live-browser-view.md) is
  unchanged: it left these keys to "the app around", which had none.

## Context

A browser zooms a page by itself. The app's webviews do not: the Mac webview
and the one on Linux have no such keys, and on Windows they are off. Tauri can
turn them on, but on Mac and Linux it then adds a script to the page that names
any size from 20 to 1000 %, which needs the permission
`core:webview:allow-set-webview-zoom` for a page from a remote server, reacts
although the page took the key, and forgets the size.

The page belongs to the live view of a bot's browser as well, which zooms the
bot's page with the same keys ([0296](0296-zoom-in-the-live-browser-view.md)).
How a key arrives decides who can come first:

- **Mac:** the webview gets a key with ⌘ before the menu does, and hands it on
  if the page did not take it.
- **Windows:** a menu's or window's accelerator is handled before the page.
- **Linux:** a menu's accelerator is handled by the window before the page.

## Decision

1. **Keys.** In the main window of the Mac, Windows and Linux apps, ⌘ (Mac) or
   Ctrl (elsewhere) with `+` or unshifted `=`, with `-`, and with `0` makes the
   app one step larger, one step smaller, or 100 % again, on the number pad
   too. The key goes by the character that the layout types; the place on the
   keyboard counts for layouts without Latin letters, and for a zero that needs
   Shift. AltGr never zooms.
2. **Sizes.** 50, 67, 75, 80, 90, 100, 110, 125, 150, 175 and 200 %, as in the
   live browser view. At either end nothing happens.
3. **The page hears the key first.** It asks the app only for a key that
   nothing in the page took. So a bot's browser under the user's control, a
   remote screen and a shortcut that the user gave these keys keep them. There
   is no menu item, as its key could come before the page.
4. **One narrow command.** `zoom_page` takes `-1`, `0` or `1` and nothing else,
   only from the engine's page in the main window. The app keeps the size, its
   limits and the file. The page gets no permission of Tauri's own.
5. **One size per computer**, not one per server: it depends on the display and
   the eyes. It is the key `zoom` in `preferences.json`, beside the servers'
   own values, so that saving either leaves the other alone. An app from before
   this keeps the key and ignores it. Anything but one of the sizes counts as
   100 %.
6. **Applied again on every page load** of the engine: at the start, after a
   reload, another server, or the end of the page's process. The app's own
   setup page stays at 100 %, since it has no keys to change it. The quick chat
   window, whose height is fixed for its content, stays at 100 % too.
7. **The Mac's window buttons keep their size** over the zoomed page. The app
   tells the page the size (`--app-zoom`), and the strip that keeps clear of the
   buttons, and moves the window, is measured by it.
8. **Settings → Shortcuts** names these keys in the apps that have them, and
   refuses them for another command there. One that had them before keeps them.
9. **Older apps and pages.** The app marks the page with
   `data-croffle-zoom`. Without it the page does nothing, as in a browser,
   where the browser zooms.

## Alternatives considered

- **Tauri's `zoom_hotkeys_enabled`.** Not chosen, for the reasons in Context.
  On Windows it also zooms by Ctrl with the wheel, and the app would not know
  the size to keep.
- **Menu items with these keys.** Not chosen: on Windows and Linux they come
  before the page, and Windows and Linux have no menu bar in this app.
- **A script from the app instead of code in the page.** It would also work
  with an older engine. Not chosen: it would repeat the reading of keys, and
  could not know the user's own shortcuts.
- **A size per server**, like the theme. Not chosen: see item 5.
- **CSS `zoom` in the page.** Not chosen: widths in media queries would stay
  those of the unzoomed window, so the layout would not adapt.

## Consequences

- App and engine both need the change: the app for the command, the engine for
  the page that uses it. With only one of them nothing changes, except that an
  engine set back to an older version shows the kept size without keys for it.
- At 200 % the smallest window is 180 CSS pixels wide, narrower than any phone,
  and the usual one shows the layout for narrow screens.
- In a few Settings dialogs, which keep every key from the window, the page
  notices only after the press that nobody took it. The Mac may sound its alert
  there although the app zooms.
- Not tried on a real Mac or on Windows. Whether WebView2 applies the size of
  the main window to the quick chat window, which shows the same server, is
  open too.

## Open questions

- Whether the owner accepts the drafted details, above all one size for all
  servers and the setup page at 100 %.
- Whether the Mac's menu bar should show the items under View.
- Whether Ctrl or ⌘ with the wheel should zoom as well.
