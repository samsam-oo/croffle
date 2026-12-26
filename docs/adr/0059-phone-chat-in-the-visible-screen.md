# 0059 — Phone chat in the visible screen

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0041](0041-chat-markdown-and-formatting.md) item 1,
  only below the `sm` breakpoint: ordinary user and bot messages there
  are `text-lg` (16px) instead of `text-base` (14px). The smaller text
  stands on wider screens, and the rest of 0041 stands.
- Builds on: [0013](0013-design-system.md) (tokens, the `h-11` touch
  exception, no inline `style` outside the allowlist),
  [0024](0024-tonal-chat-app-design.md) (the large rounded composer
  docked at the bottom), and
  [0027](0027-conversation-first-workspace.md) item 3 (one pane at a
  time on narrow screens).
- Note: on 2026-12-20 the user said (summarized from Korean) that the
  app is still awkward to use on an iPhone, especially in Safari, and
  does not feel like a chat app. Only that is asked; everything below is
  drafted for this change and not approved by the owner.
- Superseded in part by:
  [0092](0092-default-model-in-settings-and-for-a-new-bot.md) (proposed):
  the Connect AI card of item 3 is removed.

## Context

The shell filled `100dvh`, and the viewport meta asked for
`interactive-widget=resizes-content`. iOS Safari ignores that setting:
its keyboard covers the page, the layout viewport and `100dvh` keep
their height, and Safari pans the page to the focused field. The
composer and dialogs ended up under the keyboard or the page scrolled
away. The chat was also laid out for a desktop: a 72px header, 14px
messages, wide margins, and a composer row that left a narrow field in
group chats.

## Decision

1. **Visible area (drafted).** The content and buttons of the app and its
   dialogs stay inside the part of the screen that is visible; only their
   backgrounds, dialog scrims included, run on under the safe areas and
   the keyboard. The app reads the Visual Viewport
   API and declares its height and offset as CSS lengths in one
   constructed style sheet (`document.adoptedStyleSheets`); no inline
   `style`, no CSP change, and no script scrolling of the window.
   Without the API or adoptable sheets it falls back to `100dvh` (or
   `100vh`). The page itself does not scroll or bounce; panes scroll
   inside. Pinch-zoom stays available: while zoomed the last unzoomed
   size is kept. While the keyboard is up the home-indicator padding
   shrinks; the notch and landscape side insets stay. Popovers, the
   formatting and quick-action popups, the Settings window, and the
   copy toast stay inside the visible area.
2. **Phone chat density (drafted).** Below `sm` (640px) messages are
   16px, the log's padding and the gaps between message groups are
   smaller, and messages keep 32px instead of 48px of empty side
   margin. The chat header is 56px instead of 72px below `sm`, and also
   on touch screens below `lg` (1024px), landscape phones included. A
   long status in the header ends with an ellipsis at every width.
3. **Short heights (drafted).** At every width the message log may
   shrink to nothing so the composer is never cut off; on a very short
   visible height, such as a landscape phone with the keyboard up, the
   message field caps its height (never under the 44px touch target)
   and scrolls, so some of the thread stays visible. Above an open
   keyboard the composer's bottom padding is 8px instead of 16px. The
   Connect AI card above a non-empty log takes at most half of the chat
   and scrolls.
4. **Composer (drafted).** Enter sends and Shift+Enter adds a line, as
   before; the on-screen Return key reads "Send". An Enter that only
   ends an input method composition (Safari's Korean input, for
   example) sends nothing. Tapping Send or Stop leaves focus, and so the
   keyboard, where it was, and commits an open composition first. In
   group chats on a touch screen below `sm`, Formatting and Mention sit
   on a row under the field so the field keeps the full width. The
   field grows with its text, also where `field-sizing` is missing, up
   to its existing cap, then scrolls.

## Alternatives considered

- Keeping `100dvh` and `interactive-widget` alone: not chosen; iOS
  Safari ignores `interactive-widget`, which is the reported problem.
- Scrolling the window from script to keep the field in view: not
  chosen; it fights Safari's own panning and pinch-zoom.
- Turning off zoom in the viewport meta: not chosen; it removes an
  accessibility feature.
- Custom properties on the root's inline `style`: not chosen; it would
  add an inline `style` allowlist entry outside 0013's documented
  allowlist.

## Consequences

- An on-screen keyboard has no key for a new line; a pasted text can
  still contain one.
- The page no longer scrolls as a whole, which probably also turns off
  pull-to-refresh in Android Chrome.
- Channel messages, date dividers, and reminder notes keep their
  desktop size and spacing on phones.
- Nothing here has been tried on a real iPhone, iPad, or Android
  device or in Safari. That constructed style sheets are not blocked by
  `style-src 'self'` in every engine, the iOS focus behavior of
  Send, and Safari's event order for Korean input come from browser
  documentation and known behavior, not from tests.

## Open questions

- Whether a phone should get a way to type a new line, for example
  Return inserting one and only Send sending.
- Whether channel messages, date dividers, and reminder notes should
  follow the phone density.
