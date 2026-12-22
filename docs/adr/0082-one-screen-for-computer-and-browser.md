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
  elsewhere), which now also cover the browser as described here.
- Builds on: [0008](0008-screen-control-and-viewing.md) and
  [0032](0032-at-a-glance-ui-and-first-view-review.md). Both connections,
  the scopes, the approvals, the profiles, and who may act at a time are
  unchanged.
- Amended in part by:
  [0086](0086-continue-work-in-the-same-window-and-tab.md) (proposed):
  items 1 and 2, where "Step screenshots in chat", off by default, sits
  under the picture. The rest of this ADR stands.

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
   bot on one node, in the same frame with the same "Pin screen",
   "Expand screen", "Minimize screen", and "Stop preview". There is no
   "Browser" button and no browser window. "Screen" is a toggle for the
   pin (item 6).
2. **The switch (owner-directed; details drafted).** Below the picture, in
   both sizes, and in the idle popup, "Computer" and "Browser" choose the
   source. Only one source is connected at a time: switching ends one
   connection before the other opens, keeps the size and the pin, and
   starts view-only. Both choices stay visible when one is unavailable;
   choosing it connects to nothing, closes a running view, and shows the
   idle popup on that source with the reason and the switch. The popup,
   not the live view, also offers the node when there are several and, in
   a group chat, the bot whose browser to see. Those picks are remembered
   while the chat is open. A switch in the live view goes to the target
   shown there before, else to the one a running turn used last, else to
   the last pick, else to the first.
3. **What it shows first (owner-directed; rules drafted).** The screen
   the AI is working on is the last one a running turn of the open chat
   really used, by the order in which its actions were sent, whichever
   member acted. The idle popup offers that one each time it is opened.
   When no running turn used either, it offers the computer, or the
   browser if that is all there is.
4. **`ai_screen` for the browser (drafted).** The engine appends the event
   of 0071 item 6 also for each `/browser` action of an AI turn, after the
   action was really written to the node's link and before its outcome:

   | Source | `text` |
   |---|---|
   | computer | `<ai_started cursor>:<node id>`, unchanged |
   | browser | `<ai_started cursor>:<node id>:browser` |

   `bot_id` names the bot whose browser it is. The other fields, and the
   rules for calls that write none, are those of 0071: nothing for an
   action that waits, was denied, was refused, or was never sent, and
   nothing for what a viewer does. It holds no address, page text, typed
   text, or type of action. There is no new wire field and no change of
   API.
5. **Opening on its own (drafted).** A browser opens on its own under the
   conditions of 0071 item 7, with a node that offers its browser now in
   place of one that shares its screen. A small, unpinned view follows the
   AI between computer and browser, between nodes, and between the
   browsers of a group's members, unless another running turn still works
   on what is shown. Opening and following are always view-only.
6. **The pin holds the user's choice (pin toggle owner-directed; rules
   drafted).** "Screen" in the header and "Pin screen" on the view are one
   pin, and the button shows its state. A pinned or large view is never
   replaced by what the AI does next and never closes by itself.
   - *Nothing is open:* a press pins and opens the idle popup, which stays
     when the user presses or works elsewhere. Its close button, Escape
     while the focus is in it, or a second press closes it and unpins.
     "Preview" still has to be pressed, and its view is pinned. The open
     popup does not give way when the AI acts.
   - *A view is open*, or waits for its node: a press only pins or
     unpins. It never stops the view, connects again, or counts as a
     dismissal.
   - *Switching the source* by hand pins the view, or the popup when the
     other source is unavailable (item 2).
   - *Unpinned* means automatic, not hidden, also for a view the user
     opened or switched: it follows the AI (item 5) and closes as in
     item 7.

   "Stop preview" closes a view. It is remembered as in 0071 item 8 for
   the running turns that used what was shown, or what the user switched
   away from in that view, and covers both sources: those turns open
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
8. **Taking over stays different (labels unchanged).** Both need the large
   view, and both start view-only.
   - *Computer:* "Take over" and "Exit takeover". The bot is not stopped,
     and one viewer per node is possible.
   - *Browser:* "Take control" and "Return control". The engine makes the
     bot's browser actions wait meanwhile (0079 item 8), and others may
     watch. Tabs, the address field, and page navigation are part of the
     large view.

   Shift+Esc ends either. Minimizing, switching the source, stopping, and
   leaving the chat end it too.

## Alternatives considered

- Two buttons and two views, as before: not chosen by the owner; the user
  had to know which one the bot was using.
- The browser's window as the shared design: not chosen by the owner, who
  prefers the Computer Use view; it also covered the chat.
- Both pictures side by side: not evaluated in depth; it does not fit the
  small view or a phone, and would keep two connections open.
- Following the AI always, also after the user switched: rejected; the
  picture would change under the user's hands.
- "Screen" as a button that shows and hides: not chosen by the owner.
  Hiding is "Stop preview"; the button decides whether the view stays.
- Opening the browser from `ai_tool`: rejected for the reason of 0071; it
  does not prove that the action was sent.
- A new event kind or field for the browser: not chosen; the turn, the
  node, and the bot are the same facts, and the suffix leaves the
  computer's text as it was.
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
  used which node's browser, and when. That adds one small event per
  browser action and nothing about its content.
- An app from before this change ignores the browser's text, which its
  strict pattern does not match, and an engine from before it never
  writes one; the browser then opens only by hand.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether 30 seconds feels right in real use.
- Whether opening on its own needs a setting to turn it off, perhaps for
  the browser alone, since its pages can be more private; open for the
  computer since [0071](0071-nodes-in-settings-and-a-floating-screen.md).
