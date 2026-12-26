# 0177 — Apply desktop node access without turning it on

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (details pending)
- Amends [0171](0171-this-computer-in-nodes-settings.md) item 1 for edits
  under This computer and [0117](0117-choose-which-bots-may-use-a-node.md)
  item 3 for conditional grant updates.

## Context

Changing which bots may use a computer used to mean starting the node or
restarting it, interrupting work. Even saving a smaller grant could turn a
stopped computer back on for future runs of the app. The server and the
computer can also have different permissions, and another device can edit
the grant during the [local review](0165-people-and-node-controls.md).

## Decision

1. On a configured computer, review **Apply changes** in the desktop app.
   Leave the [remembered choice](0149-desktop-node-starts-again-with-the-app.md)
   alone. Never launch a stopped node. Setup, replacement of a missing node
   and [home folder review](0146-desktop-node-uses-the-home-folder-and-the-web-ui.md)
   still ask explicitly to start or restart.
2. Show the permissions allowed both locally and on the server. If those
   selections do not change, keep both original sets. Changing bots alone
   needs neither a new process nor a new connection. Otherwise set both
   permission sets to the selection. Warn before restarting a running node
   to change its local permissions. Changing only server permissions may
   reconnect it but does not replace the process.
3. For every such edit, have the engine compare the expected scopes and
   bots with the current grant as part of the write. Reject a mismatch
   rather than overwrite another device's change. Compare a pending or
   withdrawn grant as zero scopes and no bots, even when the server keeps
   a previous bot selection hidden after withdrawal.

## Alternatives considered

Always restarting wastes work. Updating only the server for every edit
cannot change the permissions the local process was launched with. Reading
the grant again before writing still leaves time for a competing edit.

## Consequences

This requires both a rebuilt app and an updated engine and web page.
Older apps keep the explicit start or restart action. An engine that rejects
the conditional write gets no unconditional retry. Removing a bot prevents
further access under the usual grant checks; it cannot undo work already done.

## Open questions

None yet.
