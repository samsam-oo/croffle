# 0182 — Workspace navigation

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (pending)
- On wide screens only, supersedes the no-top-bar rule in
  [0027](0027-conversation-first-workspace.md) item 2 and the placement
  of search in [0126](0126-chat-list-and-live-viewer-controls.md) item 2.
- Superseded in part by [0300](0300-calm-floating-chat-layout.md) (proposed):
  no toolbar above both panes and no "Recent pages" button. Back and Forward
  are at the top left of the chat pane, search is in the chat list, and recent
  pages are in the search panel. What they do stands.

- Amended in part by [0378](0378-scroll-and-navigation-without-surprises.md)
  (proposed): desktop Settings, the desktop bot profile and Inbox's
  hidden-channel approval or question dialog (at every width) are not Back, Forward or
  recent-page stops; opening or closing them preserves the Forward branch.
  Settings temporarily replaces the URL; the other two keep it unchanged.
  Back and Forward traverse the underlying pages and dismiss the layer.

## Context

The owner asked for an easy way to go back inside the app, with navigation
and search above the whole workspace rather than inside the sidebar.
The browser's own Back button can take someone out of the workspace.

## Decision

On wide screens, use one toolbar spanning the sidebar and the chat above
both panes. Place Back, Forward, and Recent pages to the left of the
existing "Search chats" field. Keep chat-list actions in the sidebar.

Use only the current workspace's history in this tab.
Disable each arrow when there is no page in that direction. Recent pages
lists up to ten distinct other pages, including pages reachable by Forward.
Choosing one goes straight to its existing place in history.

## Alternatives considered

Putting the controls in the sidebar would squeeze search when the sidebar
is narrow and make navigation look specific to the chat list.

## Consequences

The toolbar takes a row above both panes, but search no longer depends on
the sidebar width. Narrow screens keep search in the chat list. The
browser's own navigation stays unchanged.

## Open questions

None yet.
