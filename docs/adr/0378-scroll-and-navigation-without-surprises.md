# 0378 — Scroll and navigation without surprises

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (details pending review)
- Owner feedback, 2026-12-31 (summarized from Korean): wide and tall Markdown
  tables should scroll inside their own box; loading earlier chat messages
  stutters; Settings and similar dialogs must not break Back and Forward; the
  mobile tab screens must not swipe back to a chat; the browser view should
  fill the available height if safe, otherwise be centered like the computer.
- The choices and limits below are drafted, not individually approved. No new
  visual design is introduced.
- Amends in part (all proposed):
  - [0037](0037-send-during-a-reply-and-paged-history.md), item 9, and
    [0268](0268-smooth-following-pane-slides-and-exits.md), item 3: when older
    pages are fetched, how their rows join and how the view stays anchored;
  - [0041](0041-chat-markdown-and-formatting.md), item 4, and
    [0356](0356-titles-first-table-copy-and-last-failure.md), items 4–7: table
    overflow and keeping Copy outside the scrolling cells;
  - [0168](0168-settings-navigation.md) and
    [0182](0182-workspace-navigation.md): temporary desktop layers in history;
  - [0202](0202-mobile-tabs-and-new-chat.md), item 1: no back swipe from a tab
    root, including the Settings list;
  - [0367](0367-a-new-browser-view.md), item 5 and its empty-room consequence:
    center the fitted browser picture without resizing the shared page.
- Amended in part by [0433](0433-tables-tool-steps-questions-and-pictures-in-chats.md) (proposed), item 1: Copy
  stands in the corner of the table, which stays while the cells scroll.

## Context

A table could grow vertically through the chat. Earlier messages waited for
another request at the top and could disturb the reader's position when they
joined. Desktop Settings shared history with durable pages, so opening it could
change where Back and Forward led. A remembered chat beneath a mobile tab could
become the destination of an edge swipe.

The browser's Chromium viewport belongs to the bot and every viewer. Resizing
it to fit one panel would change the site's layout, screenshots and coordinates
for everyone, not just remove empty room in that panel.

## Decision

1. **Tables scroll locally.** All Markdown views use the same table box. Small
   tables keep their natural size; wide and tall ones scroll on both axes, no
   wider than their parent and no taller than 24rem or half the viewport
   height, whichever is smaller. Use the inherited `--viewport-height` where
   present, otherwise `100dvh`; the chat log resets that variable, so this does
   not promise keyboard-specific resizing. Keep native touch scrolling,
   selection and pinch zoom. Contain horizontal overscroll; vertical scrolling
   can continue into the surrounding chat or document at the table's boundary.
   The existing Copy button stays in its gutter
   outside the scrolling cells and copies the entire table, not just its view.
2. **Earlier pages do not reopen the chat.** After the reader scrolls upward,
   prefetch within two view heights of the top, bounded to 160–1200px. Opening
   the chat alone does not trigger this prefetch. Request only once for an
   unchanged older edge, not again because live messages arrived or an anchor
   correction moved the scroller.
   Keep the visible message anchored across delayed pages and dropped rows,
   including physical scrolling that has not yet reached its scroll handler.
   Expensive prepended history joins in bounded text-cost chunks without the
   chat's opening delay or entrance animation. Message links and search reveal
   the target window at once. Existing row memoization, the bounded event
   window, read-only history route, 40-event pages and lack of device-persisted
   chat history remain unchanged.
3. **Temporary layers stay out of history.** Desktop Settings and its nested
   pages temporarily replace the URL; the desktop bot profile keeps the same
   address as a state overlay. The Inbox's hidden-channel approval or question
   dialog also keeps its address, at every width. None adds Back, Forward or recent stops,
   and opening, navigating within or closing them preserves the Forward branch.
   Closing the profile removes only that layer, returning to Settings or chat
   details beneath it; closing an Inbox dialog returns to Inbox. Neither uses
   browser Back or leaves a Forward step that reopens it. Workspace and browser
   Back and Forward dismiss all temporary layers and traverse durable pages
   beneath them. Settings URLs stay copyable; direct links still open
   Settings, and closing one restores its background or the starting page by
   replacement. Phone Settings stays a real tab with navigable detail pages.
   Chat details remain a navigable page, not a temporary layer.
4. **Tab roots have no in-app back swipe.** Friends, Chats, Inbox and the
   Settings list do not reveal a remembered chat behind them. The custom edge
   gesture is iOS-only; it still returns from conversations, drafts, profiles
   and nested Settings pages, and can dismiss non-inline Settings. Web has no
   custom edge-back gesture. The iOS webview's own history swipe stays off.
   On Android, system Back at a tab root backgrounds the app instead of
   traversing tab history; details and overlays keep existing native Back.
   Explicit Back and Forward controls, message Reply swipes, table scrolling
   and browser controls are unchanged. Browser- or OS-owned history gestures
   outside the app's control cannot reliably be distinguished from explicit
   Back and are not claimed blocked.
5. **Center the picture, not the shared viewport.** Browser pictures fit and
   center horizontally and vertically like computer screens, including beside
   the chat, over the page and on a phone. Empty space can appear on both sides
   or above and below. Panel resizing and local pinch or double-tap zoom do not
   send a browser resize or zoom action. Coordinates and pan limits account for
   the centered picture. Intentional keyboard page zoom while in control stays
   as in [0296](0296-zoom-in-the-live-browser-view.md).

## Alternatives considered

- **Resize Chromium to the panel.** Not chosen: a viewer would change the
  bot's page and everyone else's view. Centering is the owner's fallback.
- **Record every dialog as a page.** Not chosen for desktop temporary layers:
  it can consume Back steps and discard an existing Forward path. Phone tabs
  and genuine detail screens still belong in history.
- **Disable every back action.** Not chosen: details and conversations still
  need to return to their parent; only tab roots have no in-app back swipe.
- **Let the whole page scroll a large table.** Not chosen: it widens the page
  on phones and makes the chat hard to navigate.

## Consequences

- A tall table has its own vertical scroll area inside the chat. Copy still
  includes rows and columns outside it.
- A desktop Settings URL can be shared without making Settings a recent-page
  or navigation stop in the originating tab.
- A tall browser panel can still have empty room: centering does not make its
  page taller or switch the site to a phone layout.
- No history API, browser protocol or stored-data change is needed.
- This ADR records the implementation choices, not a verification result.
  Real-device gestures, native shells, Safari, accessibility and the feel of
  long-history scrolling need the [targeted checks](../quality.md#web-feel-checks).

## Open questions

- Whether the owner accepts the drafted details and limits.
- How nested scrolling and edge gestures feel on real iOS and Android devices.
