# 0080 — Ready-to-run Mac bundle with Cua Driver and its AI cursor

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the owner said that the Mac package of
  [0069](0069-cua-driver-bundled-with-the-macos-node.md) was only an
  installer, not a bundle, and that the AI cursor should be visible, then
  chose this form (summarized and translated from Korean;
  owner-directed): one folder with the compiled `croffle-node` and the
  intact, signed `CuaDriver.app` beside it, nothing to install on the
  Mac, macOS permissions held by Cua Driver itself, and Cua's own AI
  cursor on screen. Everything else below is drafted while implementing
  it and is not owner-approved.
- Supersedes, in part:
  [0069](0069-cua-driver-bundled-with-the-macos-node.md) item 2 (the
  source package with `vendor/` and `install-macos.sh`), the package
  parts of item 3, the fixed `/Applications` path of item 4, item 5 for
  the bundle, and the install lines of item 6. The pinned release, the
  installer for a checkout, `--computer-use` as an explicit choice, and
  the licence reading of 0069 stand.
- Amends, in part: [0058](0058-ai-screen-observation-through-cua-driver.md)
  item 3, for the signed macOS app only: inputs share one short-lived
  driver session instead of a fresh process each, with up to three tool
  calls. It also corrects that item and the rejected alternative "Keep a
  driver daemon": on macOS upstream's `cua-driver mcp` is a proxy to a
  background `cua-driver serve` process that outlives the call. The
  tools, image rules, scopes, grants, and approvals of 0058 stand.
- Amends, in part: [0022](0022-node-onboarding.md) item 2 on macOS: with
  "Let AI see and control this Mac" there is no install step.
- Amended in part, for the desktop app only, by
  [0280](0280-cua-driver-inside-the-desktop-app.md) (proposed; direction
  owner-directed 2026-12-29): there an unmodified `cua-driver` inside the app
  runs embedded and uses croffle's own macOS permissions, which this ADR had
  rejected. The Mac bundle and the command line node are unchanged.

## Context

The Mac package of 0069 held the node's source and the driver's release
archive. Its user still needed Rust, Apple's developer tools, a build of
several minutes, and an app in `/Applications`. The owner wants a folder
that runs as it is.

Facts read in the source of the pinned Cua Driver 0.78.0 (not observed on
a Mac):

- `cua-driver` starts its background service, and opens the app for
  `permissions grant`, only at `/Applications/CuaDriver.app`. Neither
  works for a copy elsewhere.
- `cua-driver serve --socket <path>` can be run directly from any copy.
  Unless it is told it is embedded, it starts itself again as its own
  responsible process, so macOS applies the permissions of
  `com.trycua.driver`, not those of the terminal that started the node.
- `cua-driver mcp --embedded --socket <path>` uses that service and fails
  instead of launching another copy.
- The service draws an AI cursor of its own over the screen. It belongs
  to a session and disappears when the session closes, so croffle's one
  session per call removed it at once.

## Decision

1. **The bundle (form owner-directed, details drafted).** One `.tar.gz`
   per processor type (`arm64` or `x86_64`) with one folder
   `croffle-node-<version>/`:
   - `croffle-node`, compiled for macOS 14 or later;
   - `CuaDriver.app`, the official 0.78.0 app, unmodified, with Cua AI's
     signature;
   - `LICENSE` (croffle-node) and `licenses/`: the node's Rust crates,
     the Rust standard library, and Cua Driver's `LICENSE` and
     `THIRD_PARTY_NOTICES.md`.

   It holds no source, installer, or driver archive, and works from
   wherever it is unpacked, as long as both stay in the same folder.
2. **Building it (drafted).** `bash image/package-macos.sh
   <OUT.tar.gz> [<official archive>]` runs on a Mac with Rust and Apple's
   developer tools and builds for that Mac's processor. The driver
   archive must match the pinned SHA-256, and the app Cua AI's signing
   requirement, version 0.78.0, and the processor. The node must target
   macOS 14.0 and use only libraries that are part of macOS. The finished
   file is unpacked and checked again before it appears. The manual
   workflow `.github/workflows/macos-node.yml` builds both types on
   GitHub's Macs and keeps them as artifacts for 14 days; it publishes
   nothing and uses no secrets.
3. **Signing (drafted).** `croffle-node` is signed ad hoc, without an
   Apple Developer ID or notarization. croffle never removes a quarantine
   mark or changes a Gatekeeper or privacy setting.
4. **Which app is used (drafted).** `croffle-node run --computer-use`
   uses the `CuaDriver.app` beside the real `croffle-node` file (links to
   it are followed), never one named by the working folder, `PATH`, or a
   variable. If anything is there but fails a check, the node stops and
   tries nothing else. Only when nothing is there does it use
   `/Applications/CuaDriver.app`, as before. Both must be free of
   symbolic links down to the executable and pass the signature check of
   0069. The bundled one must also meet the installer's stricter
   Developer ID requirement and be version 0.78.0 or later.
5. **Running the bundled app (drafted).** The node runs `cua-driver serve`
   itself on a private socket in a temporary directory of its own, before
   it connects to the engine. A small guard process stops it when the
   node ends, also after a crash or a forced kill. Only the tool-call
   side runs with `--embedded`; the service never does. If the service
   ends, the next action checks the app again and restarts it. Before the
   first action the service must report that it runs with its own macOS
   permissions; otherwise it is stopped and the action refused. The app
   in `/Applications` keeps using the driver's own background service.
6. **Permissions (owner-directed: held by Cua Driver).** There is no
   permission command for the bundle. When the node starts, Cua Driver's
   own window should ask for Accessibility and Screen Recording. Until
   both are allowed, the computer tools return an error that says so and
   the rest of the node works.
7. **AI cursor (visible cursor owner-directed, details drafted).** With
   either signed app, inputs share one session that closes 20 seconds
   after the last input, so Cua's cursor stays visible where the AI acts.
   The driver places it for clicks and keyboard input; after a successful
   move or scroll the node places it with one more call that moves only
   that cursor. The driver fades it after 15 seconds without use by
   default. An input is never sent twice, and a cursor that cannot be
   shown does not change the input's result. Click, move, and scroll
   still move the Mac's real pointer. Observations keep a fresh session
   each.
8. **App flow (drafted).** In "Add node" on macOS, "Let AI see and
   control this Mac" shows commands for the unpacked folder: `pbpaste |
   ./croffle-node pair` (or `./croffle-node pair`) the first time only,
   then `./croffle-node run --computer-use` with the usual working
   folder. An existing pairing on that Mac is reused. "Off" keeps the
   earlier lines. The app gives no download link.
9. **Existing users (drafted).** `bash node/install-macos.sh` still
   installs from a checkout, now always downloading the pinned driver
   when `/Applications` has none. Plain `croffle-node run`,
   `CROFFLE_CUA_DRIVER`, Linux, and Windows are unchanged.

## Alternatives considered

- Keep the package of 0069: rejected by the owner; it builds and installs
  on the user's Mac.
- Run the driver fully embedded, with the permissions of the program that
  starts the node: not chosen; for a node started in Terminal they would
  cover everything run there. The owner chose Cua Driver's own.
- Sign the driver again or put it inside a croffle app: not chosen; it
  would lose Cua AI's signature and permission identity, and upstream
  asks for another name on a modified version.
- Send input to single windows so that the real pointer stays still: not
  evaluated; it would change the `computer` tool.
- One universal `croffle-node` for both processors: not evaluated in
  depth.

## Consequences

- A Mac user needs no Rust, developer tools, or app in `/Applications`:
  unpack, pair, start, allow two permissions.
- macOS may block a `croffle-node` downloaded with a browser until the
  user allows it in System Settings → Privacy & Security, because it is
  not notarized (expected, not tested).
- While the node runs, so does the bundled driver. It can be left running
  only if its guard is killed too, or if the node was killed by force and
  the driver ignores the request to stop.
- Any program of the same user can already use a running Cua Driver; its
  socket accepts only that user.
- The driver looks up its latest version online at start. It only
  announces it, and the node discards that text. A newer driver comes
  with a newer bundle.
- Each bundle redistributes Cua Driver and must carry its notices; the
  licence reading of 0069 applies and is not legal advice.
- Nothing here has run on a real Mac: no bundle has been built, the
  workflow has never run, and starting the bundled driver, its permission
  window, and the visible cursor are unproven. The tests use stand-ins.
  No bundle has been published.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- A run on a real Mac without `/Applications/CuaDriver.app`: start,
  permissions, a screenshot, a click, and the visible cursor.
- An Apple Developer ID and notarization for `croffle-node`, and where
  bundles are published.
- Whether the AI should act without moving the real pointer.
