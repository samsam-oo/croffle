# 0280 — Cua Driver inside the desktop app

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 in chat (summarized from Korean): ship Cua
  Driver inside croffle's desktop app the way OpenMausBot does, so that it uses
  croffle's own macOS permissions; for the desktop app only, with the command
  line node unchanged, and on Windows with the unmodified program.
- Drafted for this change and not approved individually: everything else below,
  namely the release and files, their places, the order in which a driver is
  chosen, the checks, the two new states, and the wording for bots.
- Implementation: this record states the contract. It does not say that it is
  built or tested. What was tried is under [Context](#context).
- Settles, once accepted, the open question of
  [0153](0153-set-up-the-screen-with-the-node-on-a-mac.md) whether the desktop
  app should bring Cua Driver along.
- Amends, in part and **for the desktop app only** (their texts are not changed
  beyond a note):
  - [0153](0153-set-up-the-screen-with-the-node-on-a-mac.md): the Computer Use
    row of item 1, the states of item 2, the steps for Cua Driver in items 3
    and 4, and the "up to four switches". They stand for builds without the
    included driver, as does item 3 of
    [0231](0231-mac-screen-permission-checks.md);
  - [0080](0080-ready-to-run-mac-bundle-with-cua-driver.md): that Cua Driver
    holds the macOS permissions, and the rejected alternatives of running it
    embedded and of putting it inside a croffle app. The Mac bundle itself is
    unchanged;
  - [0069](0069-cua-driver-bundled-with-the-macos-node.md) item 1: Windows is
    no longer without a bundled driver in the desktop app. Linux, and Windows
    for the command line node, stay as they are;
  - [0138](0138-desktop-menu-and-linked-node.md) item 6: AI screen control
    comes with the app on both systems.
- Unchanged: `croffle run`, `croffle pair`, and `croffle daemon`, with or
  without `--computer-use`, `node/install-macos.sh`, `image/package-macos.sh`,
  the `screen` scope, the bots a node allows, and the "Computer use" approval.

## Context

On a Mac, bots could use the screen only after the user had installed
`CuaDriver.app` separately and allowed it Screen Recording and Accessibility,
beside the same two switches for croffle. On Windows the user had to install
the driver and set `CROFFLE_CUA_DRIVER`.

macOS gives these permissions to the *responsible process*, normally the app
that started a program, not to the program's file. A program that the app's
node starts can therefore use what croffle is allowed. Upstream supports this
as
[embedded mode](https://github.com/trycua/cua/blob/cua-driver-rs-v0.78.0/libs/cua-driver/rust/Skills/cua-driver/EMBEDDING.md):
the driver stays in the chain of the program that started it and never asks
for a permission itself. macOS answers are cached for each process, so a driver
that already runs has to be restarted after a permission was allowed.

OpenMausBot, a methodology reference only, ships the driver inside its app and
signs it with its own identity. No code is taken from it.

**Tried on a real Mac** (macOS 27.2.1, arm64, 2026-12-29), with a throwaway,
ad hoc signed app, a shell in the place of the node, and the unmodified bare
`cua-driver` 0.78.0 started from it as `cua-driver serve --embedded`:

- macOS named the test app as the driver's responsible process.
- `check_permissions` reported `attribution` `host`, `embedded` true, and the
  test app's identifier as responsible. It answered normally although both
  permissions were missing.
- The bare program passes `codesign --verify --strict`. Its identifier is
  `cua-driver`, not the `com.trycua.driver` of `CuaDriver.app`, with Cua AI's
  Developer ID (team `YCK386LBJ7`) and the hardened runtime. It is universal.

**That test did not show** that a permission allowed to the app works in the
driver: neither was allowed, and there was no picture, click, or visible
cursor. It did not use the real croffle app or node. Nothing was run on
Windows.

## Decision

1. **What ships.** Exactly the program `cua-driver` of the official release
   0.78.0 that 0069 pins, unmodified and never signed again, with its
   `LICENSE` and `THIRD_PARTY_NOTICES.md`. No `CuaDriver.app` and nothing else
   of the archives. The build downloads the archive from the
   [release](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.78.0)
   and stops if the SHA-256 differs:

   | | Archive | SHA-256 |
   |---|---|---|
   | macOS | `cua-driver-rs-0.78.0-darwin-universal.tar.gz`, as in 0069 | `546c5d851bb98229ad40180dc990d00951d51564fa1e5c45d88b89d1216a8248` |
   | Windows x64 | `cua-driver-rs-0.78.0-windows-x86_64.zip` | `086c7010014e777df977ecd592b45334f8f019ac9377a445235015ef018a5d68` |

   On a Mac it is the bare program beside `CuaDriver.app` in that archive, not
   the one inside the app. The release's `darwin-universal-binary` archive
   holds the same file, byte for byte, but no licence files.

   On Windows only the x64 installers made with `native/windows/package.ps1`
   include it, after a check of Cua AI's Authenticode signature. Arm builds and
   a plain `cargo tauri build` there do not.

2. **Where it is.** Found only from the real place of the node's own program,
   never through the working directory or `PATH`:

   | | Place |
   |---|---|
   | macOS | `croffle.app/Contents/Helpers/cua-driver`, the node being `Contents/MacOS/croffle-node` |
   | Windows | `cua-driver.exe` in the folder of `croffle-node.exe` |
   | Notices | `licenses/cua-driver/` in the app's resources |

3. **Who uses it.** Only the desktop app's node (`croffle managed`), in this
   order:
   1. a non-empty `CROFFLE_CUA_DRIVER`, as before;
   2. the included driver, if anything is at its place;
   3. on macOS, `CuaDriver.app` as before. This is only for builds without the
      included driver.

   If something is at the included place but fails its check, Computer Use is
   off. Nothing else is tried.
4. **The check.** On macOS before each start of the driver's service: a real,
   executable file, no symbolic link at it or at `Helpers`, and
   `codesign --verify --strict` with Cua AI's Developer ID requirement:

   ```text
   anchor apple generic and identifier "cua-driver"
   and certificate 1[field.1.2.840.113635.100.6.2.6]
   and certificate leaf[field.1.2.840.113635.100.6.1.13]
   and certificate leaf[subject.OU] = "YCK386LBJ7"
   ```

   The version is not checked at run time, since the build pins the archive. On
   Windows the node only requires a regular file at that place. Hash and
   signature are checked at build time: whoever can replace the driver there
   can replace `croffle-node.exe` too.
5. **Permissions.** The driver runs embedded, as a child of the app's node, so
   on macOS it uses croffle's own Screen Recording and Accessibility. It needs
   both. It never asks for them: the app does, as 0153 says for croffle. After
   a permission was allowed, the driver has to start again to see it. On
   Windows there is no such permission: the driver listens on a private named
   pipe, opens no console window, and is ended with the node.
6. **What the app shows.** The driver's state has two more values:

   | State | Meaning | What to do |
   |---|---|---|
   | `included` | The included driver is there and passes its check | Allow croffle what `recording` and `accessibility` report as missing |
   | `damaged` | Something is at its place but fails the check | Reinstall croffle |

   For both, the app opens no guide of Cua and starts nothing: `driver` does
   the same as `status`. Neither state says that a picture or a click worked.
7. **What a bot is told** when croffle's permissions are missing on a Mac: ask
   the user to turn on croffle under Accessibility and Screen & System Audio
   Recording in System Settings, and to quit and reopen croffle if it still
   fails.

## Alternatives considered

- **The whole `CuaDriver.app` inside the app.** Not chosen: it keeps its own
  permission identity, so the user would still have four switches instead of
  two.
- **Signing the driver with croffle's identity**, as OpenMausBot does. Not
  chosen: the test above did not need it, and upstream asks for another name on
  a modified version. 0080 rejected a driver inside a croffle app because it
  would lose Cua AI's signature and permission identity. Here the file and its
  signature stay as they are, and its permission identity is not needed, since
  the app holds the permissions.
- **Embedded in every node.** Not chosen: for a node started in a terminal the
  permissions would be the terminal's and cover everything run there, as 0080
  says.
- **A newer Cua Driver.** Not part of this: another release needs its own
  check of licence and behavior.

## Consequences

- On a Mac there are two switches instead of up to four, and nothing to
  install. On Windows no driver and no variable has to be set up.
- **What macOS allows croffle now covers more.** It counts for the live view
  and takeover, for bots' Computer Use, and for commands that bots run through
  Shell. Someone who allowed croffle both only to watch and take over also
  gives them to bots that may use Screen on that node.
- **On Windows, allowing Screen on the node also makes Computer Use
  available.** The question at the PC before someone views the screen
  ([0212](0212-windows-desktop-and-screen.md)) does not apply to bots. The
  "Computer use" approval does, and it is Auto by default.
- Whoever used `CuaDriver.app` with the desktop app has to allow croffle
  instead. Its own permissions no longer matter to the app.
- Permissions survive an update only if the app keeps the same signing team
  ([`sign-local.sh`](../../native/macos/sign-local.sh)). Builds signed ad hoc
  lose them with every update, now for bots too.
- The app grows by about 57 MB on a Mac and 35 MB on Windows, uncompressed.
- The first build needs GitHub for the archive, which is then kept in Cargo's
  target directory and checked again each time, or a downloaded copy named by
  `CROFFLE_CUA_DRIVER_ARCHIVE`.
- The included driver is updated only with the app, also for a security fix.
- An embedded driver does not fall back to macOS's `screencapture` tool, so a
  window that ScreenCaptureKit cannot capture can fail where a separate
  `CuaDriver.app` still got a picture.
- On macOS 15 or later the driver's first picture may raise macOS's own alert
  about capturing the screen directly, in croffle's name (read in upstream's
  source, not tried).
- The macOS floor does not change: the node, and so Computer Use, needs
  macOS 14 or later. The app itself still opens on older versions.
- **Licence.** The app redistributes Cua Driver: MIT, with MPL-2.0 crates
  linked into it and a font under the SIL Open Font License, as read in 0069.
  Both notice files ship with it. That is a reading, not legal advice.

## Open questions

- Whether this ADR and its drafted details are accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Everything the test did not show: a picture, a click, and the visible cursor
  with real permissions in a signed croffle app, allowing and withdrawing them
  while it runs, an update, and any run on Windows
  ([manual checks](../quality.md#included-cua-driver)).
- Whether anything is missing without the other files of the archives, such as
  `cua-cursor-theme` or, on Windows, `cua-driver-uia.exe`.
- When to move to a newer Cua Driver.
