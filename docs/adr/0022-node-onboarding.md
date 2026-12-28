# 0022 — Node onboarding: default state path, in-app node links, and clipboard pairing

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Superseded in part by [0233](0233-node-home-and-bot-import.md)
  (proposed): item 4 no longer requires a working folder setting for
  `run`. The pairing state path is separate and unchanged.
- Superseded in part by
  [0264](0264-direct-node-commands-and-background-service.md) (proposed):
  only the separate start step. `croffle pair` also installs and starts a
  background service unless told not to. The rest of this ADR stands.
- Note: on 2026-12-20 the project owner ran `croffle-node pair`, got
  `croffle-node: CROFFLE_NODE_STATE must name the node state file`, and
  directed (owner-directed, not drafted defaults):
  - a default state file when `CROFFLE_NODE_STATE` is unset: Linux
    `$XDG_CONFIG_HOME` or `~/.config`, then `croffle/node.state`; macOS
    `~/Library/Application Support/croffle/node.state`; Windows
    `%LOCALAPPDATA%\croffle\node.state`; the directory created 0700
    (per-user ACL on Windows); every existing state file check kept; the
    variable stays an override;
  - the pairing token stays off the command line (stdin or a prompt only;
    a link is also accepted at a prompt when stdin is a terminal), so it
    never lands in shell history or the process list;
  - the app's "add node" screen shows a ready-to-copy one-liner per
    operating system with the install step, the pairing step, and the
    one-time link;
  - an end-to-end run of the whole flow (engine, node pairing, approval)
    with no state variable set, on the default path;
  - every other first-run command needs no environment variable that has
    a sane default, and its errors say what to do next.
- Two of these directions conflict (see Context). The resolution below,
  and everything else not listed above, is a drafted default recorded in
  `croffle-questions.md` item 32 outside the repository; it is not
  accepted.
- Amended in part by: [0051](0051-built-in-screen-on-macos-nodes.md)
  (proposed), only where item 4 keeps the default scopes at
  `shell,files`: on macOS an unset `CROFFLE_NODE_SCOPES` means
  `shell,files,screen`; and in item 2, where the macOS install line
  starts with `MACOSX_DEPLOYMENT_TARGET=14.0`. The rest of this ADR
  stands.
- Amended in part by: [0102](0102-stdio-commands-entered-in-the-app.md)
  (proposed), only item 4: the default scopes also include `mcp`.
- Amended in part by: [0069](0069-cua-driver-bundled-with-the-macos-node.md)
  (proposed), only item 2 on macOS: with "Let AI see and control this
  Mac" chosen the install step is `bash node/install-macos.sh`, which
  also installs the signed Cua Driver app; the plain macOS line, the
  pairing step, and the rest of this ADR stand.
- Amended in part by:
  [0080](0080-ready-to-run-mac-bundle-with-cua-driver.md) (proposed),
  only item 2 on macOS: with that choice there is no install step; the
  lines run `./croffle-node` in the folder of the ready-to-run bundle.
  The rest of this ADR stands.
- Amended in part by:
  [0071](0071-nodes-in-settings-and-a-floating-screen.md) (proposed),
  only where items 2 and 3 put "Add node" and the pending node in the
  screen panel: both are in Settings → Connections → Nodes. The rest of
  this ADR stands.

## Context

Until M6, a node was paired like this
([0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) item 4,
[0020](0020-pairing-request-expected-kind.md)): the operator ran
`croffle-engine pair node <base-url>` inside the engine container, copied
the printed `<origin>/#pair=<token>` link, set `CROFFLE_NODE_STATE` to an
absolute path in a directory they had created with the right mode, and
piped or typed the link into `croffle-node pair`. The app could approve a
node but not invite one. A first run needed four manual steps and an
environment variable without a default, and failed with an error that
did not say what to do.

The owner asked for a one-liner "with the one-time link inserted". Taken
literally, that line would contain the token as shell text. A pasted line
is written to shell history (`~/.bash_history`, `~/.zsh_history`,
PowerShell's PSReadLine history file) before the token is spent, and a
token passed as an argument is visible in the process list to other
users. Both break the owner's other direction (the token never on the
command line), [0012](0012-security-principles.md), and
[0007](0007-pairing-and-authentication.md). Command substitution
(`croffle-node pair "$(pbpaste)"`) avoids history but still puts the
token in an argument. The link therefore has to reach the node's stdin
from something the shell reads when the command runs, not from the text
of the command.

## Decision

1. **App-issued node links.** `POST /api/nodes/pair` with body exactly
   `{}` and `Authorization: Bearer <key>` of an active paired device
   mints a node pairing token and answers 200 `{"token":"<64 lowercase
   hex>"}` with `Cache-Control: no-store`. It never mints device tokens.
   The token is the same kind of token `croffle-engine pair node`
   issues: single use, valid for five minutes, stored only as its SHA-256
   digest in `croffle.pairing_tokens`, redeemed by `croffle-node pair`
   at `POST /api/pair` `{"token","kind":"node"}`
   ([0020](0020-pairing-request-expected-kind.md)). At most five node
   tokens may be unexpired at once, counting app- and operator-issued
   ones; a sixth request from the app is 429 `limited` (the operator CLI
   is not bounded by this count). Redemption or expiry frees a slot. A
   node key is 403 `forbidden`; a missing, unknown, malformed, or revoked
   key is 401 `unauthorized`; a body other than `{}` is 400 `invalid`;
   another media type is 415. The route sits in the guarded router (no
   query string, same-origin or absent `Origin`, JSON at most 1 KiB,
   10-second request bound). Issuing is neither logged nor written as an
   event. The app builds the link as `location.origin + "/#pair=" +
   token`, so the node redeems at the origin the app was opened at.
2. **The command holds no token.** The screen panel's "Add node" button
   (enabled while the engine is online) opens a dialog that requests a
   link on open and shows "Link works once and expires in m:ss". The
   token lives only in that dialog's memory: it is not logged, stored,
   or put in the page unless the user presses "Show link", and it is
   dropped on expiry ("This link expired." with "New link") and when the
   dialog closes. The user picks the operating system and how the node
   reads the link, "Clipboard" (default) or "Terminal prompt". The
   clipboard line installs the node and then pipes the clipboard into
   `croffle-node pair` when that step runs:

   | OS | Clipboard line |
   |---|---|
   | Linux (bash, zsh) | `cargo install --locked --path node && { wl-paste --no-newline 2>/dev/null \|\| xclip -selection clipboard -o 2>/dev/null \|\| xsel --clipboard --output; } \| croffle-node pair` |
   | macOS | `cargo install --locked --path node && pbpaste \| croffle-node pair` |
   | Windows (PowerShell) | `cargo install --locked --path node; if ($?) { Get-Clipboard \| croffle-node pair }` |

   Each is also shown as "Pair only (already installed)" without the
   install part. The install step runs in the root of a checkout of this
   repository that the user trusts; croffle publishes no node binaries,
   and the binary lands in `~/.cargo/bin`, which must be on `PATH`. The
   link is never interpolated into shell text, passed as an argument,
   or echoed by the shell. The dialog states the order: 1. copy the
   command, paste it into the terminal, and do not press Enter; 2. press
   "Copy link"; 3. press Enter and leave the clipboard alone until
   pairing finishes. If the clipboard still holds the command (the user
   skipped "Copy link"), `croffle-node pair` rejects it as not one
   pairing link line, without contacting any engine and without printing
   what it read.
3. **Without a clipboard.** For SSH sessions, headless machines, and
   terminals without a clipboard tool, "Terminal prompt" shows
   `cargo install --locked --path node && croffle-node pair` (Windows:
   `cargo install --locked --path node; if ($?) { croffle-node pair }`);
   when the node asks, the user presses "Copy link" and pastes at the
   prompt, or uses "Show link" and copies by hand where the page cannot
   write the clipboard (for example a plain-HTTP LAN address, which is
   not a secure context). When stdin is a terminal, `croffle-node pair`
   prints `Paste the node pairing link from the app and press Enter: `
   on stderr and reads up to the first newline (no end-of-file needed);
   the pasted link is echoed like normal terminal input. When stdin is
   not a terminal it reads everything and requires exactly one link.
   Either way surrounding ASCII whitespace (blank lines, `\r\n`) is
   trimmed, inner whitespace or a second line is refused, the link is at
   most 2048 bytes (input bounded at 2112 bytes), and only a full
   `<origin>/#pair=<64 hex>` link is accepted, not a bare token; bad
   input gets `expected one pairing link line <origin>/#pair=<token>`.
   Input typed or pasted at a program's prompt is not shell input and is
   not written to shell history. After a
   successful pairing the dialog says the node is paired and waits for
   approval, and the node appears as "Pending approval" in the screen
   panel, where its scopes are approved.
4. **Default state path.** When `CROFFLE_NODE_STATE` is unset,
   `croffle-node pair` and `croffle-node run` use:

   | OS | State file |
   |---|---|
   | Linux and other Unix | `$XDG_CONFIG_HOME/croffle/node.state` if `XDG_CONFIG_HOME` is an absolute path, otherwise `$HOME/.config/croffle/node.state` |
   | macOS | `$HOME/Library/Application Support/croffle/node.state` |
   | Windows | `%LOCALAPPDATA%\croffle\node.state` |

   An empty variable counts as unset; an empty or relative
   `XDG_CONFIG_HOME` is ignored, as the XDG specification requires, and
   macOS ignores `XDG_CONFIG_HOME`. The base (`XDG_CONFIG_HOME`, `HOME`,
   or `LOCALAPPDATA`) must exist. `pair` creates the missing directories
   below it (for example `.config` and `croffle`), with mode 0700 on Unix
   (the `croffle` directory is set to 0700 explicitly after creation);
   `run` never creates directories. An existing `croffle` directory must
   be a real directory, not a symbolic link or a file. On Windows, without
   unsafe code, the node runs a fixed script in the system Windows
   PowerShell (`%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe
   -NoLogo -NoProfile -NonInteractive -EncodedCommand`) using .NET
   `System.Security.AccessControl`; the path reaches the script only
   through an environment variable, never as code. `pair` creates
   `%LOCALAPPDATA%\croffle` with a protected access list (no inheritance)
   owned by the current user, which alone has full control; the state
   file inherits it. On `pair` and `run`, every existing state directory
   (default or override) and state file is checked: reparse points
   (symbolic links, junctions, and others) are refused; the owner must be
   the current user, `SYSTEM`, or `Administrators`, and allow entries may
   name only those. If Windows PowerShell is missing or restricted
   (constrained language mode) the node fails closed. Every existing
   check stays: the directory must not be writable by group or others
   (Unix); `pair` refuses an existing state file and creates the new one
   atomically with mode 0600 through a hard link, never replacing a file;
   `run` refuses a symbolic link, a non-regular file, any group or other
   permission bits, and anything larger than 4 KiB. There is still no
   check of the owning user. `CROFFLE_NODE_STATE` (non-empty, an
   absolute file path) still overrides the default; its directory must
   already exist and is never created. On success `pair` prints `paired
   node <id> with <origin>; approve it in the app before it can act` and
   `state saved in <path>`.

   `croffle-node run` still requires `CROFFLE_NODE_ROOT`, the existing
   directory its shell and file tools act in, on purpose: the operator
   chooses what those tools touch. Scopes still default to
   `shell,files`.

   Errors start with `croffle-node: ` and name the next step, and every
   state file error ends with ` (state file <path>)`:

   | Situation | Message |
   |---|---|
   | No absolute `HOME` (Windows: `LOCALAPPDATA`) | `HOME is not set to an absolute path, so there is no default state file; set CROFFLE_NODE_STATE to an absolute file path` |
   | Base directory missing | `<base> does not exist; create it or set CROFFLE_NODE_STATE to an absolute file path` |
   | `croffle` is a link or a file | `<dir> must be a directory, not a link or a file; move it away or set CROFFLE_NODE_STATE to another absolute file path` |
   | Already paired | ``this node is already paired; to pair it again, remove the node in the app, delete the state file, and run `croffle-node pair` `` |
   | Link refused (401) | `the pairing link is invalid, expired, already used, or not for a node; create a new node link in the app and try again` |
   | `run` before `pair` | ``no state file; pair first with `croffle-node pair` `` |
   | `run` without a root | `CROFFLE_NODE_ROOT is not set: set it to the absolute path of an existing directory the node may work in (its shell and file tools act there), for example a new empty folder` |
   | Windows: link or junction | `the state file and its directory must not be links or junctions` |
   | Windows: other owner or entries | `the state file and its directory must be accessible only by your user (SYSTEM and Administrators may stay); remove the other entries under Properties > Security, or move it away` |
   | Windows: PowerShell unusable | `could not set or verify the owner-only access list with Windows PowerShell, which must be available in full language mode` |
5. **Engine operator commands.** `croffle-engine pair <device|node>
   [ORIGIN]` defaults `ORIGIN` to `http://localhost:8080`, the address the
   Compose stack publishes, and prints only the link on stdout with a
   next-step hint on stderr. `croffle-engine import` is gone
   ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)) and
   exits 2 with a pointer to the in-app AI login. `DATABASE_URL` has no
   default; when it is missing every operator command prints the error
   and a `next:` line naming
   `docker compose exec engine croffle-engine <command>`.
6. **Recovery.** `pair` never overwrites a pairing. To re-pair a node:
   remove the old node in the app (or `croffle-engine revoke <ID>`, with
   `croffle-engine devices` to find the ID), delete the state file at
   the path the error names, and pair again with a fresh link. A lost or
   deleted state file cannot be recovered; the node is paired again and
   the old node revoked. A link that is invalid, expired, used, or for a
   device is refused with one message; a device link stays unused; the
   dialog's "New link" issues another. A state file found at a path the
   user did not expect is located by the ` (state file <path>)` suffix
   of every error, or by `state saved in <path>` after pairing.
7. **End-to-end check.** The browser E2E opens the dialog, obtains the
   link from the app, pairs a real `croffle-node` with `HOME` pointed at a
   temporary directory and neither `CROFFLE_NODE_STATE` nor
   `XDG_CONFIG_HOME` set, checks the default path and its 0700/0600
   modes, approves the node in the app, and runs it.

## Alternatives considered

- **Link inserted literally in the one-liner** (the owner's wording).
  Rejected: the token would be in shell history, which survives the
  pairing and may be synced or backed up, and in the process list if
  passed as an argument. Five-minute single use limits but does not
  remove the exposure: history written before the run still holds a
  token that an attacker who reads it first can redeem.
- **Command substitution** (`croffle-node pair "$(pbpaste)"` or
  `--link $(…)`). Rejected: the token becomes an argument visible to
  other local users, and it is shell text that some shells log.
- **Leading-space or history-off tricks** (`HISTCONTROL=ignorespace`,
  `Set-PSReadLineOption -HistorySaveStyle SaveNothing`). Rejected: they
  depend on per-user shell settings the app cannot see; PowerShell and
  zsh ignore the bash convention by default.
- **Short-code or polling pairing** (the node shows a code, the app
  confirms it). Not evaluated in depth: it needs a new unauthenticated
  engine endpoint for pending nodes and more protocol; it may replace
  the clipboard step later.
- **Published node binaries with a download one-liner.** Not chosen:
  croffle publishes no binaries yet, and piping a downloaded script into
  a shell is already ruled out in the README. Building from a trusted
  checkout keeps the supply chain to the user's own clone.
- **Keep `CROFFLE_NODE_STATE` required.** Rejected by the owner.

## Consequences

- A first node pairing from the app is one dialog: paste the line, copy
  the link, press Enter, approve. The operator CLI path still works.
- **Clipboard exposure.** The link stays in the clipboard, and in any
  clipboard history or sync (for example Windows clipboard history,
  desktop clipboard managers, or a shared clipboard with a remote
  desktop), until it is overwritten. Any program on that desktop can
  read it. Single use and the five-minute lifetime bound the window;
  nothing clears the clipboard afterwards.
- **Clipboard substitution.** Whatever is in the clipboard when Enter is
  pressed is what the node redeems. A link replaced by another engine's
  link pairs the node with that engine, which could then use the scopes
  the node offers (`shell` and `files` by default). `croffle-node pair`
  prints `paired node <id> with <origin>`; a user who sees a different
  origin deletes the state file. This is the same trust the earlier
  paste-on-stdin flow placed in the user's own clipboard.
- **Install time against link lifetime.** The first
  `cargo install --locked --path node` compiles the node and can take
  longer than five minutes; the clipboard is read only after the build,
  so the link may have expired by then. The user then presses "New
  link", "Copy link", and runs the pair-only line.
  The build also needs a Rust toolchain and, for the first fetch,
  network access to crates.io.
- **Loopback origins.** A link built from an app opened at
  `http://localhost:8080` (or `127.x`, `[::1]`) points the node at its
  own loopback; it works only for a node on the same computer, and the
  dialog says so. A node elsewhere needs the app opened at an address it
  can reach (a trusted LAN address or `https`), per
  [0015](0015-local-network-transport-and-ingress.md).
- **Echo at the prompt.** The terminal prompt shows the pasted link, so
  it can remain in terminal scrollback, a terminal session log, or a
  screen recording until the terminal is cleared; it is single use and
  short-lived. Shell history is not involved.
- **Windows permissions.** Setting and checking the access list depends
  on the system Windows PowerShell in full language mode; machines that
  remove it or enforce constrained language mode (for example under
  application control policies) cannot pair or run the node until an
  administrator allows it. `SYSTEM` and `Administrators` may keep access.
  Unix does not check the owning user.
- **Per-user state.** The default path ties a node to one OS user; a
  service or a second user needs `CROFFLE_NODE_STATE`. The state file
  holds the node key unencrypted at mode 0600, as before; there is no
  key rotation (CONTEXT, "Node key rotation").
- **Unverified.** Nothing on Windows or macOS has run in this unit of
  work: the Windows access-list script (only its encoding has a unit
  test; CI is Linux only), the PowerShell pipe
  (encoding and line ending of `Get-Clipboard` into a native program in
  Windows PowerShell 5.1 and PowerShell 7), `pbpaste`, and the macOS
  default path. On Linux, `wl-paste`, `xclip`, `xsel`, and a remote SSH
  session are untested; the E2E feeds the link through a pipe from the
  test, not a real clipboard.

## Open questions

- Whether the owner accepts the clipboard pipe and terminal prompt in
  place of a link inserted in the command (`croffle-questions.md` item
  32).
- Whether calling Windows PowerShell for the access list is acceptable,
  or the node should use the Windows API directly (a dependency and,
  without a safe wrapper, unsafe code).
- Whether node binaries are ever published, which would change the
  install step.
- Whether pairing should move to a code-confirmation flow that needs no
  clipboard.
