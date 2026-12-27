# 0143 — Nodes with everything on by default, and one Node panel in the app

- Status: accepted
- Date: 2026-12-24
- Deciders: project owner
- [0212](0212-windows-desktop-and-screen.md) (proposed) amends the
  Windows VNC prerequisite and tray actions, not the defaults for a
  new node or the need for local review.
- Owner decisions, 2026-12-24 (summarized from Korean):
  - everything is on by default: all permissions of a node, Shell, Files,
    Screen, Browser, and MCP, and all bots. Whoever does not want something
    turns it off. The owner asked for this to be recorded as a decision;
  - the home folder is the default folder of the node in the desktop app,
    without having to choose one;
  - setting up and using that node happens on one screen inside the app's
    window, and one button in one place both shows the node's status and
    opens that screen.
- Accepted are exactly these points, [items 1 to 3](#decision). The details
  marked as drafted were not ruled on by the owner one by one. Neither the
  rest of [0138](0138-desktop-menu-and-linked-node.md) nor any other proposed
  ADR is accepted by this one.
- Implementation: accepted does not mean implemented or tested. See
  [Implementation status](#implementation-status).
- Supersedes, in part (their texts are not changed beyond a note):
  - [0138](0138-desktop-menu-and-linked-node.md): files as the only access
    and no bot selected at first; the suggested `croffle-work` folder and the
    refusal of the home folder; the separate window "This computer" and its
    entry in Settings; the actions in the icon's menu; and stage 3, which was
    to add access one at a time, each off by default;
  - [0071](0071-nodes-in-settings-and-a-floating-screen.md) item 1,
    [0079](0079-browser-for-bots-on-a-node.md), and
    [0099](0099-mcp-servers-called-from-a-node.md) item 2, only that Browser
    and MCP are not preselected when a node is approved.
- Amends, in part: [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
  item 4 and [0102](0102-stdio-commands-entered-in-the-app.md) (what the
  approval preselects), [0117](0117-choose-which-bots-may-use-a-node.md)
  (every bot is the decided default for a new node), and
  [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6 (a page of
  the app's own over the engine's page).
- Superseded in part by:
  [0146](0146-desktop-node-uses-the-home-folder-and-the-web-ui.md) (proposed;
  owner direction of the same day for no folder setting and a matching design,
  the rest drafted):
  - item 2: the home folder is the only folder of the desktop app's node, not
    a default. "Change…" and "Use home folder" are gone, and a node set up
    with another folder is reviewed once. What file actions leave out stays;
  - item 3: the panel is a dialog of the web app in the engine's page. The
    drafted rule that it belongs to the app instead is replaced by a
    confirmation of the operating system.

  Everything on by default, one screen, one status button, and one entry in
  the icon's menu stay. The text below, its implementation status included,
  describes the version before 0146.
- Also superseded in part by:
  [0149](0149-desktop-node-starts-again-with-the-app.md) (proposed), in item 1
  only: the desktop app's node dialog no longer names what a permission needs.
- Unchanged: approvals per bot
  ([0053](0053-approval-settings-per-bot.md)), what the operating system asks
  for, the link between device and node, and `croffle-node` on its own.

## Context

The desktop app's node could share the files of one folder, which had to be
chosen first, with bots that had to be ticked first. Commands, the screen, a
browser, and MCP servers were left out. The setup opened in a window of its
own, while the same node also had an entry in Settings and several actions in
the menu of the icon. Approving any other node left Browser and MCP off.

The owner found this the wrong way round: someone who adds their computer
wants the bots to use it.

Forces:

- With Shell a bot can do whatever the user's account can. A default that
  includes it has to be plain to see before anyone agrees to it.
- The home folder holds keys, app data, and programs beside the user's own
  documents.
- The engine's page can be changed by someone on the network over plain HTTP.
  It must not be able to start the node, widen its access, or learn its folder.
- Nobody has agreed to more access for a node that is already set up.

## Decision

### 1. Everything on, for a new node (owner decision)

| Where | Preselected |
|---|---|
| First setup in the Mac or Windows app | Shell, Files, Screen, Browser, MCP; all bots, new ones included; the home folder |
| "Review" of a node that waits for approval, in Settings → Connections → Nodes | The same five scopes; all bots, new ones included |

- **It is a preselection, not a silent grant.** Nothing is allowed before
  "Allow and start" or "Approve node". Until then everything can be cleared,
  and later changed with "Change access…" in the app or "Edit access" in
  Settings.
- **Existing nodes gain nothing** (drafted). An update, a restart, "Start
  node", and opening an edit form keep the stored scopes, bots, and folder. A
  desktop node set up before this has Files only until someone changes it at
  that computer. A list of bots kept while a node's scopes were withdrawn is
  shown again, not replaced by all bots. Setting up again after the node was
  removed starts from the scopes and folder used before, and asks for the bots.
- **Offered is not granted.** A scope works only if the node offers it, the
  engine grants it, and the computer has what it needs. The approval in
  Settings preselects all five also for a `croffle-node` set up by hand; one
  that its node does not offer stays without effect. What that node offers is
  still up to `CROFFLE_NODE_SCOPES`, whose default does not change: `shell`,
  `files`, `mcp`, on macOS also `screen`, never `browser`. In the desktop app
  one button sets both sides.
- **The local choice stays a limit** (drafted). Another device or the engine
  can grant a desktop node more scopes, but none takes effect beyond those
  allowed at that computer. Its bots are not limited there: another device can
  change them.
- **On is not the same as usable.** Permissions of the system are not
  bypassed, and nothing is installed. Browser does nothing until its programs
  are set up, and does not work on Windows; the screen on Windows needs a VNC
  server. The panel names
  [what a scope needs](../security.md#node-in-the-desktop-app), but does not
  always detect whether it is there, for example for Browser. A scope without
  it does not keep the others from working.

### 2. The home folder is the default (owner decision)

A first setup shows the home folder as chosen. "Change…" picks another one,
"Use home folder" goes back. No folder is created or suggested.

The rest is drafted:

- **File actions in the home folder leave some of it out.** Refused, for
  reading and writing alike: hidden files and folders at any depth, `Library`,
  `AppData`, and `Applications`, apps, and further known places of keys,
  settings, and programs, also when a link leads there. The node checks each
  action where the file really is. The full list is in the
  [security notes](../security.md#node-in-the-desktop-app).
- **This limits Files alone.** Shell starts in that folder but reaches
  everything the user can, the excluded places too. So do programs that MCP
  starts, and input to the screen.
- **A chosen folder stays as it is.** A setup with another folder keeps it. If
  it is missing, moved, or reached through a link, the node does not start and
  says so; it never falls back to the home folder. Changing the folder needs a
  new "Allow and start".
- A home folder that cannot be used, such as one that is a system folder or a
  network share on Windows, is not offered; a folder has to be chosen then.

### 3. One panel, one status button (owner decision)

- **One screen.** Setup, access, start, and stop are on one panel inside the
  main window, without steps and without a second window. It lies over the
  engine's page, which stays loaded with its drafts, and closes with "×" or
  Escape. The node goes on as it was.
- **One button in the app.** The row at the foot of the chat list has a
  button such as "Node: Running", which opens the panel. The entry "This
  computer" in Settings is gone.
- **One entry in the icon's menu.** Between "Open croffle" and "Quit croffle"
  is the same status, which opens the app with the panel. Starting and
  stopping are in the panel only.

The rest is drafted:

- **The panel belongs to the app, not to the engine's page.** That page can
  ask for it, but cannot read it, fill it in, or close it. It learns the
  state in one word, such as `ready`, and no folder, bot, or scope. Browsers
  and other systems show no such button.
- **What the panel warns about** follows the choices, for example that all
  bots and paired devices can act as the user without asking each time, and
  that the folder does not limit Shell, Screen, or MCP.

## Alternatives considered

- **Files only, no bot selected, more access later**, as in 0138: replaced by
  the owner.
- **A folder of its own as the default**, as in 0138: replaced by the owner.
- **No folder at all.** Not chosen: file actions and commands need a place to
  start from, and the home folder needs no decision from the user.
- **A setup in steps.** Considered and dropped when the owner asked for one
  screen.
- **The home folder without exclusions.** Not chosen: Files alone would then
  hand over keys and could replace programs.
- **Turning everything on for existing nodes.** Not chosen: nobody agreed to
  it at those computers.
- **Offering every scope from `croffle-node` by default.** Not part of this
  decision: it is set up by its operator and may run where a browser or screen
  is not wanted.

## Consequences

- Setting up a node is one click when the defaults are fine.
- **The default is full access.** Shell lets every allowed bot, every paired
  device, and a compromised engine do anything the user's account can, without
  asking each time unless a bot's approvals are set to Manual. That includes
  what untrusted text in a chat, page, or channel talks a bot into. See the
  [security notes](../security.md#node-in-the-desktop-app).
- With all bots allowed, a bot made for a public channel can use the computer
  as well, unless someone chooses the bots.
- With Files alone, bots can read and replace ordinary documents in the home
  folder. The exclusions are a list, not proof that nothing private is left.
- Permission prompts of the system can appear at the first use rather than
  during the setup.
- The app needs an interface of Tauri marked as unstable for a second page in
  its window, so an update of Tauri may need changes there.

## Implementation status

As of 2026-12-24 this is in the code of the app, its panel, the bundled node,
and the web page; the engine needed no change. This record does not say that
a check has passed. An earlier Mac build with Files only predates this
version, which has not been verified on real macOS or Windows.

The status button at the foot of the chat list shows only a colored dot,
green while the node runs, as the owner asked on 2026-12-24. The words, such as
"Node: Running", are its tooltip and its name for screen readers.

## Open questions

- Whether the drafted details above are accepted.
- Whether Browser on a desktop node should come with what it needs, instead of
  relying on programs installed by the user.
- Whether bots that answer in public channels should be left out of "All
  bots".
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed) for what 0138
  leaves open: signing, publishing, and runs on real computers.
