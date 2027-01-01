# 0082 — One Screen for a bot's computer and browser

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the owner suggested showing Browser Use and
  Computer Use in one screen, with a toggle switch below the picture, the
  screen the AI is working on as the default, and the design of the
  Computer Use view, which is the direction the owner wants. The owner
  also found that the view opens and closes too quickly while work is
  going on, and asked for a more relaxed moment to hide it, and later
  the same day for the "Screen" button in the chat header to pin and
  unpin instead of showing and hiding (all summarized from Korean).
- Drafted for this change and not approved by the owner: everything else
  below, namely the labels, the `:browser` suffix of `ai_screen`, what
  counts as the screen the AI is working on, a browser that opens on its
  own, when a view stays with the user's choice, what the pin does in
  each state, what an unavailable source shows, control of the browser
  only in the large view, and the 30 seconds.
- Supersedes, in part:
  - [0079](0079-browser-for-bots-on-a-node.md) item 9 (a "Browser" button
    and a view of its own in the chat header), and item 6 only where it
    says that no `ai_screen` is written and the browser never opens on
    its own;
  - [0071](0071-nodes-in-settings-and-a-floating-screen.md) item 8 only
    in the 5 seconds and in that a view the user opened stays until they
    stop it, and item 4 only in what a press on "Screen" does.
- Amends, in part: 0071 items 4 to 9 (the "Screen" button, the floating
  screen, `ai_screen`, opening and closing on its own, and a view in use
  elsewhere), which now also cover the browser as described here, and
  item 4 also in that the idle popup is now the small view itself, before
  it connects (item 1 here), and item 5 also in the width and place of the
  small view, which rests where it is let go instead of in a corner, and in
  how it is expanded (items 1, 9, and 10 here); and
  [0014](0014-m1-workspace-and-tooling.md) item 11 and the
  [0013](0013-design-system.md#m1-implementation-status) M1
  implementation status only where the inline `style` allowlist is
  empty, as [0043](0043-resizable-workspace-panes.md) did before. Their
  text is unchanged.
- Builds on: [0008](0008-screen-control-and-viewing.md) and
  [0032](0032-at-a-glance-ui-and-first-view-review.md). Both connections,
  the scopes, the approvals, the profiles, and who may act at a time are
  unchanged.
- Amended in part by:
  [0086](0086-continue-work-in-the-same-window-and-tab.md) (proposed):
  items 1 and 2, where "Step screenshots in chat", off by default, sits
  under the picture. The rest of this ADR stands. 0086 as revised removes
  that choice again: the AI's own screenshots show in the chat, and this
  view has no part in them.
- Revised on 2026-12-22, while this draft was neither committed nor
  accepted, after the owner said that the default browser is not a node
  (0079 as revised): items 1, 2, 4, and 5 name the default browser beside
  one on a node, and its `ai_screen` has no node.
- Revised again on 2026-12-22, while still a draft that is not accepted,
  after the owner suggested that the small view can be resized and that on
  a phone it floats at nearly full width (summarized from Korean): item 9
  is new. Those two wishes are owner-directed; the handle, its label and
  keys, the numbers, and how long a width lasts are drafted.
- Revised once more on 2026-12-22, still a draft that is not accepted,
  after the owner found that the small view could not be moved further up,
  that it needs no button to expand, and that the switch should be smaller
  (summarized from Korean): items 1, 2, and 9. Those three wishes are
  owner-directed; the distances, the start below the header on a phone,
  and the side edge as the resize handle are drafted.
- Revised a fourth time on 2026-12-22, still a draft that is not accepted,
  after the owner found that pressing "Preview" replaced one component with
  another, and asked for the same one before and after, which can also be
  moved before "Preview", and then for a large view without a border, like
  the small one, that zooms from the small picture and back (summarized
  from Korean): items 1, 2, 3, 6, and 9, and item 10, which is new. Those
  wishes are owner-directed; what the view shows before it connects, its
  labels, keys, and focus, how long its place lasts, where the controls of
  the large view sit, and what happens with reduced motion are drafted.
- Revised a fifth time on 2026-12-22, still a draft that is not accepted,
  after the owner asked to take over in the small view, beside the switch,
  without expanding it, for "Close screen" on the `×` of every view, for
  "Stop preview" to end only the connection and go back to standby in the
  same place, and to choose a computer's node also while connected
  (summarized from Korean): items 1, 2, 6, 8, and 9. This replaces "control
  only in the large view" of the first draft. Those wishes are
  owner-directed; the labels, "Cancel takeover", what still moves the view
  during a takeover, and what ends one are drafted.
- Revised a sixth time on 2026-12-22, still a draft that is not accepted,
  after the owner asked for the small view to stop at any place, the very
  bottom included, then for no takeover in the small view, only in the
  large one, with the switch centered, and for the title of a live browser
  to change what is shown (summarized from Korean): items 1, 2, 6, 8, and 9.
  This withdraws the takeover in the small view of the fifth revision. Those
  wishes are owner-directed; the margins, what the arrow keys do, how a
  place is kept when the window changes, and the labels, groups, and focus
  of the choices behind the title are drafted.
- Amended in part (2026-12-23; proposed
  [0126](0126-chat-list-and-live-viewer-controls.md)): in both viewer
  sizes, the live browser title opens a compact bot-and-browser dropdown
  under the title over the picture. The existing Computer/Browser source
  switch is unchanged.
- Amended in part by [0310](0310-end-unused-live-browser-views.md)
  (proposed), only for a browser: a view that nobody uses for 10 minutes ends,
  also when pinned or large.
- Amended in part (2026-12-29) by
  [0324](0324-the-live-browser-view-comes-back-with-its-chat.md) (proposed),
  only for a browser: items 6, 7 and 9, where leaving the chat resets the pin,
  the width and the place. The view still ends, but comes back with the chat
  unless it was closed.
- Amended in part (2026-12-30) by [0367](0367-a-new-browser-view.md) (proposed):
  items 8 to 11, how the window looks and where its buttons are, and that a
  large view stands beside the chat where there is room.
- Revised a seventh time on 2026-12-22, still a draft that is not accepted,
  after the owner found that the large view looks odd and squeezed on a
  phone, and suggested showing something pretty while the browser is at an
  empty `about:blank` (summarized from Korean): items 8 and 10, and item 11,
  which is new. A better large view on a phone and something in place of an
  empty page are owner-directed; the full dark surface, its rows and limits,
  what is left out while view-only, and the look, texts, and conditions of
  the start screen are drafted.

## Context

A bot can act on a node's desktop
([0058](0058-ai-screen-observation-through-cua-driver.md)) and in a
browser of its own ([0079](0079-browser-for-bots-on-a-node.md)). The chat
header had a button for each. The desktop floated over the chat and
opened when the bot used it; the browser filled a window of its own, had
to be opened by hand, and hid the chat. To watch a bot work, the user had
to know which of the two it was using and look in the right place.

A bot also often works in short bursts. A view that closed 5 seconds
after each reply kept appearing and disappearing.

The app learns that a desktop is in use from `ai_screen`. Browser actions
had no such event, and their `ai_tool` is written before the action is
sent, so it does not prove that anything happened.

## Decision

1. **One "Screen" (owner-directed; labels drafted).** The chat header has
   one button, "Screen". The floating and the large view of 0071 show
   either the **computer**, a node's desktop, or the **browser** of one
   bot, the default one or one on a node, in the same frame with the same
   "Pin screen", "Minimize screen", "Stop preview", and "Close screen", the
   `×` in every state. "Stop preview" only ends the connection: the small
   view goes back to standby on the same target, in the same place and
   width, pinned and with the focus on "Preview". From the large view it
   goes back to the small one. "Close screen" removes the view. The small
   picture itself is the control named "Expand screen": a click, a tap, or
   Enter or Space on it expands the view. It shows no icon or tooltip for
   that. There is no "Browser" button and no browser window. "Screen" is a
   toggle for the pin (item 6).

   There is no separate popup before a preview. The small view is
   **on standby** until it connects: the same frame in the same place and
   size, with "Preview" and what it would show in place of the picture, and
   "Close screen". It connects only on "Preview"; a press elsewhere on it,
   moving it, or resizing it never does. It cannot be expanded and has no
   pin of its own. When a source is unavailable, or a live view waits for
   its node or browser, the same frame says so, without "Preview".
2. **The switch (owner-directed; details drafted).** Below the picture, in
   both sizes, and on standby, "Computer" and "Browser" choose the
   source, in a compact switch, centered under the small picture, that keeps
   its touch targets. Only one source is connected at a time: switching ends
   one connection before the other opens, keeps the size and the pin, and
   starts view-only. Both choices stay visible when one is unavailable;
   choosing it connects to nothing, ends a running connection, and puts the
   view on standby on that source with the reason and the switch.

   "Browser to view" chooses between "Default browser", always first, and
   the nodes that offer a browser now, by name. "Node to view" chooses
   between the nodes that share their screen now, on standby, while waiting,
   and below the live picture, small and large. "Browser to view" and, in a
   group chat, the bot whose browser to see show in that place only on
   standby and while waiting. Each shows only when there is a choice. Picks
   made on standby are remembered while the chat is open.

   A live browser has no such row. Its title, with the status and a chevron
   ("Live · croffle · Default browser"), is a button in both sizes, "Change
   browser: " and the title; where the view is very narrow only the title's
   text is hidden. It opens the group "Choose browser" within the view, with
   "Bot", the bots of this chat, and "Browser to view", both also with a
   single entry. In the small view the group opens on the side of the
   picture away from the edge it rests at, so that the picture stays where
   it is; in the large one it opens in the bar below the picture. Choosing a
   bot keeps the browser's place, and choosing a place keeps the bot. The
   focus moves to the current bot, and back to the title after a choice,
   Escape, or a second press. Escape closes only the choices first, also
   during control. Expanding, minimizing, and a change of what is shown close
   them too. The title does not drag the view.

   Changing any of these live ends one connection, and any control, before
   the other opens view-only, and pins, as the switch does. Choosing what is
   already shown in "Choose browser" only closes the choices.

   The switch in the live view goes to the target chosen by hand in
   that view, else to the one a running turn used last. Failing both, it
   goes to the last computer picked on standby, else to the first; for the
   browser, to where the user last picked or previewed one in this chat, else
   to the default one. If that browser is not available, the switch ends the
   connection and puts the view on standby, which names another one, if there is
   one, and connects only on "Preview". So a node's browser that neither the
   user chose nor a bot is using never opens from the switch. A live view
   whose browser goes away waits for it; only the user, or the AI's next
   action (item 5), moves it to another one.
3. **What it shows first (owner-directed; rules drafted).** The screen
   the AI is working on is the last one a running turn of the open chat
   really used, by the order in which its actions were sent, whichever
   member acted. "Screen" offers that one each time it opens the view.
   When no running turn used either, it offers the computer, or the
   browser if that is all there is.
4. **`ai_screen` for the browser (drafted).** The engine appends the event
   of 0071 item 6 also for each `/browser` action of an AI turn, after the
   action was really written to the browser service or the node's link and
   before its outcome:

   | Source | `text` |
   |---|---|
   | computer | `<ai_started cursor>:<node id>`, unchanged |
   | default browser | `<ai_started cursor>:browser` |
   | browser on a node | `<ai_started cursor>:<node id>:browser` |

   `bot_id` names the bot whose browser it is. The other fields, and the
   rules for calls that write none, are those of 0071: nothing for an
   action that waits, was denied, was refused, or was never sent, and
   nothing for what a viewer does. It holds no address, page text, typed
   text, or type of action. There is no new wire field and no change of
   API.
5. **Opening on its own (drafted).** A browser opens on its own under the
   conditions of 0071 item 7, with the browser service running, or a node
   that offers its browser now, in place of one that shares its screen. A
   small, unpinned view follows the AI between computer and browser,
   between the default browser and nodes, and between the browsers of a
   group's members, unless another running turn still works on what is
   shown. Opening and following are always view-only.
6. **The pin holds the user's choice (pin toggle owner-directed; rules
   drafted).** "Screen" in the header and "Pin screen" on the view are one
   pin, and the button shows its state. A pinned or large view is never
   replaced by what the AI does next and never closes by itself.
   - *Nothing is open:* a press pins and opens the view on standby, which
     stays when the user presses or works elsewhere. "Close screen", Escape
     while the focus is in it, or a second press closes it and unpins.
     "Preview" still has to be pressed, and its view is pinned. A view on
     standby does not give way when the AI acts.
   - *A view is open*, or waits for its node: a press only pins or
     unpins. It never stops the view, connects again, or counts as a
     dismissal.
     *Superseded 2026-12-31 by
     [0401](0401-browser-view-with-a-tab-per-chat.md): a press now makes the
     view large or small.*
   - *Switching the source*, or the node, browser, or bot to view, by hand
     pins the view, also when it goes on standby because the other source is
     unavailable (item 2).
   - *Unpinned* means automatic, not hidden, also for a view the user
     opened or switched: it follows the AI (item 5) and closes as in
     item 7.

   "Stop preview" and "Close screen" both end a live view (item 1). Either
   is remembered as in 0071 item 8 for the running turns that used what was
   shown, or what the user switched
   away from in that view, also when the switch led through standby
   (item 2), and covers both sources: those turns open
   neither the computer nor the browser again. Other turns are not
   affected, and unpinning does not undo it. Leaving the chat resets the
   pin.
7. **Closing later (a longer time asked for by the owner; 30 seconds
   drafted).** A small, unpinned view closes 30 seconds after the turns
   that used it ended, instead of 5. If a bot uses it again within that
   time it stays open, and the full 30 seconds start over when that work
   ends. Unpinned while nobody uses it, it closes 30 seconds later. When
   the page is hidden, such a view still closes at once; leaving the chat
   still ends every view.
8. **Taking over only in the large view (owner-directed; details
   drafted).** Every connection starts view-only, and the small view always
   is: it has no button for control or for a phone's keyboard, and no press
   or key on it reaches the computer or browser. The large view offers
   control while it is live.
   - *Computer:* "Take over" and "Exit takeover". The bot is not stopped,
     and one viewer per node is possible.
   - *Browser:* "Take control" asks for control. The engine makes the bot's
     browser actions wait meanwhile (0079 item 8), and others may watch.
     Until control is granted the view stays view-only and the button reads
     "Cancel takeover"; then it reads "Return control". Tabs, the address
     field, and page navigation are part of the large view; on a phone they
     show only as far as they are of use (item 10).

   Input reaches the picture only once control is there. Taking control
   leaves the pin as the user set it: a large view neither follows the AI
   nor closes by itself anyway (item 6), and once minimized it goes by the
   pin again.

   Shift+Esc ends either, and cancels a request for a browser that is still
   pending. So do minimizing, switching the source, node, browser, or bot,
   "Stop preview", "Close screen", and leaving the chat; whatever is shown next
   starts view-only. The AI's `offer_takeover`
   ([0104](0104-the-ai-manages-croffle-itself.md)), which only points at the
   button, is refused while the view is small; the AI makes it large first.
9. **The size and place of the small view (resizing, nearly full width on
   a phone, docking further up, and resting at any place owner-directed;
   details drafted).**
   - *Default:* in a viewport narrower than 40rem, its width less 12 CSS
     pixels on each side (296 of 320, 366 of 390); from 40rem up, 20rem as
     before.
   - *Before connecting:* everything in this item also holds on standby and
     while the view waits. Its empty area, or the control "Move screen
     preview" from the keyboard, moves it, and the same edge resizes it.
     "Preview", switching the source, and waiting keep its exact place and
     width.
   - *Place:* the view opens at the top right, 8 CSS pixels below the safe
     area. Dragged, it rests exactly where it is let go, also in the middle
     or at the very bottom, over the message field. It does not snap to a
     corner or an edge, and no room is kept for the message field. The whole
     view with its controls stays in the visible window: 8 CSS pixels from
     the top and the bottom and 16 from the sides, 12 in a viewport narrower
     than 40rem, all inside the safe areas and above an open keyboard. Let
     go further out, it glides back to there.

     An arrow key moves it to the edge on that side and leaves the other
     direction as it is. `screen_view` with a `corner` (0104) puts it in
     that corner. With `prefers-reduced-motion: reduce` it does not glide.

     The place is kept as the distance from the two edges of the corner
     nearest to it. Resizing it, more controls, and a changed window or
     keyboard keep that distance. Where it does not fit, the view is
     only held inside the window, and returns to its place once there is
     room.
   - *The header and focus:* while the view covers "Screen" in the chat
     header, and not when it is merely near it, that button is
     hidden, also from the keyboard, unless it has the focus; "Pin screen"
     on the view does the same, and on standby, where there is no pin,
     "Close screen" closes the view. Opened with "Screen", the view takes
     the focus: on "Preview", or on "Move screen preview" when nothing can
     be previewed. After
     "Preview" the focus moves to the small picture, and closing returns it
     to "Screen"; a view that opens on its own takes none.
     In a viewport narrower than 40rem it starts below the header
     instead, where the height leaves room for that, so that a view that
     opens on its own does not cover the way back to the chat list. The
     user moves it over the header by dragging, or with Up, which goes
     straight to the upper edge; a top `corner` of `screen_view` is below the
     header again. The place lasts through "Preview", "Stop preview",
     switching, waiting, and expanding and minimizing, until the view is
     closed or the chat is left.
   - *Resizing:* the picture's side edge toward the middle of the page is
     a handle named "Resize screen preview", clear of the controls above:
     at the left in a view nearer the right, at the right in one nearer the
     left.
     A slim bar marks it, always on touch and otherwise on hover or
     keyboard focus, without a tooltip. Dragging it toward the middle
     widens the view. Left and Right move that edge 16 CSS pixels, Home
     and End set the narrowest and widest width, a double click restores
     the default, and Escape cancels a drag. Dragging the rest of the
     picture moves the view.
   - *Limits:* 12rem to 40rem, never wider than the viewport less its side
     margins. Where the viewport is short, such as a phone on its side or
     above its keyboard, the view is narrower, so that the whole 16:9
     picture and the controls fit; more controls scroll. A chosen width
     that does not fit is kept and used again once there is room.
   - *Lifetime:* one width for both sources, kept while the chat is open,
     also through switching, expanding and minimizing, reconnecting,
     "Close screen", and "Stop preview". It is page memory only, like pin
     and place: leaving the chat or reloading restores the default.
   - Moving and resizing do not reconnect, pin, or start control, and the
     large view keeps its own size. The chosen width and place reach the
     layout as `--screen-preview-width`, `--screen-offset-x`, and
     `--screen-offset-y`, inline `style` allowlist entries for
     `ViewerFrame.tsx` alone (0013 item 4).
10. **The large view (borderless and zooming owner-directed; details
    drafted).** Like the small view it has no frame, border, or panel
    around the picture, also during a takeover. Its controls are bars of
    their own outside the picture, so that they never cover what the user
    watches or acts on: above it the status, the name, "Pin screen",
    "Minimize screen", "Stop preview", and "Close screen", and for a
    browser its tabs and address field; below it the switch and the
    controls of item 8, which say who has control. Escape or a press beside
    the picture and the bars minimizes it, except during a takeover, or
    while Escape first closes "Choose browser" (item 2).

    *On a phone* (a viewport narrower than 40rem or lower than 32rem, so
    also on its side) it is one opaque dark surface over the whole visible
    screen, with nothing of the chat behind it. The same controls are
    full-width rows on that surface, inside the safe areas: the status, the
    name, and the buttons at the top, a browser's address below them, and
    the switch and the control button at the bottom. The picture has the
    full width and the height between them, at least 8rem, centered in its
    own shape, never cropped or stretched. "Minimize screen" and Escape
    minimize it; a press beside the picture does not. Where less than 28rem
    of height is visible, as over a keyboard, the view scrolls.

    While view-only, a browser there shows its address as text, "New tab"
    for an empty tab, and the number of tabs if there are several. In
    control it has the tabs with "New tab" and "Close tab", "Back",
    "Forward", "Reload", and the address field, with "Go" once an address is
    being entered.

    Expanding zooms from exactly where the small picture is to the large
    one, and minimizing zooms back to it. The connection is the same
    throughout. With `prefers-reduced-motion: reduce` the size changes at
    once, without the zoom.
11. **An empty tab (showing something there owner-directed; details
    drafted).** In place of the white picture of an empty tab, both sizes
    show a start screen: a globe on the rings of the view on standby, and
    "New tab". The large view adds "Pages the bot opens appear here.", or, in
    control, "Enter an address to open a page.", and its address field is
    empty, with a placeholder instead of `about:blank`.

    It shows only while the page is at exactly `about:blank` and its picture
    is entirely white; a page that something was written into is shown as
    it is. It is drawn by the app over the picture: it opens no page and
    changes nothing in the browser or in what the bot sees. While it shows,
    clicks, scrolling, and keys on the picture are not sent to the page; in
    control, a click or tap on it moves the focus to the address field.

## Alternatives considered

- Two buttons and two views, as before: not chosen by the owner; the user
  had to know which one the bot was using.
- The browser's window as the shared design: not chosen by the owner, who
  prefers the Computer Use view; it also covered the chat.
- Both pictures side by side: not evaluated in depth; it does not fit the
  small view or a phone, and would keep two connections open.
- Following the AI always, also after the user switched: rejected; the
  picture would change under the user's hands.
- A popup at the header button before a preview, as in 0071: not chosen by
  the owner; the view changed and jumped on "Preview", and could not be
  moved before.
- "Screen" as a button that shows and hides: not chosen by the owner.
  Hiding is "Close screen"; the button decides whether the view stays.
- Opening the browser from `ai_tool`: rejected for the reason of 0071; it
  does not prove that the action was sent.
- A new event kind or field for the browser: not chosen; the turn, the
  node, and the bot are the same facts, and the suffix leaves the
  computer's text as it was.
- Taking over in the small view too, beside the switch, as in the fifth
  revision: dropped by the owner the same day. The small view is only for
  watching.
- A small view that settles in the nearest corner, with room kept for the
  message field at the bottom, as in 0071 and the earlier revisions: not
  chosen by the owner; it could not be left in the middle or at the very
  bottom.
- One label for both kinds of takeover: not chosen; only the browser's
  stops the bot, and one name would hide that.

## Consequences

- One place to watch a bot, whichever tool it uses, and the chat stays in
  view beside it.
- A bot's browser can now appear without a tap on a device that shows the
  chat. It may show a signed-in page, such as mail, to anyone who sees
  that device. No access is new: every active device could already open
  it by hand.
- An automatic view stays 25 seconds longer. For a computer it holds the
  node's only viewer slot for that time, so another device may be refused;
  a browser can have several viewers.
- Every device, and the stored log, can tell from `ai_screen` which turn
  used the default browser or which node's, and when. That adds one small
  event per browser action and nothing about its content.
- Acting on what a small view shows takes one step more: it is expanded
  first, and the large view covers the chat meanwhile.
- Left there by the user, a small view covers the message field or a message
  until it is moved, or closed.
- An app from before this change ignores the browser's text, which its
  strict pattern does not match, and an engine from before it never
  writes one; the browser then opens only by hand.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether 30 seconds feels right in real use.
- Whether a chosen width should be remembered for other chats or after a
  reload, like the chat list's.
- Whether opening on its own needs a setting to turn it off, perhaps for
  the browser alone, since its pages can be more private; open for the
  computer since [0071](0071-nodes-in-settings-and-a-floating-screen.md).
