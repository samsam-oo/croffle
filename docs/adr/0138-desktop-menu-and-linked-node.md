# 0138 — Desktop menu and linked node

- Status: proposed
- Disconnect superseded in part by [0440](0440-active-account-links.md)
  (proposed): signing out revokes the active device and its linked node.
- Date: 2026-12-24
- Deciders: project owner
- For server choice and pairing on Windows see the proposed
  [0179](0179-windows-app.md).
- [0212](0212-windows-desktop-and-screen.md) (proposed) amends the
  Windows tray, login startup and screen prerequisites in items 1 and 6.
- User request, 2026-12-24 (summarized from Korean): plan a desktop app that
  stays in the macOS menu bar or Windows tray, brings the node with it as an
  option that can be turned on right there, and connects the device with its
  node.
- Owner go-ahead, 2026-12-24 (summarized from Korean): shown a summary of this
  plan, the owner said to go ahead. Stages 1 and 2 of
  [item 7](#7-delivery) are built on that basis, with **files as the only
  scope** and **no bot selected at first**, the two points the summary had
  left open with a recommendation. The summary also covered:
  - an app that stays in the menu bar or tray, where closing the window hides
    it and quitting stops the node;
  - a node that is off until it is set up at this computer, with a folder and
    bots chosen there, and that cannot be started from another device;
  - one linked node per device, each with its own key, and what stopping,
    removing, revoking, and changing the server do to them;
  - `croffle-node` on its own staying as it is.
- Drafted and not ruled on by the owner one by one: everything else below,
  such as wording, states, storage, routes, checks, and what happens after a
  failure. The status stays `proposed`. Stage 3 was not part of the go-ahead.
- Superseded in part by:
  [0143](0143-nodes-with-everything-on-by-default.md) (accepted; owner
  decisions of the same day):
  - items 2 and 5: a first setup has every scope and all bots preselected
    instead of files only and no bot, and the home folder as its folder
    instead of `croffle-work`; the home folder is no longer refused;
  - items 1 to 3: "This computer" is a panel inside the main window, opened by
    one status button in the app or the one node entry in the icon's menu,
    which no longer starts or stops the node; its entry in Settings is gone;
  - items 6 and 7: the screen, browser, and MCP servers are offered now, and
    stage 3 with its "one at a time" and "off by default" no longer applies.

  The rest stays proposed: consent and start only at this computer, never
  starting by itself, the link between device and node, one node per engine,
  and an independent CLI. The text below, its implementation status included,
  describes the version before 0143.
- Also superseded in part by:
  [0146](0146-desktop-node-uses-the-home-folder-and-the-web-ui.md) (proposed;
  owner direction of the same day), in items 2 and 5: no folder is chosen, the
  node always uses the home folder, and "This computer" is a dialog of the web
  app. Consent stays at this computer, in a confirmation of the operating
  system.
- Also superseded in part by:
  [0149](0149-desktop-node-starts-again-with-the-app.md) (proposed; user
  direction of the same day), in items 1 and 7: a node that was turned on
  starts again when the app is opened, until "Stop node". The app still does
  not start at login.
- Superseded in part, on macOS only, by the proposed
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md): item 5,
  that the node's key is in the system's credential store and in no file. The
  Mac app keeps it in a private file.
- Implementation: see [Implementation status](#implementation-status).
  "Today" in this text means before this change.
- Amends, in part (their texts are not changed):
  - [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6 (one
    window, no other native abilities);
  - [0022](0022-node-onboarding.md) and
    [0071](0071-nodes-in-settings-and-a-floating-screen.md) item 1 (a second
    way to add a node), and 0071 item 8 (closing the window ends every
    viewer);
  - [0042](0042-device-list-details.md) item 1 (revoking a device also
    removes its linked node);
  - [0117](0117-choose-which-bots-may-use-a-node.md) item 1 (no preselected
    bots, in this setup only).

## Context

Today the Tauri app is one window and has no menu bar or tray icon. Making
the same computer a node is a separate job: install `croffle-node`, pair it
in a terminal, approve it in the app, and keep the terminal open. The engine
then lists a device and a node with nothing to say that they are one
computer.

Forces:

- The engine serves the app's page, and over plain HTTP someone on the
  network can change it. That page must not be able to start a program on
  the computer or choose what it shares.
- A node acts as the logged-in user. `files` stays inside one folder;
  `shell` does not ([security notes](../security.md#m3-nodes)). Approvals are
  automatic by default ([0046](0046-automatic-approval-by-default.md)), so
  what is shared at setup matters more than later prompts.
- Existing `croffle-node` setups must keep working as they are.

## Decision

### 1. An app that stays in the menu bar or tray

macOS and Windows only. The icon is there while the app runs.

```text
First time                     Set up and running
-----------------------------  -----------------------------
Open croffle                   Open croffle
-----------------------------  -----------------------------
Node: Off                      Node: Running
Set up node…                   Files in croffle-work · 2 bots
                               Stop node
                               Node settings…
-----------------------------  -----------------------------
Quit croffle                   Quit croffle and stop node
```

- **Closing the window hides it**; the first time, a notice says where the
  app went. Hiding ends any screen viewer or takeover open in that window,
  pinned and large ones too. It does not affect the node on this computer,
  which another device may still be viewing.
- **Quit**, logging out, and shutting down stop the node and end the app.
- **No way to get lost.** Opening the app again shows the running one. If the
  icon cannot be created, closing the window quits as it does today instead
  of hiding.
- The app does not start at login, and the node never starts by itself: after
  every start of the app, a node that was set up is "Stopped".

### 2. Turning the node on

The node is off until someone at this computer turns it on.

| | Clicks |
|---|---|
| First time | Icon → "Set up node…" → choose folder and bots → "Allow and start" |
| Later | Icon → "Start node" (what it shares is shown above it) |

"Set up node…" opens **This computer**, a small window that belongs to the
app, not to the engine's page. It shows the server's address and asks:

- **Folder:** a suggested new `croffle-work` folder, or another one.
- **Access:** "Read and change files in this folder", the only access so far.
  The window says that commands, screen, browser, and MCP servers stay off.
  When stage 3 offers one, it is off by default with a line on what it opens
  up. For commands: "Can reach everything your account can, not only this
  folder."
- **Bots:** "Selected bots" or "All bots, including new ones". Neither is
  preselected.
- A plain warning: bots use this without asking each time unless their
  approvals are set to Manual, and every paired device can use it too.

"Allow and start" is both the consent on this computer and the engine's
approval, given with this device's key for exactly the scopes and bots
shown. There is no terminal, link to copy, or second approval. An app that is
not paired yet is sent to pairing first.

Behind that button the app, signed in as this device, gets a fresh
single-use credential from the engine that is good only for this device's
linked node, and hands it to the bundled node privately. The node exchanges
it for its own key. The credential never appears in a page, the clipboard, or
a command line.

**Where to find it in Settings.** In the desktop app, Settings → Connections →
Nodes starts with "This computer", whose button opens the window above. The
page can only ask for that window and passes nothing to it.

**What stays local.** As today, any paired device can change the node's grant
and bots on the engine ([0117](0117-choose-which-bots-may-use-a-node.md)), and
the AI can request it with an approval
([0104](0104-the-ai-manages-croffle-itself.md)). Neither can set up or start
the node, or widen what was allowed on this computer.

### 3. What the menu says

"Running" appears only when the engine has accepted the node and at least
one scope is usable. The icon marks running and problem states by shape, not
color alone.

| Node | Meaning | Offered |
|---|---|---|
| Off | Not set up on this server | Set up node… |
| Stopped | Set up, not running | Start node |
| Connecting… | No link yet, or lost; retries by itself | Stop node |
| Running / Running, in use | Ready / a task or viewer is active | Stop node |
| Waiting for approval | Connected, but the engine grants nothing | Review access…, Stop node |
| No shared access | What the engine grants is not allowed here | Review access…, Stop node |
| Needs attention | A crash, missing folder, or missing system permission, named | The fix, then Start node |
| Removed | The engine no longer accepts this node | Set up node… |
| Setup not finished | A setup stopped halfway and may have left a node on the engine | Finish setup… |

- **Stop is immediate** and never asks, also during work. It closes the link
  and ends running commands and views. Finished changes stay, and a program
  that detached itself may live on
  ([security notes](../security.md#m3-nodes)).
- **Stop and Quit keep the pairing.** The node is then "Stopped", not "Off",
  and needs no new setup.
- **Retrying.** A node that is running reconnects after a network loss or
  sleep. One that crashed is not restarted until "Start node".
- **Setup that fails halfway** says which step failed and offers "Try again"
  and "Cancel setup". Trying again continues with the node this setup created
  or replaces it; it never leaves a second one or takes over another node.
  Cancelling removes it. If the engine cannot be reached for that, the window
  says what is left to remove.

### 4. Device and node, linked

A device may have **one linked node per engine**. The link is new: the engine
records it when a paired device sets up its own node, from that device's key,
never from a host name or address. An ordinary node, paired with a link from
"Add node" or the CLI, has none and cannot be converted.

They stay two things, each with its own key, connection to the engine, and
entry. They do not talk to each other directly. The link is for finding and
removing them; it gives no rights and does not steer bots. Normal selection
applies, so if this is the only online node a bot may use, work that names no
node goes to it.

**Example.** On an iPhone, Settings → Devices → the Mac's entry shows "Node
on this device: MacBook". That opens it under Nodes, which shows whether it
is online and links back to the device. From the phone the user can use the
node, change its grant, or remove it. Starting it says "Start it from the
croffle menu on that computer." If the phone grants commands that the Mac did
not allow, they stay off: only scopes allowed on **both** sides work, as
today.

| Action | Node | Device |
|---|---|---|
| Stop node, Quit | Stopped; pairing, link, and grant kept | Stays paired |
| Remove node | Deleted with its grant; stops | Stays paired |
| Revoke device | Deleted with it; stops | Deleted |
| Disconnect in the app | Stops; its local key is deleted | Local key deleted |
| Open another server | Stops first; no restart on return | Key kept per server |

- The revoke dialog names the linked node that goes with the device.
- **Disconnect is not a revoke.** Both entries stay on the engine until the old
  device is revoked, and the dialog says so. Pairing again makes a new
  device, which needs a new setup.
- **Another server** has its own link and settings. The node stops before the
  new address is opened, even if that then fails. On Windows, where the
  server is configured and not chosen in the app
  ([0114](0114-choose-the-server-in-the-iphone-and-mac-app.md) item 12), this
  applies when the app starts with another address.

### 5. The bundled node

- The app ships `croffle-node` as a separate program and runs it as its
  child: no system service, listening port, or administrator rights. It stays
  Apache-2.0 and is not linked into the app
  ([0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) item 1).
- It needs one new, opt-in way to run for the app: it reports its state in a
  form the app can read, and exits when told to or when the app disappears,
  also after a crash.
- **Its own state.** The node's key and folder are kept in the system's
  credential store, in an entry apart from the device key, for the exact
  server origin and paired device they were made for, and used for no other.
  The app and the node write neither to a file. The home folder, a folder
  containing it, and known places of keys, settings, and programs are refused.
- **The CLI is independent.** The managed node ignores exported `CROFFLE_*`
  settings. The app never reads, adopts, starts, or stops a node set up by
  hand. Both may run on one computer and then show as two nodes.

### 6. Platform limits

| | macOS | Windows |
|---|---|---|
| App and icon | macOS 12 or later, as today | Server configured as today, not chosen in the app |
| Node | macOS 14 or later; below it the menu says so | Not run on Windows so far |
| Screen | Built in; the user allows it in System Settings | Needs a VNC server; not offered at first |
| AI screen control | Later, with Cua Driver ([0080](0080-ready-to-run-mac-bundle-with-cua-driver.md)) | Not offered |

Linux, iPhone, and Android stay as they are.

### 7. Delivery

Stages 1 and 2 are built together after the owner's go-ahead. Stage 3 starts
only when the owner asks for it.

1. **Resident app.** Icon, hide, quit, and one running app on both systems.
   No node.
   *Done when* the window always comes back, a failed icon never strands the
   app, and hiding ends an open takeover.
2. **Linked node, files only.** The engine's link, "This computer", the
   bundled node, and the entries in Devices and Nodes; macOS first, then
   Windows. *Done when*:
   - a new user goes from the icon to a bot reading and changing a file in
     the chosen folder without a terminal, and later starts it in two clicks;
   - the node starts only on a local click: not by itself after a restart,
     nor from the engine's page, another device, or the AI. Once it runs,
     they can use it within its access;
   - a grant wider than the local choice has no effect;
   - a setup that is interrupted and tried again ends with one linked node;
   - every row of both tables above is shown correctly, and no node process
     is left after Quit or a killed app;
   - an existing CLI node on the same computer is untouched.
3. **More access, one at a time.** Commands, then the screen on macOS, then the
   rest. *Done when* each is off by default, explained in the window, and can
   be withdrawn there at once.

Every stage gets the [first-view review](../quality.md#first-view-review) and a
run on a real Mac and a real Windows computer.

## Implementation status

As of 2026-12-24, in the code for stages 1 and 2, with a Mac build signed ad
hoc. Neither stage is verified against its *Done when* yet: that needs a run on
both systems and the first-view review.

- **Engine:** the link, its routes, and migration `0077`.
- **App:** icon and menu, hiding and quitting, one running app, the window
  "This computer", and the bundled node, on macOS and Windows only.
- **Node:** `croffle-node managed`, only for the app, which offers `files` and
  nothing else, whatever the engine grants.
- **Web:** "This computer" in Settings, the link in Devices and Nodes, and the
  dialogs for revoking, removing, and disconnecting.
- **Packaging:** only a build with `tauri.node.conf.json` contains the node
  ([README](../../README.md#native-app-shell-largely-unverified)).
- **Not implemented:** stage 3, signing with a developer identity,
  notarization, and published builds.

Routes, the private protocol, and limits are in the
[security notes](../security.md#node-in-the-desktop-app).

## Alternatives considered

- **A system service or start at login.** Not chosen: the computer would be
  reachable when nobody turned it on.
- **Starting the node from the web page or a phone.** Not chosen: a changed
  page or stolen device key could then open the computer.
- **One identity for device and node.** Not chosen: removing the node would
  sign the app out, and one key would carry both kinds of rights.
- **Matching device and node by host name or address.** Not chosen: neither is
  unique or proof.
- **Adopting an existing CLI node.** Not chosen: its folder, scopes, and
  lifetime belong to whoever set it up.
- **Node code inside the app process.** Not chosen: a node crash would take
  the app down, and a separate program keeps today's split between the two
  without a new licence review.

## Consequences

- Sharing a folder with the bots takes one window instead of a terminal, and
  the computer shows when it is in use.
- More people will run a node on their personal computer. The local choice
  and Stop limit that; they are no sandbox. A compromised engine can use
  whatever is allowed while the node runs.
- A hidden app stays connected and keeps showing live notifications.
- Revoking a device now removes two entries, which cannot be undone.
- The engine, node, app, and web page all change, and an older engine cannot
  offer the setup. The app has to say so instead of falling back to an
  unlinked node.
- The app package grows and must carry the node's licence notices. Without
  signing, which is not set up for published builds, macOS and Windows may
  warn about or block a downloaded app.

## Open questions

- Whether the drafted details are accepted, and whether and when stage 3 is
  wanted.
- Which program name macOS shows when the bundled node needs a folder or
  screen permission; to be tried on a real Mac.
- Who signs and publishes the desktop builds.
- Separately from this plan: whether Windows should get the setup screen for
  choosing the server, left open by
  [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md). Neither the
  tray nor the linked node needs it.
