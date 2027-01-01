# 0264 — Direct node commands and a background service

- Status: proposed
- Amended in part by [0420](0420-node-updates.md) (proposed):
  requested updates of a running service.
- Date: 2026-12-28
- Deciders: project owner (details pending)
- Owner direction, 2026-12-28 (summarized from Korean):
  - use `croffle pair` directly, without the `node` level;
  - install the background service automatically too, on macOS, Windows
    and Linux.

  Everything else below is drafted for this change and not approved
  individually.
- Supersedes in part:
  - [0189](0189-one-cli-for-node-and-channel.md) (proposed): the
    `croffle node` command names in items 1 and 4 and in its consequences.
    One CLI, the separate `croffle-engine`, `croffle channel` and the
    executable names stand;
  - [0022](0022-node-onboarding.md) (proposed): the separate start step
    after pairing. The default state file, the link on stdin and the
    app's node links stand.
- Changes only the command names in
  [0069](0069-cua-driver-bundled-with-the-macos-node.md),
  [0080](0080-ready-to-run-mac-bundle-with-cua-driver.md) and
  [0138](0138-desktop-menu-and-linked-node.md).

## Context

Pairing used to leave a node that nobody had started. The user had to run
`croffle node run` in a terminal, keep that terminal open, and do it again
after every restart, or write a service of their own.
[0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) left open
whether a node should run as a service. The word `node` told the user
nothing, because pairing and running are all the standalone `croffle` does
outside an AI turn.

A node acts with the rights of its OS user, so what starts it, when, and
with which settings matters for security.

## Decision

1. **Direct commands.** `croffle pair`, `croffle run`, `croffle daemon
   install|restart|status|uninstall` and the unchanged `croffle channel`.
   `croffle node` no longer exists: it is a usage error with exit status 64,
   without an alias. Two commands stay out of the usage text: `croffle
   managed` for the desktop app and `croffle daemon run <state file>`, which
   only the service calls.
2. **Pairing installs the service.** `croffle pair` with the default state
   file saves the pairing, then installs and starts a service for the
   current user. If that fails, the pairing counts, the exit status is 0
   and a message names the reason and the next step. `--no-daemon`, or a
   state file chosen with `CROFFLE_NODE_STATE`, installs nothing. On macOS
   `--computer-use` makes the service run with
   [Cua Driver](0080-ready-to-run-mac-bundle-with-cua-driver.md).
3. **One service per user, never root or administrator.** It starts again
   about 30 s after a failure, not after a clean stop. `croffle pair` never
   replaces a service whose state file still exists; `croffle daemon
   install` does, and says so. Neither touches a unit or plist of the same
   name that croffle didn't write.

   | OS | Service | Runs |
   |---|---|---|
   | Linux | systemd user unit `croffle.service` | From boot and after sign-out when `loginctl enable-linger` works; otherwise while the user is signed in, and croffle says so |
   | macOS | LaunchAgent `dev.croffle.node` in `gui/<uid>` | From sign-in at the desktop |
   | Windows | Task Scheduler task `croffle-<user SID>`, interactive token, limited run level, no window | From that user's sign-in |

   Without a systemd user manager the install fails with a clear error and
   `croffle run` remains.
4. **Settings are saved, not read later.** The service file holds only the
   path of the executable and of the state file. The run flags and the
   environment are saved at installation in `<state file>.daemon`, readable
   only by the user: `PATH`, `SSL_CERT_FILE`, `SSL_CERT_DIR`,
   `AGENT_BROWSER_EXECUTABLE_PATH` and the
   `CROFFLE_*` settings the node reads, exactly as set, also when empty.
   Other variables, such as the locale or the display, are not saved. The
   settings are never printed. `croffle daemon restart` uses the saved ones,
   so an update never widens the scopes chosen at pairing. Only `croffle
   daemon install` captures them again, all of them.
5. **One run per state file.** `croffle run` holds a lock on
   `<state file>.lock`. A second one, in a terminal or as the service,
   refuses to start: the engine lets a newer link of a node replace the
   older one, so two would keep cutting each other off. File tools can't
   reach the lock, the log or the saved settings.
6. **Removing it is separate from the pairing.** `croffle daemon uninstall`
   stops and removes the service and its saved settings. The pairing, the
   log and lingering stay.
7. **Not affected.** The desktop app's own node
   ([0149](0149-desktop-node-starts-again-with-the-app.md)) starts and ends
   with the app and gets no service. The VM image's wrapper
   `croffle-node-session` sets `CROFFLE_NODE_STATE`, so it installs none
   either. Approval in the app, scopes, bot access and the wire protocol are
   unchanged.

## Alternatives considered

- **Keep `croffle node` as an alias.** Two ways to do the same thing, and
  old scripts would start a second node beside the service unnoticed.
- **A system-wide service.** Needs root or administrator rights, and a node
  that runs as another user would lack the user's home folder, desktop and
  screen permissions, or have far too many rights.
- **A Windows service or the `Run` registry key.** A Windows service needs
  administrator rights and has no access to the user's desktop. A `Run` key
  starts a program at sign-in but doesn't restart it after a failure.
- **Settings in the unit, plist or task itself.** They can hold secrets
  (`CROFFLE_NODE_MCP_STDIO`), and service managers show their definitions to
  other programs. Each system would also need its own way to escape them.
- **Only offer the service, without installing it.** Not what the owner
  asked for; `--no-daemon` covers those who want it.

## Consequences

- **The node persists.** After pairing it comes back at every sign-in, on
  Linux usually at boot and after sign-out too. Once approved it stays
  reachable for the bots and devices it is allowed for, until it is
  uninstalled or removed in the app. Before approval it can do nothing. See
  the [security notes](../security.md#node-background-service).
- **A revoked node keeps trying.** The engine refuses it, the process ends
  with an error, and the service starts it again about every 30 s until
  `croffle daemon uninstall`. This does not restore any access.
- Scripts and units that call `croffle node run` stop working. They must be
  removed or changed to `croffle run`. A paired node keeps its state file
  and gets the service with `croffle daemon install`, run with its earlier
  `CROFFLE_*` settings; without them the default scopes apply
  ([steps](../../README.md#self-hosted-nodes)).
- Later changes to the shell's variables don't reach the service.
- After an update of the binary the old one runs until `croffle daemon
  restart`. If the program moves, install the service again.
- On macOS, Screen Recording and Accessibility are asked for `croffle`
  itself instead of the terminal. An unsigned, rebuilt binary may have to be
  allowed again. The service needs a sign-in at the desktop: installed over
  SSH, it says that it starts at the next one.
- A Linux service can start before the desktop session and then doesn't know
  its display. Cua Driver there is better used with `croffle run`.
- **Not verified:** the macOS and Windows services have not been run on real
  systems. On Linux the automated tests use stand-ins for `systemctl` and
  `loginctl`. Once by hand, in an Ubuntu 26.04 container with a real systemd
  and a mock engine, pairing started the service; it came back after a kill
  and a reboot without a sign-in, kept its scopes on restart, and went away
  on uninstall.
- On Windows a running `croffle.exe` can't be overwritten, so an update has
  to stop the scheduled task first ([steps](../../README.md#background-service)).

## Open questions

- Whether a node that the engine has revoked should end cleanly, so that the
  service stops trying.
