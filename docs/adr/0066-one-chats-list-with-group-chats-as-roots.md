# 0066 — One "Chats" list: bots and group chats as reorderable roots with several chats each

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the owner asked (summarized from Korean) to merge
  the separate bot and group chat parts of the left pane into one list
  named "Chats" instead of "Bots", where ordinary bots and group chats
  live side by side; in exchange, their order can be changed freely by
  dragging; and suggested, as "might be good", that a group chat, like a
  bot, can open several chats, "like Slack's DM list, but with depth
  inside". Only these directions are the owner's: one "Chats" list
  mixing bots and groups, an order set by drag and drop, and group
  chats holding several chats with depth below them. Everything else
  below (storage, migration `0032`, the wire fields, the order rules,
  what is fixed for a group, the labels, keys, and touch behavior) is
  drafted for this change and not approved by the owner.
- Amends, in part:
  [0047](0047-chat-explorer-and-group-chats.md) items 1 to 4, 6, and 7
  (a group chat becomes a group root holding several chats and its own
  folders; one "Chats" section replaces the "Group chats" section and
  the bots' rows; roots are ordered by hand; new tree fields and
  changes);
  0057 and
  0061 (an archived group
  chat's location starts with its group's name; the "Group chats" page
  in Settings stays). Their texts are not rewritten.
- Builds on: [0024](0024-tonal-chat-app-design.md) (tonal direction),
  [0037](0037-send-during-a-reply-and-paged-history.md) (one reply at a
  time per session),
  0055,
  [0063](0063-group-chat-bots-with-direct-chat-tools.md),
  [0064](0064-several-group-members-answering-at-once.md), and
  0065 (what a group turn gets, who
  answers, and steering, all unchanged and per chat).
- Superseded by:
  [0074](0074-flat-chats-folders-and-a-helper-model.md) (proposed; the
  owner asked on 2026-12-22 for a flat list with optional folders and
  clarified that groups do not exist outside a conversation, not even in
  the database). Only two rules stand: every chat is its own session
  (item 2), and `reorder` is a relative change applied under the tree's
  lock (items 4 and 6), now over chats and folders.

## Context

Since [0047](0047-chat-explorer-and-group-chats.md) the left pane has
held a "Group chats" section with group folders and group chats, and
below it one expandable row per bot with that bot's folders and direct
chats. A bot could have many chats, but a group chat was a single
conversation: talking to the same members about something else meant
creating a second group with the same members and keeping both apart
by title. Bots and groups sat in fixed places, groups above, bots in
the engine's order, with no way to put the conversations one uses most
at the top.

The owner wants one list of conversations in the manner of Slack's
direct message list, bots and groups side by side in an order the user
chooses, where each entry opens to more than one chat and to folders.

## Decision

1. **One "Chats" list (owner-directed; layout drafted).** The left
   pane keeps "Search chats" and "Pinned" (only while a chat is
   pinned) at the top and then one section, "Chats", in place of the
   bot rows and the "Group chats" section. Its heading offers "New
   bot" and "New group chat"; there is no "New group folder" there,
   no Move button, and no Activity Bar. In it every bot and every group
   is a **root**: one expandable row, bots and groups mixed in one
   order (item 4). A bot root shows the bot's avatar and name, a group
   root the group's icon and name (its accessible name such as "Team
   room", its children labelled "Team room chats"). Below a root sit
   its folders and chats exactly as below a bot in 0047 item 3,
   "General" among them; a group's chats show no repeated group icon.
   A root's actions are "New chat for <name>" and "New folder for
   <name>" for both kinds, and a group root's menu also renames the
   group. The default bot still starts expanded. Search,
   pinning, live states, row menus, F2, and the arrow, Home, and End
   keys work on group roots and their chats as on bots. On a narrow
   screen the list keeps the same rows, with "Search chats" and
   "Pinned" fixed above the scrolling list and nothing extra in the
   heading.
2. **A group holds several chats (owner-suggested; mechanics
   drafted).** A **group** has a name (`group_title`, 1 to 80
   characters, the rules of 0047 item 5) and the members and lead of
   0047 item 1, both fixed for every chat of the group. Its ID is the
   session ID of its first chat. Creating a group creates that first
   chat, titled "General", with the name given in "New group chat" as
   the group's name (left empty, named after the participants). "New
   chat for <group>" creates another chat of the group at once,
   titled "New chat", with the same lead and members, and opens it;
   the AI never names a group chat
   (0055).
   Every chat of a group is its own session with its own history,
   queue, current reply or batch, steering, and room transcript
   ([0037](0037-send-during-a-reply-and-paged-history.md),
   [0063](0063-group-chat-bots-with-direct-chat-tools.md),
   [0064](0064-several-group-members-answering-at-once.md),
   0065); a turn in one chat sees
   none of the group's other chats, and `/history` still reads only the
   current chat. Renaming a group renames the root only; renaming a
   chat, "General" included, renames that chat only.
3. **Folders and moves stay inside a root (owner-directed depth;
   rules drafted).** Each group has its own folders, nested up to 8
   levels like a bot's (0047 item 4); a group's folders hold only that
   group's chats and folders. A chat or folder moves only within its
   root, to the root's top level or into one of its folders, by
   dragging it onto a folder or its own root row, or by Ctrl+X or ⌘X
   and Ctrl+V or ⌘V; the engine refuses a move into another bot or
   another group, even one with the same members, with `invalid`.
4. **Roots in one shared order (owner-directed drag and drop; storage
   drafted).** The order of roots is kept in the engine and is the same
   on every device. A root row is dragged with a mouse, or after a long
   press on a touch screen, between other roots; the upper or lower
   half of the row under the pointer places it before or after that
   root, shown by an insertion line, and the list scrolls near its
   edges. From the keyboard, Alt+Up and Alt+Down on a focused root move
   it one place, announced to screen readers. A drop sends one relative
   change (item 6) that the engine applies under the tree's lock, so
   two devices reordering at once both land in a valid order. While a
   root is dragged, no row opens and no root expands on hover. Roots
   the stored order does not name yet (a new bot or group, or every
   root before the first reorder) follow the named ones: bots by ID,
   then groups by ID. Nothing is stored until the first reorder, which
   stores the whole resolved order; an entry naming a root that no
   longer exists is skipped.
5. **Archived items (drafted).** Archiving stays per chat and folder
   (0047 item 6, 0057); a root,
   bot or group, is never archived and stays in "Chats" even when all
   its chats are archived. An archived group chat or folder leaves the
   tree, "Pinned", and search as before and is listed, outermost items
   only, on the "Group chats" page under Settings → Bot settings
   (0061), its location
   starting with the group's name; "Restore" puts it back in place.
6. **Tree API (drafted).** `GET /api/chat/tree` keeps
   `{"chats","folders"}` and adds:
   - on every group chat, `group_id` (the group's ID, which is the ID
     of its first chat) and `group_title` (the group's name, distinct
     from the chat's `title`); direct chats carry neither;
   - on every group folder, `group_id`, with `bot_id` `null`;
   - `order`, `[{"kind":"bot"|"group","id"}]`: every root exactly once,
     already resolved as in item 4. A client that gets no `order` (an
     older engine) or one that misses a root appends the missing roots
     the same way, bots by ID, then groups by ID.

   `POST /api/chat/tree` keeps every change of 0047 item 7 and:
   - `{"op":"chat","bot_id","members","title","folder_id":null}` with
     members still creates a group, `title` its name, and answers the
     group's ID, also the ID of its "General" chat; a group is a root,
     so `folder_id` must be `null`;
   - `{"op":"group_chat","group_id","title","folder_id"}` creates
     another chat of that group (`folder_id` a folder of the same group
     or `null`), with the group's lead and members, and answers its ID;
     `group_id` must name a group, not one of its later chats;
   - `{"op":"folder","bot_id":null,"group_id","title","parent_id"}`
     creates a group folder; a bot's folder keeps `bot_id` and has no
     `group_id`, and exactly one of them is set;
   - `{"op":"rename","kind":"group","id","title"}` renames a group,
     `id` its group ID, and changes no chat's title; `move`, `pin`, and
     `archive` have no group kind;
   - `{"op":"reorder","kind","id","target_kind","target_id","after"}`
     (both kinds `bot` or `group`, `after` a boolean) puts the root just
     before or after the target root and answers `{"id"}` with the moved
     root's ID; a root onto itself, an unknown root, a later chat of a
     group given as a group, or a wrong field is `invalid`. The engine
     applies it to the resolved order and stores the whole result in
     one step.

   Every change still appends one `chat_tree` event that tells every
   device to fetch the tree again, and the limits, authentication, and
   body size of 0047 item 7 are unchanged; a group's chats count toward
   the 4096 chats. In the app a root's scope is one number, the bot's ID
   for a bot and the negative group ID for a group, used only inside
   the page.
7. **Storage and migration `0032` (drafted).** Migration
   `0032_chat_roots.sql` adds to `croffle.sessions` a nullable
   `group_id`, set only on a group's later chats to the group's first
   chat, and a nullable `group_title`, set exactly on a group's first
   chat; a session's group is `coalesce(group_id, id)`. `group_id` is
   fixed once set, and a later chat must have the same lead and members
   as its group's first chat. `croffle.chat_folders` gains a nullable
   `group_id`, never set together with `bot_id`, and the scope that
   composite foreign keys already compared becomes the bot's ID for a
   bot and the negative group ID for a group, so the database itself
   refuses a chat or folder in another root, even a group with the same
   members; depth and cycles stay checked by the engine under the
   tree's lock. The new table `croffle.chat_roots` (`position`, and
   exactly one of a unique `bot_id` or `group_id`) holds the stored
   order and starts empty. A session inserted with members but no
   `group_id` becomes its own group, named after its title.

   Every existing group chat becomes its own group, even when two have
   the same members: the session keeps its ID, which becomes the
   group's ID, and its title, pin, archive state, folder, and history,
   and its title is copied as the group's name. Each existing group
   folder goes, with its ID, to the lowest-numbered group with a chat
   below it; every other group with a chat below it gets copies of the
   folders on that chat's path (title, archive state, and creation
   time), and its folders and chats are moved into the copies, so
   every chat keeps its path. A folder with no group chat below it
   follows its parent's group, or at the top level the lowest-numbered
   group. With no group chat at all, the existing group folders stay
   unassigned and hidden, and the first group created takes them all.
   No session or event ID changes.
8. **Compatibility and rollout (drafted).** The new fields are
   additions: an app from before this change ignores `order`,
   `group_id`, and `group_title`, still lists every group chat in its
   "Group chats" section (a group with several chats as several group
   chats of the same members), and can still create a group at the top
   level; creating a group inside a folder, or moving a chat or folder
   into another group's folder, is now `invalid`. Socket
   messages, events, mentions, and what a group turn receives are
   unchanged. As in 0047 item 14, every older engine writing to the
   same database must be stopped before migration `0032` runs.

## Alternatives considered

- Keeping "Group chats" as a section above the bots: the owner asked
  to merge them into one "Chats" list.
- A fixed order, such as by latest activity or groups first: not
  chosen; the owner asked that the order be set freely by dragging.
- Keeping one conversation per group and creating another group with
  the same members for a new topic: what 0047 did; the owner suggested
  several chats per group instead.
- Merging existing groups with identical members into one group during
  the migration: not chosen; it would change titles and where chats sit
  without asking, and two such groups may have been kept apart on
  purpose.
- Storing the order on each device: not chosen; the tree is shared by
  every device and nothing about chats is kept in the browser (0047
  item 8).
- An absolute position or the whole order in each reorder: not chosen;
  a relative change applied under the tree's lock survives roots added
  or moved by another device meanwhile.
- Members or a lead that differ per chat of a group: not chosen; a
  group with other members is another group.

## Consequences

- Bots and groups are reached from one list in the user's order, and a
  group can hold separate topics without repeating its members.
- A group's chats share members but not context: a member remembers
  nothing from one of the group's chats in another, as before between
  separate groups.
- The tree answer grows by `order` and the group fields; older apps
  keep working but show a group's chats as separate group chats.
- A migrated group's first chat keeps its old title, which is also the
  group's name, until either is renamed; only groups created after the
  change start with a "General" chat.
- The drag behavior was not tried on a real touch device.

## Open questions

- Whether a group's members or lead can change, for all its chats.
- Whether a whole bot or group can be archived or hidden from "Chats".
- Whether a group's chats should ever see each other's history.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
