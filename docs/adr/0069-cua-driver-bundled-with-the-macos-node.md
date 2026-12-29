# 0069 — Cua Driver bundled with the macOS node

- Status: proposed
- Date: 2026-12-21
- Deciders: project owner
- Superseded in part by [0233](0233-node-home-and-bot-import.md)
  (proposed): the start line in item 6 no longer sets up a working folder.
- Note: on 2026-12-20 the owner directed (summarized and translated from
  Korean; owner-directed): if licensing allows it, ship Cua Driver with
  the node instead of asking Mac users to install it themselves. The
  licence check below was done before this record; it is a reading of
  upstream's files, not legal advice. Everything else below (macOS only,
  the pinned release, the installer, the package layout, the
  `--computer-use` switch, and what is checked) is drafted while
  implementing it and is not owner-approved.
- Supersedes, in part, on macOS only:
  [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) item 2
  ("The operator installs it; croffle does not bundle, download, or
  update it" and `CROFFLE_CUA_DRIVER` as the only switch), its
  consequence "Screen control depends on an operator-installed …
  program", and the README sentence that croffle does not ship Cua
  Driver; [0051](0051-built-in-screen-on-macos-nodes.md) item 3 ("an
  operator-installed Cua Driver (`CROFFLE_CUA_DRIVER`, off by
  default)"); and [0058](0058-ai-screen-observation-through-cua-driver.md)
  item 1, where `computer` and `computer_observe` are offered with an
  absolute `CROFFLE_CUA_DRIVER` or, on macOS, `--computer-use`. The
  driver protocol, the action list, the limits, the scopes, the grants,
  and the approvals of those ADRs stand, as do Linux and Windows
  unchanged.
- Amends, in part: [0022](0022-node-onboarding.md) item 2 on macOS (as
  already amended by 0051): with "Let AI see and control this Mac" the
  install step is `bash node/install-macos.sh` instead of `cargo
  install`; the plain macOS line stays as it is.
- Superseded in part by:
  [0080](0080-ready-to-run-mac-bundle-with-cua-driver.md) (proposed;
  form owner-directed 2026-12-22): the source package with `vendor/` of
  item 2 and its use in item 3 give way to a ready-to-run folder with the
  compiled node and the signed app; item 4 uses the app beside
  `croffle-node` before the one in `/Applications`; items 5 and 6 have no
  permission command or install line for that folder. The pinned release,
  the installer for a checkout, `--computer-use`, and the licence reading
  stand.
- Amended in part, for the desktop app only, by
  [0280](0280-cua-driver-inside-the-desktop-app.md) (proposed; direction
  owner-directed 2026-12-29): the Mac and Windows apps include the unmodified
  `cua-driver` of the same release, so item 1 no longer leaves out Windows
  there. The installer, `--computer-use`, Linux, and the command line node on
  Windows are unchanged.

## Context

On a Mac the AI agent's screen control and vision
([0058](0058-ai-screen-observation-through-cua-driver.md)) needed Cua
Driver installed by hand: upstream's install script (which may also
connect the driver to other AI tools on the machine), then the absolute
path of whatever `cua-driver` it put on `PATH` in `CROFFLE_CUA_DRIVER`.
That was the step Mac users stumbled on, and the node ran whatever file
the variable named.

Licence facts checked on 2026-12-20, for the pinned release only:

- The official release
  [`cua-driver-rs-v0.78.0`](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.78.0)
  asset `cua-driver-rs-0.78.0-darwin-universal.tar.gz` (SHA-256
  `546c5d851bb98229ad40180dc990d00951d51564fa1e5c45d88b89d1216a8248`)
  contains `CuaDriver.app` (bundle identifier `com.trycua.driver`,
  version 0.78.0), an MIT `LICENSE` ("Copyright (c) 2025 Cua AI, Inc."),
  and `THIRD_PARTY_NOTICES.md`.
- Upstream's
  [licensing overview at that tag](https://github.com/trycua/cua/blob/cua-driver-rs-v0.78.0/legal/LICENSING.md)
  lists "Cua Driver and Lume releases" as MIT. Its source-available
  (FSL-1.1-MIT) parts are Cua Spaces; the AGPL parts are the Python SoM
  package and the icon model of the optional `cua-perception`
  extension. Neither is in this archive's app or used by croffle.
- `THIRD_PARTY_NOTICES.md` in the archive lists MIT projects the driver
  derives from, the Inter font (SIL Open Font License 1.1), Wayland
  protocol bindings in the Linux binaries (one of them, `keystate`,
  LGPL-2.1-or-later, Linux only), MPL-2.0 crates statically linked on
  all targets (`uniffi`, `uniffi_core`, `uniffi_pipeline` 0.31.0) with
  links to their source on crates.io and GitHub, and a Node.js runtime
  with libffi in a separate `cua_driver_node_runtime.node` file that
  croffle does not install. MIT and MPL-2.0 allow redistributing the
  unmodified binary with these notices and the source links they give.
- Upstream's
  [trademark note](https://github.com/trycua/cua/blob/cua-driver-rs-v0.78.0/legal/TRADEMARKS.md)
  allows using "Cua Driver" to refer to the project accurately, not to
  name a product or suggest endorsement, and asks for a different name
  on a modified version.

## Decision

1. **macOS only, one pinned release (drafted).** croffle bundles exactly
   the unmodified official Cua Driver 0.78.0 darwin-universal archive,
   pinned by version and SHA-256 in `node/install-macos.sh`
   (`VERSION=` and `SHA256=`), which `image/package-macos.sh` reads.
   Linux and Windows nodes keep the operator-installed driver of 0017
   item 2 unchanged.
2. **Mac node package (drafted).** `bash image/package-macos.sh
   <OUT.tar.gz> [<official archive>]` writes a deterministic tar.gz
   whose top directory `croffle-node-0.0.0/` holds the crate as `cargo
   package` lays it out (manifests, `Cargo.lock`, `LICENSE`, `src/`,
   `tests/`), `install-macos.sh`, and `vendor/` with exactly the
   official archive, unmodified, and its `LICENSE` and
   `THIRD_PARTY_NOTICES.md`. Without the second argument it downloads
   the pinned release over HTTPS; either way the SHA-256 is checked, and
   an existing output file is never replaced. No built binary is
   committed to the repository.
3. **Installer (drafted).** `bash node/install-macos.sh` in a croffle
   checkout, or `bash ./install-macos.sh` in an unpacked package,
   installs the driver as `/Applications/CuaDriver.app` and then the
   node with `cargo install --locked --force` (macOS 14 deployment
   target, a fresh temporary target directory). It needs macOS 14 or
   later, Apple's developer tools with Swift and a macOS 14 SDK, and
   `cargo` on `PATH`, and refuses to run as root. From a checkout
   without a `vendor/` directory it downloads the pinned archive over
   HTTPS; from the package it uses the bundled archive and downloads
   nothing for the driver. The archive's SHA-256 and its listing are
   checked before anything is unpacked, and only the app and the two
   notice files are taken from it. The app is accepted only if
   `codesign --verify --deep --strict` passes Cua AI's Developer ID
   requirement (Apple anchor, identifier `com.trycua.driver`, team
   `YCK386LBJ7`) and its bundle identifier, executable, and version
   match. An `/Applications/CuaDriver.app` that already passes that
   check at version 0.78.0 or later is kept as it is; one that fails it
   (another app, another signer, a modified app) or is older is never
   replaced, moved, or deleted: the installer stops and says what to
   move away. A new app is staged inside `/Applications` and moved into
   place with one rename. When it installs the app, the release's
   `LICENSE` and `THIRD_PARTY_NOTICES.md` go to
   `~/Library/Application Support/croffle/cua-driver-rs-0.78.0/`. It
   registers the app at `/Applications/CuaDriver.app`, kept or new,
   with Launch Services (`lsregister -f`). The installer does not pair,
   start, or register the node as a service, run any Cua Driver code,
   ask for or change any macOS permission, change shell profiles or
   `PATH`, disable Gatekeeper or TCC, or install other Cua components,
   agents, or updaters; it uses no `sudo`.
4. **Explicit switch (drafted).** `croffle-node run --computer-use`, on
   macOS only, uses the fixed path
   `/Applications/CuaDriver.app/Contents/MacOS/cua-driver`, never `PATH`
   or an environment variable. Once at start it checks the app with
   `/usr/bin/codesign` against the same requirement and that its
   `CFBundleExecutable` is `cua-driver` (`/usr/bin/plutil`); it does not
   check the version or the macOS grants. Every problem stops the node
   with exit status 1 and a fixed message naming the next step instead
   of starting with computer use off: a missing app, a failed check
   (also a symbolic link), checking tools that cannot run, or
   `CROFFLE_NODE_SCOPES` without `screen`. With the switch,
   `CROFFLE_CUA_DRIVER` is ignored, so a value still exported from an
   earlier setup changes nothing. On Linux and Windows the switch is
   refused the same way. Each process of this bundled driver gets
   `DO_NOT_TRACK=1` and no `CROFFLE_*` variables; a driver configured
   through `CROFFLE_CUA_DRIVER` runs as before, and the node adds no
   `DO_NOT_TRACK` for it. Plain `croffle-node run` keeps the old rule: computer use
   only with an explicitly configured absolute `CROFFLE_CUA_DRIVER`,
   otherwise off. The app's plain macOS start line keeps
   `CROFFLE_CUA_DRIVER=` (empty) as before. Nothing turns computer use
   on without the user choosing it.
5. **Permissions stay the user's (drafted).** After installing, the user
   runs `DO_NOT_TRACK=1
   /Applications/CuaDriver.app/Contents/MacOS/cua-driver permissions
   grant` and allows Accessibility and Screen & System Audio Recording
   for `CuaDriver.app` in System Settings. `DO_NOT_TRACK=1`, also set by
   the node for each bundled driver process it starts, applies only to
   that process; it says nothing about the app when it is started any
   other way.
6. **App flow (drafted).** In "Add node" on macOS, "AI screen control"
   is "Off" by default and chosen before the install line: "Off" keeps
   the existing install and start lines; "Let AI see and control this
   Mac" makes the install line `bash node/install-macos.sh` followed by
   the usual pairing step, shows the permission line above, the start
   line `mkdir -p ~/croffle-work && CROFFLE_NODE_ROOT="$HOME/croffle-work"
   croffle-node run --computer-use`, and a standalone `bash
   node/install-macos.sh` for nodes that are already paired. No line
   contains the link or its token.

## Alternatives considered

- Keep the operator-installed driver on macOS: replaced by the owner's
  direction.
- Run upstream's install script from the croffle installer: not chosen;
  it fetches whatever is current, may connect the driver to other AI
  tools, and is not pinned.
- Link Cua Driver's libraries (`libcua_driver_sdk.dylib`) into the node:
  not chosen; it would mix the MIT driver and its MPL-2.0 parts into the
  Apache-2.0 node binary and lose the driver's own signed permission
  identity.
- Build the driver from source in croffle: not chosen; the result would
  not carry upstream's signature and team ID that macOS permissions and
  the verification rely on, and upstream asks for another name on a
  modified build.
- Bundle on Linux and Windows too: not chosen now; the owner's request
  was about Mac nodes, and their releases were not checked.
- Install into `~/Applications` instead of `/Applications`: not
  evaluated in depth; upstream's own layout and the fixed path of item 4
  use `/Applications`.
- Turn computer use on whenever the app is installed: not chosen; it
  stays an explicit `--computer-use` per start.

## Consequences

- A Mac user gets AI control with one install line, one permission
  grant, and one start flag, without `PATH` lookups or a driver path.
- croffle now redistributes third-party software on macOS: each package
  must carry the unmodified archive with its `LICENSE` and
  `THIRD_PARTY_NOTICES.md`, and a version bump means checking the new
  release's licence and notices again and updating both pins together.
- The installer from a checkout needs network access to GitHub for the
  driver archive; the package needs none for it (Cargo may still fetch
  crates for the node build).
- The signature check binds trust to Cua AI's Apple team; a future
  upstream signing change makes the installer and `--computer-use`
  refuse until the pin is updated.
- An already installed, correctly signed newer `CuaDriver.app` is used
  as it is, so the node may drive a version croffle did not pin.
- `/Applications` must be writable by the user; otherwise the installer
  stops without `sudo` and asks for an administrator.
- When an existing app is kept, the installer copies no notice files;
  they come only with an app it installs.
- Nothing here has run on a real Mac: the installer, the signature
  checks, Launch Services registration, `--computer-use`, and the
  permission flow are untested there. The packager is tested offline
  with fake inputs in `image/tests/run.sh`.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- How and when to move to newer Cua Driver releases, and whether croffle
  should refuse unpinned newer versions.
- Whether bundling should extend to Linux and Windows nodes.
- Whether the package should be published as a release artifact, and
  its own signing or checksum distribution.
- A legal review of redistributing the MIT driver with its MPL-2.0 and
  OFL parts, if the owner wants one.
