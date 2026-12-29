# 0297 — Light, Dark and System on every device

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 (summarized from Korean): on a phone the chosen
  theme is gone after restarting the app, and is to be fixed properly; there
  is to be a mode that follows the system; and a change of the theme is to be
  smooth and automatic.
- Drafted for this change and not approved individually: everything else
  below.
- Amends [0033](0033-remember-theme-on-this-device.md) items 1 and 2 (light
  as the start, no system detection, two values),
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md) item 5
  and its open question (three view settings kept in the Mac and Windows apps
  only), and [0212](0212-windows-desktop-and-screen.md) (System on Windows
  only; the setup screen always in the system's theme). Their texts are
  unchanged.

## Context

Every app opens the page in a private webview, so that no chat is left on
disk. On an iPhone, a Mac, Windows and Linux such a webview forgets
`localStorage` when the app ends. Only the Mac and Windows apps kept the
theme, Compact Mode and the chat list's width themselves; on an iPhone and on
Linux all three were lost at every start. Android's webview ignores the
private mode and does keep `localStorage`, but Chromium writes a change to
disk only five seconds later, and after an earlier write up to about a minute
later. An app that the user or the system ends before that loses the choice.
The same was seen with Chromium on Linux when it was killed.

The iPhone app also pins its window to the theme of the page, and the webview
then reports that theme as the system's. A page that wants to follow the
system would follow itself.

## Decision

1. **Every app keeps the three settings.** `load_preferences`,
   `save_preferences` and `preferences.json` exist on iPhone, Android and
   Linux as on the Mac and Windows, per server. The file is written and
   flushed for each change. The page also hands over a waiting change when it
   is hidden, since a phone ends an app without telling the page.
2. **Nothing chosen is lost.** If the app has no settings for the server yet,
   the page moves what an earlier app left in `localStorage` into it. A stored
   Light or Dark stays.
3. **System.** Light, Dark and System are offered everywhere, and System is
   the start without a choice, also for an unknown stored value. It follows
   the system while the app is open and when it comes back to the front. The
   switch beside Settings goes through the three.
4. **The app follows the choice, not the page.** Light and Dark pin the
   window, the status bar and the keyboard; System releases them. The webview
   reports a pinned theme as the system's, so the page and the setup screen
   start in it. The setup screen stays in the theme of the server left.
5. **No wrong theme at the start.** A small script in the page's head sets the
   theme before the first paint.
6. **A fade.** A change of the shown theme fades the whole page over 250 ms
   with a view transition: a picture of the old page over the live new one. A
   change during a fade follows after it. Browsers without view transitions
   get a transition on every element for that time only. There is no fade at
   the start, on a hidden page, or with reduced motion.
7. **Older apps and pages.** A page names the `format` it understands, and the
   app answers an older page as before. An older Mac app cannot keep System;
   the page saves the colors of the moment there. An older iPhone app keeps
   nothing, so it starts in the system's theme each time.

## Alternatives considered

- **A permanent webview storage.** Not chosen: everything the page stores
  would stay on disk, as in 0150.
- **The server keeps the theme.** Not chosen: it belongs to one device, as in
  0033. It would have fixed older iPhone apps without an update.
- **Transitions on the color tokens or on every element for good.** Not
  chosen: the first restyles a whole chat in every frame, and the second lets
  nested elements trail behind.

## Consequences

- The iPhone, Android and Linux apps need a new build to keep the settings.
- A device that never chose a theme now follows its system instead of
  starting light.
- The settings are still per server address: the same server under another
  address starts on System.
- Not verified on a real iPhone, Android device, Mac or Windows PC.

## Open questions

- Whether the drafted details are accepted.
