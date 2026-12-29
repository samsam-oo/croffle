# 0153 — Set up the screen together with the node on a Mac

- Status: proposed
- Amended in part by [0231](0231-mac-screen-permission-checks.md) (proposed): items 2–4, silent rechecks and Cua Driver capture status.
- Amended in part by [0280](0280-cua-driver-inside-the-desktop-app.md)
  (proposed): the desktop app includes Cua Driver, which uses croffle's own
  permissions, with two more states. This answers the open question below. What
  items 1–4 say about `CuaDriver.app` stays for builds without it.
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24 (summarized from Korean), after a bot could list
  the open windows but not take a picture of the screen: fix that, and guide
  the user through screen capture and Computer Use when the node is first set
  up.
- Drafted for this change and not approved individually: everything else below,
  namely the section in the existing dialog, its rows and wording, when it
  checks, the confirmations, what the page may ask of the app, the driver's
  states, Cua's own page for getting the driver, what a failed picture tells
  the bot, and the size limits of pictures.
- Implementation: see [Implementation status](#implementation-status).
- Amends, in part (their texts are not changed beyond a note):
  - [0051](0051-built-in-screen-on-macos-nodes.md) item 9: in the desktop app
    the user can allow both permissions before the first use. That nothing is
    asked by itself, and the check at every use, stand;
  - [0058](0058-ai-screen-observation-through-cua-driver.md), only what a failed
    picture answers and how large one may be;
  - [0146](0146-desktop-node-uses-the-home-folder-and-the-web-ui.md) items 2
    and 3: one more section in the dialog, and the page also learns whether
    macOS allows the screen and what state Cua Driver is in;
  - [0149](0149-desktop-node-starts-again-with-the-app.md), only that the
    dialog says nothing about what a single permission needs. For Screen on a
    Mac it does again, as a state with a button instead of an explanation.
- Unchanged: everything on by default
  ([0143](0143-nodes-with-everything-on-by-default.md)), when the node starts,
  scopes and bots, approvals, Windows, and `croffle-node` on its own.

## Context

"Screen" is one permission in croffle, but on a Mac it stands for three things
that macOS allows separately:

| What | Who needs what |
|---|---|
| Watching the screen live | croffle: Screen Recording |
| Taking over with mouse and keyboard | croffle: Accessibility |
| Bots seeing and controlling the screen (Computer Use) | Cua Driver, an app of its own: Screen Recording and Accessibility |

The dialog showed none of this. Allowing croffle does nothing for Cua Driver,
and the other way round. Listing windows can also work where a picture fails:
when a permission is missing, when macOS does not yet let the driver capture
the screen directly, when the display is off, when the driver cannot hand the
picture over, or when it is too old to limit the size of a desktop picture. The
bot got no clear reason and could only guess. Which of these it was in the
reported case is not established.

Forces:

- Only the user can allow this, in System Settings. An app can ask and open the
  right place.
- The dialog belongs to the engine's page, which someone on the network can
  change (0146). It must not be able to open programs or addresses, or bring up
  requests of macOS, without the user.
- Cua Driver does not come with the desktop app.

## Decision

### 1. A section in the existing dialog

While Screen is selected, "Node on this computer" shows "Screen on this Mac"
below the permissions: at the first setup, under "Change access", and in a
review. There is no wizard and no second dialog. It has three rows, "Live
view", "Take over", and "Computer Use", each with its own state and at most one
button. A node that is set up shows one line with "Set up screen", and only
while something needs the user.

**Nothing waits for it.** The node can be started with any row unfinished. The
other permissions work without it, and each row without the others.

### 2. Checking asks for nothing

The section checks when it appears and when the user comes back to the window,
not on a timer. A check shows no dialog, takes no picture, and starts no
driver. It reports only what is known:

| Cua Driver | Meaning | Button |
|---|---|---|
| Not installed | No `/Applications/CuaDriver.app` | "Get Cua Driver" |
| Not verified | Modified, a link, or not signed by Cua AI | "Get Cua Driver" |
| Too old | Signed by Cua AI, but older than 0.78.0 | "Update Cua Driver" |
| Installed | Verified; whether macOS allows it is not known, as when it is not running | "Check access" |
| Off | The running driver says that a permission is missing | "Allow" |
| Ready | The running driver says that both are on and that a test picture worked | none |
| Your own driver | `CROFFLE_CUA_DRIVER` is set; croffle neither runs nor examines it here | none |
| Could not be checked | No answer in time | "Check again" |

"Installed" is not shown as an error, and never as "Ready".

### 3. The user starts every step

- **croffle's own permissions.** "Allow" first asks in a dialog of the app that
  says what the permission opens up. Then macOS is asked, and System Settings
  opens at the right place.
- **Cua Driver's permissions.** After a confirmation of its own, the app has
  the verified `/Applications/CuaDriver.app` start its own guide to both
  switches. The driver takes one test picture then, which croffle does not
  get, and stays open in the background. A driver that is missing, not
  verified, too old, or the user's own is not started.
- **Getting or updating it** opens Cua's own
  [installation page](https://cua.ai/docs/cua-driver/quickstart) in the
  browser. croffle downloads and installs nothing and runs no script.
- **What the page can ask for** is one of five fixed words. It passes no
  address, path, or program, and the app writes the confirmations.

croffle turns no permission on or off and keeps no note of one. macOS is the
only record.

### 4. After a change

- Coming back to the window checks again. "Allow" can be used again after a no.
- If croffle still shows Screen Recording as off after it was allowed, quit and
  reopen croffle: macOS can apply it only then.
- After Cua Driver was installed or updated, a running node has to be
  restarted, since it looks for the driver only when it starts. After its
  permissions were allowed, it does not.

### 5. A failed picture says what to do

- For the causes named above, the bot gets a fixed text of croffle with the
  next step. For any other failed desktop picture it gets the driver's error
  code and the advice to check Screen Recording for CuaDriver.
- If the picture that a click, a pointer move, or a scroll relies on fails, the
  input is not sent, and the answer says so. Nothing is tried again by itself.
- With a driver before 0.78.0 that cannot limit a desktop picture, desktop
  pictures and pointer inputs answer that it has to be updated. The node does
  not ask for an unlimited picture instead. Windows can still work.
- A picture may have at most 8000 pixels on an edge and 2,458,624 (1568 × 1568)
  in all, one of the desktop at most 1280 on its long edge, besides the 4 MiB
  of 0058.
- The chat still shows only "Couldn't check the screen", and nothing more of
  the driver's text is stored than before.

### 6. Older apps

A Mac app from before this has no such check. The dialog then shows the same
steps in writing, without states or buttons. Windows shows none of this.

## Alternatives considered

- **A wizard before the first start.** Not chosen: Shell and Files need none of
  it, and setup stays on one screen (0143).
- **Asking for everything when the node starts.** Not chosen: requests of macOS
  would appear without the user having asked for them.
- **Installing Cua Driver from the app**, or running its install script. Not
  chosen: it is a separate program with wide rights, and the user should get it
  from its maker.
- **Showing an installed driver as ready.** Not chosen: it would hide the very
  fault that led here.
- **Taking a screenshot as a test in croffle.** Not chosen: looking at a dialog
  should not record the screen.
- **Asking an old driver again without the size limit.** Not chosen: clicks
  would then not match the picture, and the picture could be very large.

## Consequences

- What is missing shows before a bot fails, and next to the button for it.
- There are up to four switches in System Settings, two for each app.
- The node is a child of the app, so **what macOS allows croffle also counts
  for commands that bots run through Shell**. The confirmations say so.
- Cua Driver's permissions hold for every program that uses it, not only for
  croffle ([security notes](../security.md#m3-nodes)).
- "Ready" describes the moment of the check. A picture can still fail later.
- Whoever withdraws a permission does so in System Settings, not in croffle.

## Implementation status

As of 2026-12-24 this is being put into the code of the Mac app, the node, and
the web page. The engine needs no change. Item 5 is in `croffle-node` on every
system and needs only the node updated. This record does not say that a check
has passed, and nothing of it has been verified on a real Mac, in particular
under which name macOS lists the app and when it needs to be reopened. Commands
and checks are in the
[security notes](../security.md#implementation-boundaries).

## Open questions

- Whether the drafted details are accepted.
- Whether the desktop app should bring Cua Driver along, as the
  [Mac bundle](0080-ready-to-run-mac-bundle-with-cua-driver.md) does.
