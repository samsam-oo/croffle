# 0149 — The desktop node starts again with the app

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- [0212](0212-windows-desktop-and-screen.md) (proposed) supersedes
  item 4 only for starting the Windows app at login by explicit choice.
  The node still follows its own remembered on or off state.
- User direction, 2026-12-24 (summarized from Korean):
  - once the node was turned on, it starts by itself when the app is opened;
  - once it was turned off, it stays off, however often the app is closed and
    opened, until it is turned on again.

  Shortly before, the user had asked for the explanations of the single
  permissions to go from the node's dialog.
- Drafted for this change and not approved individually: everything else
  below, namely what counts as turning on and off, no question at an automatic
  start, one attempt per start of the app, nodes set up before this, where the
  choice is kept, and the sentence in the confirmation.
- Implementation: see [Implementation status](#implementation-status).
- Supersedes, in part (their texts are not changed beyond a note):
  - [0138](0138-desktop-menu-and-linked-node.md) item 1, only that the node
    never starts by itself and is "Stopped" after every start of the app, with
    the same condition in item 7. That the app does not start at login stands;
  - [0146](0146-desktop-node-uses-the-home-folder-and-the-web-ui.md) item 3,
    only that every start needs the confirmation of the operating system. An
    automatic start repeats what was confirmed before and asks nothing;
  - [0143](0143-nodes-with-everything-on-by-default.md) item 1, only that the
    panel names what a permission needs.
- Amended in part by:
  [0153](0153-set-up-the-screen-with-the-node-on-a-mac.md) (proposed), only
  that the dialog says nothing about what a single permission needs: for Screen
  on a Mac it shows it again.
- Unchanged: which starts the page may propose and who confirms them, the home
  folder and its review, scopes and bots, and `croffle-node` on its own.

## Context

After every start of the app the node was stopped, and starting it took two
clicks and a confirmation. Whoever wants the bots to use this computer had to
do that every day, or found out from a bot that the node was offline.

Forces:

- The engine's page can be changed by someone on the network. It must not be
  able to turn on an automatic start by itself.
- Who turned the node off has to be able to rely on it, also when the server
  was out of reach at that moment.

## Decision

### 1. The last choice counts (user direction)

| Last done at this computer | When the app is opened again |
|---|---|
| "Start node", "Allow and start", or "Allow and restart", confirmed, and the node was launched | The node starts |
| "Stop node" | The node stays off, every time, until one of the above |

Only these change the choice (drafted). Quitting, logging out, shutting down,
a crash of the app or the node, losing the network, and a failed start do not.
"Disconnect" deletes the choice together with the node's key. If the choice
cannot be stored at a start, the node is ended again and the dialog shows an
error, so that a running node is always one that is remembered.

### 2. What an automatic start may do (drafted)

- **Nothing new.** It starts the node that is stored for this server and this
  device key, with the permissions allowed at this computer. It sets nothing
  up, changes no grant, and does not take the place of a review.
- **The checks of any start apply.** It does not start when the engine no
  longer has the node or has another one for this device, or when the home
  folder cannot be used or is not the one that was agreed to.
- **No question.** The confirmation that turned the node on says that it will
  start with the app until "Stop node". The automatic start does not ask again.
- **Once, when the app starts**, for the server that the app opens then, as soon
  as its page is there. "Try again" for that same server still counts. A page
  reload, showing the window, pairing, a first setup of the server, and opening
  another server start nothing. Each server has a choice of its own.
- **No second attempt.** If the node cannot be started, for example because the
  server is out of reach, it is not tried again in this run and no dialog
  opens; the icon and the status dot show the state. The choice is kept, and
  "Start node" works as before.

### 3. Turning it off (drafted)

"Stop node" ends the node at once, also one that is just starting, needs no
server, and is then remembered. If that cannot be stored, the node is stopped
all the same, and the dialog shows an error, because the node could start again
next time.

### 4. No new setting, no start at login (drafted)

- There is no switch for this and no text about it in the dialog.
- The app is not opened at login. Nothing runs before someone opens it.
- The choice is part of what the app stores about its linked node, one record
  per server, wherever that is kept. The page cannot read it, and can change it
  only by asking to start, which needs the confirmation, or by stopping.
- A node set up before this stays off until it is started once more.

## Alternatives considered

- **A checkbox "Start with the app".** Not chosen: the user described one
  switch, on or off.
- **Open the app at login.** Not chosen: it was not asked for, and the computer
  would be reachable without anyone opening the app.
- **Ask at every automatic start.** Not chosen: then it would not be automatic.
- **Start nodes that were set up before.** Not chosen: whoever set them up was
  told that they never start by themselves.

## Consequences

- Opening the app is enough for the bots to use this computer again.
- **Opening the app can now share the computer without a question.** Whoever
  does not want that chooses "Stop node" before quitting; "Quit croffle" alone
  does not turn it off.
- Which bots may use the node, and which of the permissions allowed here are
  granted, may have been changed on the server by another paired device in the
  meantime. The automatic start does not show that.
- A changed page can still stop the node, and thereby also turn off the
  automatic start. It cannot turn it on without the confirmation.

## Implementation status

As of 2026-12-24 this is being put into the code of the desktop app. The
engine, its routes, the web page, and `croffle-node` need no change. This
record does not say that a check has passed, and nothing of it has been
verified on real macOS or Windows. Details are in the
[security notes](../security.md#node-in-the-desktop-app).

## Open questions

- Whether the drafted details are accepted, among them a single attempt when
  the server is out of reach at the start of the app.
