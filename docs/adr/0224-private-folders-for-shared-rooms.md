# 0224 — Private folders for shared rooms

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (pending)
- Supersedes only the top-level restriction in
  [0222](0222-private-order-for-shared-rooms.md).

## Context

A person can put a group chat beside a project folder but cannot drag it
inside with the project's bot chats. The people sharing a conversation
need not share a filing system.

## Decision

1. Let any shared room in Chats move into and out of folders at any
   level. Drag with a mouse or long press and drag on touch. Drop on a
   folder's middle third to move inside, or on its top or bottom third
   to place the room immediately before or after that folder as a sibling.
   Moving a folder carries its whole branch.
2. Save the folder and order on the participant's workspace, across
   devices. Do not change the shared timeline, membership or anyone
   else's list. No room pin, rename or individual archive.
3. Archiving a folder hides its whole branch until restored. It does not
   close a room. Restoring a folder cannot reopen a closed room or put
   a private worker thread in Chats.
4. Keep [Organize](0211-organize-folders-first.md) a one-time sort after
   filing. Among visible siblings at every level, put folders first,
   preserving order among folders and among private chats and rooms
   together. Never auto-file rooms or send them to the helper.

## Alternatives considered

Keeping rooms at the top level preserves manual order but still splits a
project across two lists. Sharing folder placement would let one member
rearrange another's workspace.

## Consequences

Migration `0114` gives the local room copy an optional folder. Existing
rooms start at the top level. The [chat tree](../security.md#chat-explorer-and-group-chats)
keeps mappings under archived folders so clients can distinguish hidden
rooms from new rooms that have no placement yet.

## Open questions

None yet.
