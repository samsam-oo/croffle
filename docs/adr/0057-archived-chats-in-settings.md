# 0057 — Archived chats in Settings, restored before they open

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the user asked (summarized; asked for, not
  drafted defaults) that archived items move to Settings, listed per
  bot, and that an archived chat be restored before its conversation
  can be seen. The layout, the separate group chats entry, what a row
  shows, which archived items are listed, and the restore rules below
  are drafted for this change and not approved by the owner.
- Amends, in part: [0047](0047-chat-explorer-and-group-chats.md)
  item 3 (the explorer's "Archive" section and search including
  archived chats) and item 6 (an archived chat staying readable and
  usable, and archived items moving to "Archive"), and the Settings
  side rail and phone page list of
  [0026](0026-settings-window-and-autosave.md) item 1, which gain
  "Archived chats", and the consequence of
  [0056](0056-bots-in-the-settings-sidebar.md) that only "Bot settings"
  nests. Their texts are not rewritten. Storage, the
  `archived` flag, the tree API and its `archive` change, the
  `chat_tree` event, and everything else in 0047 stay.
- Amended in part by: [0061](0061-archived-chats-in-bot-settings.md)
  (proposed): item 1's "Archived chats" branch in General is gone; each
  bot's page under "Bot settings" ends with its "Archived chats", and
  group chats are under a "Group chats" entry at the end of that
  branch. Items 2 to 6 stand.
- Note: since [0066](0066-one-chats-list-with-group-chats-as-roots.md)
  (proposed) a group holds several chats and its own folders; an
  archived group chat's or folder's location starts with its group's
  name. The rest of this ADR stands.
- Amended in part by:
  [0074](0074-flat-chats-folders-and-a-helper-model.md) (proposed): the
  archived chats of every bot are on one page, Settings → Other →
  Archived chats, folders have one level, and there are no groups with
  names of their own. Restoring before opening, and the rule as a view
  rule only, stand.
- Superseded in part by: [0083](0083-names-instead-of-internal-ids.md)
  (proposed; the owner directed on 2026-12-22 that the app show no
  internal IDs), only in item 1: bots with the same name are numbered
  instead of told apart by their ID.
- Amended in part by:
  [0295](0295-schedules-bring-archived-chats-back.md) (proposed), only items 4
  and 6 and the consequences: a schedule that runs in a hidden chat brings it
  back, out of an archived folder to the top level.
- Amended in part by: [0432](0432-archived-chats-open-read-only.md) (proposed;
  owner direction, 2027-01-01): an archived chat opens without being restored,
  read only, also by its link. Where archived items are listed, and that none is
  in the chat list or ordinary search, stand.

## Context

[0047](0047-chat-explorer-and-group-chats.md) (proposed) kept archived
chats and folders in a collapsed "Archive" section of the explorer and
in search, and an archived chat opened and worked like any other. The
user wants archived items out of the chat explorer entirely, kept per
bot in Settings, and wants a chat's conversation hidden until it is
restored.

## Decision

1. **Where archived items are listed.** Settings has "Archived chats"
   in its General group, after Privacy: a disclosure branch like "Bot
   settings" ([0056](0056-bots-in-the-settings-sidebar.md)), collapsed
   when Settings opens, whose nested list holds one entry per bot (its
   avatar and name, same-name bots told apart by their ID) in the order
   the engine lists bots, then one separate "Group chats" entry. Group
   chats and group chat folders are listed only there, never under
   their lead bot. Choosing an entry shows a page titled with that bot
   or "Group chats", listing that bot's archived direct chats and
   folders or the archived group chats and group chat folders, or "No
   archived chats.".
2. **Only the outermost archived items.** A list shows a chat or
   folder whose own `archived` flag is set and that is not below
   another archived folder. Something archived below an archived
   folder is not listed separately: once that folder is restored, it
   appears in the list on its own.
3. **Title and metadata only.** A row shows the item's title, "Chat"
   or "Folder", and where it sits ("In <folder> › <folder>" or "At the
   top level"), never a message, preview, member list, or the
   conversation itself, and its one action is "Restore" (named "Restore
   <title>"). There is no open, rename, pin, move, or delete in this
   list. While the engine is not connected the buttons are disabled
   and the page says "Connect to the engine to restore chats."; a
   failed restore says "Couldn't restore <title>." with the reason.
4. **Restore.** "Restore" sends the existing tree change
   `{"op":"archive","kind","id","archived":false}`. The item comes back
   where it was, in the same folder or at the root of its bot or of
   group chats, with its pin as before; restoring a folder brings back
   everything below it that is not archived itself.
5. **Nothing archived in the explorer.** An archived chat or folder,
   and every chat and folder below an archived folder (archived through
   its ancestor), is absent from the explorer tree, "Pinned", and
   search results; the explorer has no "Archive" section. Its
   conversation, last-message preview, and live state are not shown
   anywhere until it is restored. When the chosen chat is hidden
   (archived on this or another device, or below an archived folder),
   the conversation pane, without a dialog, shows the primary chat of
   the first bot, in the engine's order, whose primary chat is visible,
   else the most recently active visible chat; with no visible chat it
   says "No chats to show" and that archived chats stay in Settings
   under "Archived chats" until restored. The choice is kept, so a
   restored chat opens again unless another was chosen meanwhile.
   While the tree is still loading, no chat is shown.
6. **A view rule, not access control.** This is how the app presents
   the tree, not a permission. The engine is unchanged: no migration,
   no new route, op, or event, and no change to the CLI. `GET
   /api/chat/tree` still returns every chat and folder with its
   `archived` flag, and any active device may still read and use any
   session through the API and socket as before; archiving still only
   hides and deletes nothing.

## Current engine API

The owner's 2026-12-31 request for detailed archived-chat discovery is now
implemented as a separate read-only `POST /api/chat/archived`; its drafted
contract is beside Message search in [security.md](../security.md).
Unlike the old metadata-only row proposal in item 3, this API includes bot
names, folder paths, dates, message counts and the tree's message previews,
and searches title/bot/folder substrings with filters, sorts and bounded pages.
Per the owner's later clarification, message text and matching snippets need
`search_messages:true`; the latest-message preview field remains available.
An `archived_by_folder` filter selects or excludes inherited archives, and
archive dates sort in either direction.
It lists archived private chats themselves, including those archived only
through an ancestor, rather than folders or only outermost archive markers.
Hidden chats, channel-only chats, retired records and retracted messages are
excluded. Migration `0179` records future archive-marker dates; older unknown
dates remain unknown. This is engine-only: no new visual design was built,
and the app's restore-before-opening behavior, existing restore operation and
active search are unchanged. The API details are not separately owner-approved.

## Alternatives considered

- Keeping the "Archive" section in the explorer, as drafted in 0047:
  replaced at the user's request.
- Listing group chats under their lead bot: not chosen; a group
  belongs to all its members, as the explorer's "Group chats" section
  already shows.
- Listing every archived item, also those below an archived folder:
  not chosen; one restore of the outermost item is enough and the list
  stays short.
- Opening an archived chat read-only: not chosen; the user asked that
  it be restored first.
- Enforcing the rule in the engine: not chosen; the tree is shared by
  every active device, which may change it anyway, so a server check
  would protect nothing.

## Consequences

- Restoring is the only way back to an archived chat in the app.
- The Settings sidebar has two nested branches, "Bot settings" and
  "Archived chats".
- Anything that still happens in an archived chat, such as a scheduled
  turn, channel messages into an archived primary chat, or an approval
  waiting in manual mode, is not shown in the explorer until the chat
  is restored.
- Older clients still show archived chats as 0047 drafted; the engine
  does not tell them apart.

## Open questions

- Whether this ADR is accepted, and whether the layout and rows stay as
  drafted.
- Whether work waiting in an archived chat, such as an approval, should
  be signalled before it is restored.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
