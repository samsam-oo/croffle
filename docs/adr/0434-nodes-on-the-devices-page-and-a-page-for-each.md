# 0434 — Nodes on the Devices page, a page for each node, and its update

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner
- Owner directions, 2027-01-01 (summarized from Korean), with confirmed drafts:
  - No lone button that leads from Devices to the nodes. Devices shows them
    itself, and adding one is the last row of each list. The same goes for
    pairing another device (draft F, option A).
  - Better settings for a node: one page instead of a row that unfolds and two
    dialogs. Permissions are explained switches that count once saved.
  - A button that updates a node, in the list of nodes and on its page, while
    there is a newer version (draft C, option A).
- Drafted details, not individually owner-approved: what the drafts do not show,
  listed under "Left open by the drafts".
- Amends [0071](0071-nodes-in-settings-and-a-floating-screen.md) and
  [0171](0171-this-computer-in-nodes-settings.md) (the list, details and access of
  a node), [0072](0072-node-names.md) (where it is renamed),
  [0430](0430-settings-pages-drawers-and-asking-back.md) (nodes were left out) and
  [0420](0420-node-updates.md) (its screens, and who is told of a release).

## Context

A node was listed twice, unfolded in Devices and in Nodes, and managed in two
dialogs. "Nodes", "Add node" and "Pair another device" stood alone beside the
lists they belong to. The engine could update a node since 0420, without a
screen for it.

## Decision

1. **Devices** has two lists: the devices, and below them all nodes. "Pair another
   device" and "Add node" are their last rows. Nodes stays in the list of Settings
   and shows the nodes alone, with those that wait for approval apart.
2. **A node is one page** over the list it is opened from: name and state, update,
   what bots may do, which bots, its computer, and taking access away. There is no
   second dialog, and no unfolding.
3. **Saving.** Permissions and bots are kept together and saved with one button that
   appears once something changed. A node that waits shows "Approve node" there, with
   everything allowed as before. Leaving with unsaved changes asks. A grant changed
   on another device drops what was chosen here.
4. **Taking away.** "Withdraw all permissions" and "Revoke" act on a second press
   ([0408](0408-dangerous-buttons-ask-in-place-and-other-web-fixes.md)).
5. **Addresses.** `/settings/nodes/<ID>` stays. `/settings/nodes/<ID>/scopes` opens
   the same page, and `/settings/devices/<ID>` of a node opens it over Devices. No new
   address.
6. **The desktop app's own node** keeps its controls under "This computer" on Nodes.
   Its page leads there for permissions and bots, since the app asks its user.
7. **Update** is a row below the node in the list of Nodes and a card on its page:
   new version, a bot is using it (the second press stops what runs), updating,
   done, failed with what still runs, and for a node started by hand the command to
   copy. It starts on a press only and is never sent again by itself. "Done" shows
   only where the update was seen to run.
8. **The engine** looks up the newest release for every connected node that tells its
   version. Before, it did so only for one it could update, and the command for the
   others could never be offered.

### Left open by the drafts

- Devices shows no update row, as drawn. The page of the node has it there too.
- On a wide window the name is in the title alone.
- "Rename" puts the field in place of the name.
- Which bots may use it is a page of its own with the checkboxes of before.
- A node run by a desktop app offers no update, since it updates with the app. An
  ordinary member sees none, since the engine refuses it.
- After a lost result the page says that the end is not known, not that the old
  version still runs.
- The text for a node started by hand adds where to run the command.

## Alternatives considered

- F, option B, tabs for devices and nodes, and option C, two rows at the top: drafted
  for the owner, who chose the lists.
- C, option B, the button on the page alone: not chosen.
- Working out the newest version from another node's status: wrong where the only
  node was started by hand.

## Consequences

- No database, protocol or node change. An older engine shows no update.
- Updating needs the node files of a release
  ([0420](0420-node-updates.md)); until one has them, the button does not show.
- Not tried with a real update, the native apps, real phones, or a screen reader.

## Open questions

- Whether Devices should show that a node has an update.
