# 0185 — Chat search panel

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (pending)
- Extends [0182](0182-workspace-navigation.md).
- Amended in part by [0300](0300-calm-floating-chat-layout.md) (proposed): the
  field is in the chat list, and the panel is wider than it, over the chat.
- Amended in part on 2026-12-29 by [0317](0317-search-message-contents.md)
  (proposed): both layouts also search messages.

## Context

Moving search into the toolbar left results in the sidebar. The owner
asked for search to expand where the user is typing.

## Decision

On wide screens, focusing “Search chats” expands the field downward into
a panel of the same width. Show unread chats, drafts and recent places
before the user types. Offer filters for unread chats and drafts, and a
separate view for finding recent places by title. Keep the sidebar intact.

On narrow screens, keep filtering the chat list in place. Neither layout
searches message history.

## Alternatives considered

Keeping results in the sidebar makes users look away from the field and
replaces their usual list while they search.

## Consequences

The panel temporarily covers part of the workspace. Users can open a
result with the arrow keys and Enter or dismiss the panel with Escape.

## Open questions

None yet.
