# 0071 — Nodes in Settings and a floating screen in the chat

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Supersedes, in part: [0035](0035-screen-with-the-open-conversation.md)
  items 2, 3, and 5 (the screen panel, as a pane on narrow screens and a
  column on wide ones, with the nodes, their grants, and "Add node" in
  it), and [0027](0027-conversation-first-workspace.md) items 2, 3, 7,
  and 8 only where they give the screen panel a column or pane of its
  own and put the nodes and their grants in it. 0035 item 1 (no Screen
  in the chat list) and the rule of its item 4 stand: a preview belongs
  to the open chat on this device and ends with it, and no viewer runs
  out of sight.
- Amends, in part:
  - [0018](0018-m4-app-client-shell-and-device-credentials.md) item 5:
    where nodes are approved and edited and where the screen shows; the
    three levels (status, view-only preview, deliberate takeover), the
    viewer, and the relay are unchanged;
  - [0022](0022-node-onboarding.md) items 2 and 3: where "Add node" and
    the pending node are found; the link, the commands, and the dialog
    are unchanged;
  - [0026](0026-settings-window-and-autosave.md) item 1: the Connections
    group gains "Nodes", which answers its open question for nodes;
  - [0043](0043-resizable-workspace-panes.md) items 1 to 4 and 6: only
    the chat list stays resizable; the screen divider, its width, and
    `--workspace-screen` go away;
  - [0047](0047-chat-explorer-and-group-chats.md), where it speaks of the
    screen panel of a chat: the floating screen belongs to one chat in
    the same way, and in a group chat it follows whichever member acts;
  - [0058](0058-ai-screen-observation-through-cua-driver.md) item 7: a
    dispatched observation or input also writes `ai_screen` (item 6).
- Amended in part by: [0079](0079-browser-for-bots-on-a-node.md)
  (proposed), only item 1: the new scope Browser is not preselected when a
  node is approved. The rest of this ADR stands.
- Superseded in part by: [0082](0082-one-screen-for-computer-and-browser.md)
  (proposed), only in items 4 and 8: "Screen" in the header now pins and
  unpins, any small, unpinned screen closes by itself, also one the user
  opened, and it does so 30 seconds after the work ends instead of 5.
  0082 also amends items 4 to 9: the same view shows a bot's browser,
  with a switch below the picture, and `ai_screen` is also written for
  browser actions, with the suffix `:browser`. Its item 9 replaces the
  width in item 5: the small view is nearly full width on a phone and can
  be resized. It rests wherever it is let go instead of settling in the
  nearest corner, also close to the upper edge, and is expanded by the
  picture itself, without a button on it. The idle popup of item 4 is
  replaced by that same view, not yet connected, and the large view has no
  border and zooms from the small one. Taking over still needs the
  large view, as in item 5. "Stop preview" goes back to the view before
  "Preview" while "Close screen" closes it.
- Amended in part by:
  [0086](0086-continue-work-in-the-same-window-and-tab.md) (proposed),
  only in the consequence that the AI's screenshots are never shown: the
  open chat shows them at the step that asked for them, not in this view.
- Superseded in part by: [0083](0083-names-instead-of-internal-ids.md)
  (proposed; the owner directed on 2026-12-22 that the app show no
  internal IDs), only in item 1: nodes show their names without their ID.
- Amended in part by: [0099](0099-mcp-servers-called-from-a-node.md)
  (proposed), only in item 1: MCP, like Browser, is not preselected when a
  node is approved.
- Amended in part by: [0117](0117-choose-which-bots-may-use-a-node.md)
  (proposed), only in item 1: a node may be limited to chosen bots, which
  are chosen together with its scopes. By default every bot shares it.
- Superseded in part by:
  [0143](0143-nodes-with-everything-on-by-default.md) (accepted), only in
  item 1: Browser and MCP are preselected too when a node is approved.
- Note (2026-12-24, after the user asked for a modal instead of forms and
  details that open inside the list; the layout is drafted, not approved by
  the owner): the page of item 1 is a list of short rows at every width.
  "Details" (name, facts, "Withdraw", and "Revoke") and "Edit access", or
  "Review" for a node that waits for approval, each open in a dialog named
  for the node, on a phone in a sheet from the bottom, one at a time.
  "Review" is one more step before approving and grants nothing itself.
  What a grant holds, the routes, and what asks first are unchanged. The
  text below is unchanged.
- Builds on: [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
  (scopes, the screen relay, one viewer per node) and
  [0032](0032-at-a-glance-ui-and-first-view-review.md) (every screen is
  understandable at a glance).
- Note: on 2026-12-22 the owner suggested moving node management out of
  the right side into Settings and showing the screen like
  picture-in-picture at the upper right when a bot really touches it,
  and then approved the assistant's proposal for both (summarized from
  Korean). Owner-approved with it, as intent:
  - Settings → Connections → Nodes holds adding and pairing, status and
    details, permissions, and removal; the fixed right panel goes away;
  - a monitor button in the chat header, and a small live screen that
    appears at the upper right when the bot really uses the screen, never
    for shell or file work, and always of the node actually in use;
  - dragging it to a corner, a click for a large view (full screen on a
    phone), and control only through a separate button;
  - hiding it a while after the work ends unless pinned, and not
    reopening it during the same work once the user closed it;
  - opening on its own only on the active screen showing that chat, a
    quiet note when another device is already watching, a badge on
    Settings for waiting nodes that leads straight to Nodes, and touch
    and keyboard use.
- Drafted for this change and not approved by the owner: everything
  else below, namely the `ai_screen` event and its text, what counts as
  the same work, the 5 seconds, the sizes, the labels and keys, takeover
  only in the large view, and the contents of each page and state.

## Context

The right panel mixed two unrelated things: managing nodes, which belong
to the whole engine, and watching a bot work, which belongs to one chat.
It took a column of every wide workspace while usually showing an idle
monitor, and on a phone watching the screen meant leaving the chat.

Showing the screen at the right moment needs a fact the app did not
have. The event log holds the exact action text (`ai_tool` or
`approval_requested`), but that is written before the call is sent, may
wait for a decision, may be refused, and names no node when the engine
picks the only eligible one. Guessing from it could open the wrong
node's screen, or one for an action that never ran.

Constraints: the relay allows one viewer per node across all devices;
the event log is replayed to every device on connect; and the design
lint of [0013](0013-design-system.md) is not relaxed.

## Decision

1. **Nodes in Settings (owner-approved; contents drafted).** Settings →
   Connections → Nodes is the only place in the app to add a node,
   approve a pending one, edit or withdraw its scopes, and see its
   status and details, and it can revoke a node after a confirmation.
   The approval keeps every scope preselected, and grants still go
   through `POST /api/nodes/{id}/scopes`. Settings → Devices stays and
   still lists nodes beside the devices, with the same revoke
   ([0042](0042-device-list-details.md)). Nodes show the names of
   [0072](0072-node-names.md) with their ID, since names need not be
   unique, and can be renamed on both pages. Nodes stay shared by every
   bot and device.
2. **Waiting nodes (owner-approved; form drafted).** While a node waits
   for approval, a badge beside Settings at the foot of the chat list
   shows how many wait, including one whose scopes were all withdrawn.
   The badge opens Settings directly on Nodes, also on a phone; the
   Settings button itself opens Settings as before.
3. **No screen column (owner-approved).** The workspace has the chat list
   and the conversation. The chat list stays resizable. On a narrow
   screen the screen is no longer a pane, so there is no "Back to chat";
   the chat stays where it is.
4. **"Screen" in the chat header (owner-approved; details drafted).** The
   open chat's header has a monitor button named "Screen" at every
   width. It opens an idle popup over the chat with "Preview" and a
   choice of node when several online nodes share their screen. Only
   "Preview" connects and shows the floating screen; when there is
   nothing to show, the popup says why. It has no node management.
5. **The floating screen (owner-approved; sizes and labels drafted).** It
   floats over the chat, at first at the upper right, about 320 px wide
   (smaller on a phone), in the screen's own proportions. It can be
   dragged and settles in the nearest corner, and can be moved between
   corners from the keyboard. It has "Pin screen", "Expand screen", and
   "Stop preview", and is always view-only. A click or tap, or "Expand
   screen", opens the large view, which fills a phone's screen; "Minimize
   screen" goes back. Both sizes are one viewer with one connection.
   Only the large view offers "Take over"; "Exit takeover" or Shift+Esc
   ends it. The reconnect action and the VNC login stay. Under reduced
   motion it appears and moves without animation.
6. **`ai_screen` (drafted).** The engine appends one new ordinary event
   for each Computer Use call of an AI turn, an input or a screen
   observation, after the call was really written to the node's link and
   before its `result` or `error`:

   | Field | Value |
   |---|---|
   | `kind` | `ai_screen` |
   | `session_id`, `bot_id` | the chat the turn runs in and the bot that acts |
   | `text` | `<ai_started cursor>:<node id>`, both decimal |
   | `actor_id` | the turn's device, or the device that approved the call |
   | `approval_id` | always 0 |

   The cursor names the turn, and the node is the one the call went to,
   also when the action named none. There is no new wire field and no
   change of API. A call that waits for approval writes it only once it
   was approved and sent; a denied, expired, or refused call, one
   without an available node, and one whose turn was cancelled or ended
   meanwhile write none. `/run`, `/read`, `/write`, channel and other
   agent tools, and `/computer` typed by a person write none. It says
   that a call was sent, not that it succeeded. It is best effort: when
   it cannot be stored, the call goes on and is not repeated. It holds no
   action, coordinates, typed text, window name, or image, and is not
   shown in the chat.
7. **Opening on its own (owner-approved; conditions drafted).** An
   `ai_screen` opens the floating screen of its node, view-only, only
   when all of these hold:
   - it arrived live, while this app was already online; events replayed
     on load or after a reconnect, and older history, never open it;
   - its chat is the open one, not behind Settings or another dialog, in
     a visible and focused window;
   - the node is online and shares its screen.

   An event that arrives while one of them does not hold is not made up
   for later; the next one counts again. Opening never takes the keyboard
   focus and never starts a takeover. When a bot moves on to another
   node, a small, unpinned screen that opened on its own follows, unless
   another running turn of the chat still uses the shown node. A screen
   the user opened, pinned, or expanded, and an open idle popup, are
   never replaced.
8. **Closing (owner-approved; times drafted).**
   - A screen that opened on its own closes 5 seconds after the turns
     that used its node ended (`assistant`, `ai_cancelled`, or
     `ai_failed`), unless it is pinned or in the large view.
   - "Stop preview" closes it at once, and it does not open again on its
     own for the turns running then that used that node, also after
     leaving the chat and coming back, until the page is reloaded. A
     later turn may open it again.
   - When the page itself is hidden, such as a background tab or a
     minimized window, a screen that opened on its own closes at once and
     frees the node's viewer slot, unless it is pinned or in the large
     view. That is no dismissal: the next `ai_screen` of the same turn
     may open it again. A window that only lost focus keeps it.
   - One the user opened stays until they stop it.
   - Leaving the chat always ends the viewer, pinned or not.

   Pin, corner, node choice, and dismissals are page memory only: nothing
   is stored in the browser or sent to the engine.
9. **One viewer per node (relay unchanged).** When another device
   already watches the node, the floating screen says so quietly
   ("Another device is viewing this screen.") and does not retry by
   itself or push the other viewer out. If it opened on its own, it goes
   away like any other.

## Alternatives considered

- Keep the right panel and only add a floating screen: not chosen by the
  owner; the panel is what mixed management with watching.
- A shortcut or summary of the nodes in the chat: not chosen; the owner
  wanted management in Settings, and the badge covers the one case that
  needs attention.
- The browser's own Picture-in-Picture window: not evaluated in depth;
  support differs between browsers, and the view must keep its controls
  and end with the chat.
- Open the screen from the action text of `ai_tool` or from an approval:
  rejected; it is not proof that anything was sent, and may not name the
  node.
- A new field or message on the wire instead of an event: not chosen; an
  ordinary event needs no protocol change and reaches every device in
  the order of the turn's other events.
- Open it for shell and file work too: not chosen; that shows nothing on
  the screen.
- Takeover in the small view: not chosen; a stray click would act on the
  node, and the target is too small to use.
- Several viewers per node: outside this change; it would change the
  relay and the node.

## Consequences

- The chat gets the full width, and watching no longer means leaving it.
- Managing a node takes one more step than before, except when one
  waits for approval.
- A node's screen can appear without a tap on a device that shows the
  chat. Whatever is on that screen is then visible to anyone who sees
  the device.
- An automatic preview takes the node's only viewer slot while it is
  open, so another device may be refused then. With the chat active on
  two devices, only the first one gets the picture.
- The live view shows what the relay shows, not what the AI sees: its
  screenshots ([0058](0058-ai-screen-observation-through-cua-driver.md))
  are still never shown. A node with Cua Driver but without a viewable
  screen acts without a picture.
- Every device, and the stored log, can tell from `ai_screen` which turn
  used which node's screen, and when. That adds one small event per
  Computer Use call and nothing about its content.
- A `croffle.pane-widths` entry from before may still hold `screen`; the
  app ignores it and drops it the next time the chat list's width is
  saved.
- The floating screen is a view rule on one device, not isolation: every
  bot still shares the same nodes and grants, and takeover does not lock
  out the bot.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether opening on its own needs a setting to turn it off, per device
  or per bot.
- Whether 5 seconds and the starting corner feel right in real use, and
  whether pin and corner should be remembered.
- Whether several devices should watch one node at the same time.
- Whether bots should be bound to nodes, still open from
  [0035](0035-screen-with-the-open-conversation.md).
