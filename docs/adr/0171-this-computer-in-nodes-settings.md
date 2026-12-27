# 0171 — This computer in Nodes settings

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (details pending)
- [0212](0212-windows-desktop-and-screen.md) (proposed) also offers
  Start and Stop in the Windows tray. The status entry still opens Nodes.
- User direction: put the desktop node in Settings instead of a popup and
  keep internal IDs out of the app. The placement and navigation below are
  drafted.
- Supersedes [0143](0143-nodes-with-everything-on-by-default.md) item 3,
  [0146](0146-desktop-node-uses-the-home-folder-and-the-web-ui.md) item 2,
  [0153](0153-set-up-the-screen-with-the-node-on-a-mac.md) item 1 and
  [0165](0165-people-and-node-controls.md) items 2–3 only as to where the
  local controls appear and how to open them.

## Context

The desktop app had a Node button in Chats and a separate dialog for this
computer, even though Settings already has a Nodes page. One computer can
appear in both places: running it locally and granting access on the server
are different actions.

## Decision

1. On desktop, put **This computer** above the server's list in Settings →
   Connections → Nodes. Group local setup, start, stop, permissions, bots
   and Mac screen setup there. Keep the list, pending requests and links to
   node details and access on all clients.
2. Remove the Node button from Chats. Keep the pending approval badge.
   The desktop icon's Node entry opens `/settings/nodes`, even if the page
   has lost its connection. Before pairing, show pairing guidance instead.
3. Follow [0083](0083-names-instead-of-internal-ids.md) for names, including
   missing and equal names, errors, tooltips and accessible labels. Keep
   IDs for links and requests, not as labels.

## Alternatives considered

Opening the old dialog from Settings would still put local controls in a
popup. Putting them in a node's details would require a server record even
before setup.

## Consequences

Opening Settings grants nothing. Editing a server grant cannot start the
node. The [separate local review](0165-people-and-node-controls.md) still
protects manual starts, restarts, access changes, removal of unfinished
setup and Mac permission requests. Stopping needs neither consent nor a
server connection.

## Open questions

None yet.
