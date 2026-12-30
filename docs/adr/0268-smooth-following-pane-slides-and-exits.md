# 0268 — Smooth following, pane slides and exits

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-28 (summarized from Korean):
  the app feels stiff and should feel as smooth as OpenMausBot. The owner
  then approved a proposed list:
  - follow a reply smoothly and stop when the reader scrolls;
  - render only what an event changes;
  - open a long chat on its latest rows;
  - open dialogs without restyling the page;
  - keep Integrations from shifting while it loads;
  - slide phone panes over their full width;
  - give dialogs and bottom sheets an exit;
  - show sent messages at once
    ([0267](0267-show-sent-messages-at-once.md)).

  Everything else below is drafted and not approved individually.
  OpenMausBot is a methodology reference only, as in
  [0001](0001-product-scope-and-architecture.md).
- Amended in part by [0291](0291-motion-that-holds-in-webkit.md) (proposed):
  how the view follows, the rows a chat opens with, covered panes, the fade
  of wide panes, and their constants.
- Amends in part (all proposed):
  - [0013](0013-design-system.md): the motion scale. Two motions run from
    scripts with constants of their own;
  - [0026](0026-settings-window-and-autosave.md) items 3 to 5: Settings has
    an exit, its phone pages slide, and a search result also waits for
    sections that load above it;
  - [0027](0027-conversation-first-workspace.md) item 3: two phone panes
    show while one slides over the other;
  - [0037](0037-send-during-a-reply-and-paged-history.md) item 9: loaded
    messages join the view in steps;
  - [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md)
    item 6: how the view follows a growing reply;
  - [0204](0204-mobile-conversation-details.md) item 4: what the phone
    transitions are.

- Amended in part by [0378](0378-scroll-and-navigation-without-surprises.md)
  (proposed), item 3: expensive prepended history joins in bounded text-cost
  chunks without the opening delay or entrance animation; visible-message
  anchoring preserves the reader's motion.

## Context

The app already had entrance motions. It felt stiff because it answered late
and dropped frames:

- the thread jumped by a whole line whenever a reply wrapped;
- each event rendered the whole chat again, and a long chat was drawn in full
  before it opened;
- opening a dialog restyled every element of the page;
- a phone pane moved in by 16 px while the old one vanished, and dialogs
  vanished when closed.

## Decision

1. **Read and render only what is new.** The timeline reads only the events
   added since the last time, and a growing reply is parsed as Markdown only
   from its last open block. If anything else changed, read everything again:
   for the timeline, a log that didn't just grow, such as when a finished
   reply is compacted; for Markdown, a link or footnote definition, which
   earlier text may use. An item that reads the same keeps its object.
   Entries are memoized and get only the values they use. Rows render in
   groups of about 20, so an event touches one group. Each row has
   `contain: layout style`, so a new line lays out one row, not the thread.
   The chat list renders only when something it shows changes.
2. **Follow a reply smoothly.** While the reader is at the end, the thread
   glides after a growing reply, also in a thread shorter than the view. New
   posts in shared rooms move it the same way. Scrolling up stops it at
   once, and it stays stopped until the reader returns to the end. The thread
   lands at once when a chat opens, the view is resized, the way is far or
   the page is hidden.
3. **Latest rows first.** Open a long chat on its latest rows. Earlier loaded
   ones join above in steps, without moving the view. They wait while the
   page is in use or a pane slides. Scrolling up to them brings them in right
   away, before the engine is asked for more. A link to a message still
   renders all loaded rows at once.
4. **Phone panes slide.** The upper pane moves over its full width, and the
   one beneath drifts along. This covers chats, new chat and new bot, details
   opened from Inbox and Friends, Settings pages, **Chat details** and the bot
   profile. Going back during a slide turns it around where it is, and a
   finger can catch it. Tab switches are immediate. Browser Back and Forward
   slide only if the browser says that it didn't animate the step itself.
   Wide panes keep their short fade.

   A covered phone pane at rest has `content-visibility: hidden` (the
   `pane-asleep` utility), or `visibility: hidden` where the browser lacks
   it. It keeps its state and scroll position but isn't painted, focusable or
   exposed to assistive technology. `inert`, `visibility` and
   `pointer-events` would hide it too, but every element inherits them, so
   each change restyled the whole chat at both ends of a slide.
5. **Dialogs and sheets leave.** Dialogs, the image viewer and the Settings
   window fade out; bottom and side sheets slide out. The page is usable from
   the moment of closing: the layer that leaves is inert and focus is back.
   It keeps its last look. Opening it again during the exit starts fresh.
6. **Nothing secret lingers.** A dialog that shows or takes a secret has no
   exit. Its content leaves the page as it closes, also when a window around
   it still fades out. This covers:
   - Vault: the editors for items, providers and 1Password originals, and
     the secure form;
   - keys and tokens: AI sign-in, **Add channel**, **Add provider** and
     **Replace key** in Integrations, and a channel request opened from the
     Inbox, which can ask for a token;
   - one-time links: device pairing, member invitations, **Add node** and
     the QR scanner;
   - the whole Settings window when it closes on Vault, Integrations or
     Channels, since those pages show or take secrets themselves.

   Dialogs without a secret keep their exit, such as the question before
   deleting a Vault item.
7. **Menus close at once, on purpose.** So do pickers and tooltips. They are
   used often and quickly, and an exit would only be in the way.
8. **Integrations fills in order.** A section shows once those above it have
   loaded or failed. Three placeholder rows stand in for a list, but only
   when loading takes long enough to notice.
9. **Reduced motion.** All of this is then immediate. Only the delay of the
   placeholder rows stays, since it isn't motion.

The constants, all drafted:

| Motion | Value |
|---|---|
| Following | closes the rest of the way at a rate of 40 per second; goes on for 1 s after a reply ends; lands at once beyond 75% of the view's height |
| Opening a chat | all rows up to 30; otherwise the latest 20, or more if they don't fill the view, and the earlier ones after 300 ms, 20 at a time |
| Pause in joining | until 400 ms after the last touch, key press or scroll wheel, and during a slide |
| Rows rendered together | groups of 20 |
| Phone panes | 300 ms, or 120 to 300 ms when turned around halfway; the pane beneath drifts 25% of the width |
| Dialog, image viewer and scrim | 150 ms to leave |
| Bottom sheet | 300 ms to arrive, 200 ms to leave |
| Side sheet | 300 ms each way |
| Placeholder rows | after 200 ms |

## Alternatives considered

- **Only adding more motion.** It would run on top of blocked frames and
  still feel stiff.
- **The browser's own smooth scrolling.** Not evaluated in depth. The target
  moves with every line, and the app must tell its own scrolling from the
  reader's.
- **Rebuilding the timeline for each event.** Built first. Keeping equal
  items saved the rendering, but reading the whole log again still made each
  piece of a reply cost more in a long chat.
- **`content-visibility: auto` on the rows.** Tried. Tracking each row made
  it slower than `contain: layout style`, and Safari before version 26
  can't find skipped text in the page.
- **Rendering only the rows in view.** Not evaluated in depth. Rows differ
  in height, and links, anchors and the browser's own search rely on them.
- **An exit for every layer.** Rejected for menus and for anything with a
  secret (items 6 and 7).

## Consequences

- Anything passed to every chat entry must keep its identity between events.
  Otherwise the whole chat renders again. A test counts the renders.
- A dialog that its caller stops rendering needs `DialogExit` around it, and
  one that shows or takes a secret needs `instant`
  ([rules](../quality.md#motion-proposed)).
- The page is free during an exit because Radix Dialog 1.3.6 lets go of a layer
  early. Check this again when upgrading it.
- A dialog still vanishes at once if its action also removes the page around
  it, such as when deleting a bot.
- A chat opened from Settings appears at once. When a phone chat slides away,
  its floating screen is hidden immediately.
- A long chat shows sooner but takes more work in total, since its rows join
  in steps.
- **Chat details** still makes the chat under it `inert`, so opening it
  restyles the whole chat.
- The browser's own search misses rows that haven't joined yet. "Jump to
  latest" from an older part of a chat still renders everything in one step.
- If MCP servers load slowly, the sections below them stay hidden until the
  answer or a failure.
- Late frames still make larger steps. Smoothness depends on the device and
  its load, so no frame rate or opening time is promised.
- **Checked in headless Chromium only.** Not verified: real phones and
  computers, Safari and other WebKit views, Firefox, the Tauri apps and a
  real engine. Above all, check on an iPhone that a chat keeps its scroll
  position after Back and reopening, since the covered pane relies on
  `content-visibility` ([checks](../quality.md#phone-motion-checks)). Slides
  from Friends and shared rooms were tested without a browser.

## Open questions

- Whether the project owner accepts the drafted details
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- How following and slides feel on a real iPhone, where the system has its own
  back gesture and scrolling.
