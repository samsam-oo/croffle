# 0126 — Chat-list and live-viewer controls

- Status: proposed
- Date: 2026-12-23
- Deciders: project owner
- Owner-directed: the live browser choices should be easier to find without
  moving the picture; chat-list actions should be clearer, and Organize
  should require an unmistakable confirmation.
- Amends, in part:
  - [0082](0082-one-screen-for-computer-and-browser.md), item 2: the live
    browser's bot and browser choices in both viewer sizes;
  - [0074](0074-flat-chats-folders-and-a-helper-model.md), items 1 and 10:
    chat-list top controls and the Organize confirmation;
  - [0103](0103-compact-mode-for-the-chat-list.md), item 1: placement of
    the chat-list options control.
  No API or data changes are proposed here; the notice timing and affordance
  are part of this UI proposal.
- Note (2026-12-24, owner-directed): pressing the Organize icon shows the
  text "Organize", the button growing to the left, and pressing it once more
  starts Organize (summarized). This replaces, in item 3, the kept icon
  footprint and the prompt, and in the consequences "without expanding". The
  icon and the controls beside it stay in place; there is no separate prompt
  or cancel button. Escape, an outside press, or blur still cancels. The text
  below is unchanged.
- Note (2026-12-29, owner-directed): the archive notice goes away by itself,
  too. As drafted, it gets the six seconds, the strip and the pause of item 4;
  what a notice says after "Undo" goes after three seconds. The text below is
  unchanged.
- Note (2026-12-29, owner-directed, later): the archive notice goes away after
  2.5 seconds instead of six. Organize keeps the six seconds of item 4. The
  strip runs for as long as its notice, and the pause stays.
- Note (2026-12-29): proposed [0319](0319-suggest-a-reload-after-an-update.md)
  adds a notice below that of item 4, which stays until dismissed.
- Note (2026-12-26): proposed [0169](0169-unread-messages-on-folders.md)
  replaces only the chat count in item 3 with an unread message count.
- Superseded in part by [0300](0300-calm-floating-chat-layout.md) (proposed):
  on wide screens Organize and New folder are in Chat list options, and the
  search shares its row with New chat and New bot (item 2); folders are cards
  instead of tinted headers with a guide line (item 3). Organize still needs a
  second press.

## Decision

1. In both sizes of the live viewer, the title opens a compact dropdown for
   choosing the bot and browser. It opens under the title, over the picture.
   The existing Computer/Browser source switch is unchanged.
2. The chat-list top actions are ordered Organize, New folder, and Chat list
   options. Search occupies the full available width.
3. The first Organize press does not run Organize. It keeps the action's
   icon footprint and presents a small, clear prompt to press again. Escape,
   an outside press, or blur cancels. A separate press confirms and runs
   Organize. No particular prompt copy or implementation is prescribed.
   Folder rows have a subtle tinted header and slightly bold title, with a
   quiet right-side count of the chats shown inside (not pinned or archived).
   Their children are indented 12px behind a slim vertical guide; folder
   groups have 8px separation. The chevron animates alongside the existing
   folder icon, without card styling.
4. After Organize files chats, its "Undo" notice has a progress strip
   shrinking along the bottom and disappears after six seconds. Hovering or
   focusing the notice pauses the countdown so Undo remains usable. This does
   not change the archive notice or the "No related chats found"
   notice, which still disappears after three seconds.
5. Standby, loading, and empty-tab backgrounds use the plain `bg-monitor`
   surface without moiré rings or related decorative layers. Existing icons,
   text, and states stay; actual screen and browser content are unchanged.

## Consequences

The viewer choices remain within the viewer, and the chat-list controls keep
search visually distinct from actions. Confirmation is explicit without
expanding or rearranging the Organize control.
