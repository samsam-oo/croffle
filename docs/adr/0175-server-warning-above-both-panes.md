# 0175 — Server warning above both panes

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner
- Amends [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md)
  item 10 only for the placement of the lost connection notice.

## Context

The notice in the chat list is out of sight when a chat fills the phone
screen. The user asked for a bar at the very top instead.

## Decision

Show a compact warning bar across the top of the workspace, above both
panes. It shows the current server address and “Change server…” while the
app keeps trying to reconnect. As before, it appears only in a paired app
that lets the user change servers, after 10 continuous seconds offline.

## Alternatives considered

Keeping the notice in the list would require leaving the chat to see it
on a phone.

## Consequences

The warning stays visible as either pane scrolls. The thin progress strip
from [0028](0028-quiet-connection-and-status.md) still shows while
connecting or offline, including during short interruptions.

## Open questions

None yet.
