# 0165 — People and Node controls

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (details pending)
- User direction: move People into the bottom controls as a friends icon
  and redesign Node, including the app's alerts. The layout and the local
  review window below are drafted, not separately approved.
- Supersedes [0146](0146-desktop-node-uses-the-home-folder-and-the-web-ui.md)
  item 3 only in who draws the confirmation: croffle rather than the OS.

## Context

People was a row above the controls at the foot of Chats. It opens a place
for contacts, not a conversation. Node has two different jobs: manage this
computer locally and manage the engine's list of computers from any paired
device. Both need to make the state and next action easy to find. But the
engine supplies the page and could change what it asks the desktop app to do.

## Decision

1. Put the People icon beside Settings, not in a row of its own. It still
   opens `/chats/people` in the main pane. Conversations stay in Chats
   ([0163](0163-local-accounts-and-friends.md)).
2. Lead the desktop Node dashboard with this computer's state and the
   action available now. Keep setup, permissions, bots and Mac screen
   setup together. Use the same visual hierarchy in Settings → Connections
   → Nodes, where a user can review a request or inspect a node's access.
   Granting access there does not start the desktop node.
3. Keep the dashboard in the engine page, but review a manual start,
   restart, access change or removal of an unfinished setup in a separate
   window bundled with the desktop app. The app supplies the request
   details. The engine page can neither supply the controls nor answer.
   Closing the review is not consent. Use the same local window for Mac
   permissions and starting Cua Driver for setup. Opening Cua's installation
   page in a browser needs no confirmation. The notice that croffle is still
   open after its main window closes uses the same window and grants nothing.

## Alternatives considered

- Keep system alerts for app decisions: the existing alerts make the
  server, access and consequences hard to scan together.
- Confirm inside the dashboard: a compromised page could approve its own
  request.

## Consequences

The review must ship with the desktop app, not just a web update. A page
can imitate it but cannot authorize an action. Stop still needs no review;
[automatic start](0149-desktop-node-starts-again-with-the-app.md) repeats
only a saved choice. The app's review does not replace [macOS privacy
prompts or System Settings](0153-set-up-the-screen-with-the-node-on-a-mac.md).
See [security limits](../security.md#node-in-the-desktop-app).

## Open questions

None yet.
