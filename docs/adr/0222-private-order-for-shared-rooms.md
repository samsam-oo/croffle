# 0222 — Private order for shared rooms

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (pending)
- Extends [0074](0074-flat-chats-folders-and-a-helper-model.md) and
  [0211](0211-organize-folders-first.md) to shared rooms in Chats.

## Context

Shared rooms appeared together in Chats. With a folder followed by rooms
A and B, dragging could not put A above the folder and leave B below it.
The people in a room share its history, not their workspaces.

## Decision

1. Allow a room to come before or after another room, private chat or
   folder at the top level. A folder travels with its contents. Keep
   rooms out of folders and pins. Reordering grants no rename or archive
   action. Groups of the user's own bots remain ordinary private chats.
2. Save positions in the engine's existing order for the signed-in
   account. Use the account's local copy of each room, not a position
   on the room host. Other devices of that account see the same order.
   No change goes to the room timeline, other accounts or a model.
3. On Organize, put folders first below pins. Keep the remaining private
   chats and rooms in their relative order as one list. Never offer rooms
   to the helper or file them. Undo restores the exact previous order,
   even when no chat changed folders.

## Alternatives considered

A separate room order still keeps A and B together. Saving the order on
one device would let the same account see different lists on a Mac and
an iPhone.

## Consequences

Migration `0112` gives local room copies numeric keys for the
[chat tree](../security.md#chat-explorer-and-group-chats). A position
is not permission to read a room. Closed rooms remain in
[history](0221-closed-shared-chats.md), not Chats.

## Open questions

None yet.
