# 0146 — The desktop node uses the home folder, in croffle's own UI

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- Superseded in part by [0233](0233-node-home-and-bot-import.md)
  (proposed): standalone nodes also use only the home folder. Bot import
  may read recognized files in three hidden installations on either node.
- Owner direction, 2026-12-24 (summarized from Korean), after seeing the Node
  panel of the desktop app:
  - its node has no setting for a working folder at all;
  - its screen has to match the existing design system.

  The owner also asked whether the web app could show that screen and talk to
  the app. That was a question, not a decision.
- Drafted, not agreed individually: everything else, above all the dialog in
  the web app (item 2), the commands between page and app and the confirmation
  of the operating system (item 3), the review of existing nodes (item 4), and
  the list of bots (item 5).
- Implementation: see [Implementation status](#implementation-status). That
  something is built does not make it an accepted decision.
- Supersedes, in part (their texts are not changed beyond a note):
  - [0143](0143-nodes-with-everything-on-by-default.md) item 2: the home
    folder as a default that can be changed, "Change…", "Use home folder", and
    keeping a folder chosen earlier; and in item 3 the drafted rule that the
    panel belongs to the app and not to the engine's page;
  - [0138](0138-desktop-menu-and-linked-node.md) items 2 and 5: choosing a
    folder, and consent in a window of the app's own;
  - [0145](0145-one-all-checkbox-for-bot-access.md), only that the Node panel
    of the desktop app keeps its own choice of bots.
- Amends, in part: [0018](0018-m4-app-client-shell-and-device-credentials.md)
  item 6 (what the engine's page may ask of the app).
- Superseded in part by:
  [0149](0149-desktop-node-starts-again-with-the-app.md) (proposed; user
  direction of the same day), in item 3 only: a node that was turned on starts
  again when the app is opened, without a new confirmation, until "Stop node".
- Superseded in part by [0165](0165-people-and-node-controls.md) (proposed),
  item 3 only: the desktop app draws the confirmation in a separate local
  window instead of using an operating system alert.
- Amended in part by:
  [0153](0153-set-up-the-screen-with-the-node-on-a-mac.md) (proposed), items 2
  and 3: on a Mac the dialog also shows what the screen still needs from macOS,
  and the page learns that state.
- Unchanged: the other decisions of 0143, which are everything on for a new
  node, one screen for setup and use, one status button, and one entry in the
  icon's menu; what file actions leave out in the home folder; and
  `croffle-node` on its own, where `CROFFLE_NODE_ROOT` still names the folder.

## Context

The Node panel showed a folder with "Use home folder" and "Change…". A
computer set up earlier still showed its old `croffle-work` folder. The owner
does not want this choice: the node is for the user's computer, not for one
folder of it.

The panel was a second page, kept in the app and laid over the engine's page.
It repeated colors, buttons, and checkboxes in styles of its own, and looked
unlike Settings, where the same access is edited for every other node.

Forces:

- The engine's page can be changed by someone on the network over plain HTTP,
  or by a compromised engine. Moved into that page, the dialog can no longer
  be what proves that the user agreed.
- Someone who chose a small folder has not agreed to share the home folder.

## Decision

### 1. No folder setting (owner direction)

The node of the Mac and Windows app always uses the home folder of the
signed-in user. The app shows no folder, offers no way to choose one, and
takes none from the page.

### 2. One dialog, in croffle's own UI

The screen looks and works like Settings → Connections → Nodes (owner
direction). To get there without a second copy of the design (drafted), the
status button and the entry in the icon's menu open a dialog of the web app,
with the same components, tokens, and access controls. The separate page in the
app and its styles are gone.

### 3. The system asks before the node starts (drafted)

- **The dialog proposes, the system confirms.** Starting, restarting, changing
  access, and cancelling an unfinished setup each open a confirmation of the
  operating system, made by the app. It names the server, the permissions, the
  bots, and what that means for the account and the home folder. The app writes
  it from what it checked itself, never from text of the page. Names of bots
  come from the engine, so they are cleaned, shortened, and quoted.
- **No is the default.** Closing or dismissing it changes nothing and is not
  shown as an error. Only one is open at a time, others are not queued, and an
  answer does not hold for another server or device key.
- **Stopping needs no confirmation**, and works without the engine. If the page
  cannot load, "Quit croffle" stops the node.
- **What the page learns.** The state, permissions, and bots of this node,
  whether the home folder can be used, and whether a review is needed. Not the
  path, nor any key.

### 4. The home folder (drafted)

- **A list, not a sandbox.** File actions still leave out hidden files and
  known places of keys, settings, and programs
  ([0143](0143-nodes-with-everything-on-by-default.md) item 2). Shell, Screen,
  and programs started through MCP are not limited to the folder.
- **If it cannot be used**, for example because it is missing, a system
  folder, or a network share on Windows, the node does not start. The dialog
  says so and offers to try again. No other folder takes its place. Stopping,
  closing, and cancelling a setup still work.
- **A node set up with another folder is reviewed once.** The same holds if the
  record does not say that its folder was the home folder, or if the home
  folder has changed since. Such a node cannot simply be started: the dialog
  says that access moves to the home folder, and only "Allow and start" with
  the confirmation of item 3 does that. The old folder is not used again, and
  its files stay where they are. Its permissions and bots are kept. A
  permission that the engine had denied or withdrawn is not silently turned on
  again.

### 5. Bots are chosen as in Settings (drafted)

The dialog has the "All" checkbox of
[0145](0145-one-all-checkbox-for-bot-access.md) above one checkbox per bot.
"All" includes bots created later, ticking every bot does not, and clearing one
bot while "All" is ticked keeps the other current ones, up to 128.

## Alternatives considered

- **Keep the folder choice behind "Change…"**, as in 0143: replaced by the
  owner.
- **Restyle the separate page to look like Settings.** Not chosen in this
  draft: two copies of one design drift apart.
- **Let the dialog in the page start the node by itself.** Not chosen: a
  changed page could then open the computer without anyone there.
- **Move existing nodes to the home folder without asking**, or keep their old
  folder. Not chosen: the first widens access that nobody agreed to, the second
  keeps a setting that no longer exists.

## Consequences

- There is nothing to decide about folders, and one place to change how access
  looks.
- **Files can no longer be limited to a smaller folder in the desktop app.**
  Whoever needs that runs `croffle-node` by hand, or leaves Files off. Files is
  no limit while Shell is on.
- Starting takes one more click, in a dialog of the system.
- **The confirmation is now the boundary.** A changed page can show a false
  dialog, ask for the confirmation again and again, and stop the node. It
  cannot start it or widen its access unless someone at the computer agrees.
- Whoever chose a folder before has to agree once more before the node runs.
- The app no longer needs a second page in its window.

## Implementation status

As of 2026-12-24 this is being put into the code of the app and the web page.
The engine, its routes, and `croffle-node` need no change. This record does not
say that a check has passed, and nothing of it has been verified on real macOS
or Windows. Commands and checks are in the
[security notes](../security.md#node-in-the-desktop-app).

## Open questions

- Whether this ADR is accepted, with its drafted details, among them the dialog
  in the web app instead of a page of the app's own, and a confirmation at
  every start and not only when access changes.
