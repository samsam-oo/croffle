# AI engines: Codex and Claude Code

How the engine talks to the Codex CLI and Claude Code, how an operator
signs accounts in and upgrades an existing stack, and how to check a real
CLI by hand. The decisions behind this are in
[ADR 0021](adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)
and, for signing in from chat,
[ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md) (both proposed); the
security boundaries and risks are in
[docs/security.md](security.md#m6-ai-clis-and-accounts).

**Status.** Every automated test runs against fake CLI programs that
speak the same protocols. Since M7, the
[sign-in start check](#real-sign-in-start-check-script) can start and
cancel the real pinned logins in a locally built image, without signing
in. It is manual; on 2026-12-20 it passed once against the M7 engine
image built from this source (both CLIs' prompts, retries, cleanup, and
leak scans; see the script section). No real Codex
or Claude Code sign-in has been completed, and no real chat, rate limit,
or quota error has been run as part of this work, so everything after
the sign-in prompt is unverified until the
[manual check](#manual-real-cli-check) below has been done.

## How it works

- **Through the CLI only.** croffle never reads, imports, or copies a
  credential. Each account signs in with the CLI's own login command, run
  by the engine, and the CLI keeps its login in its own config directory:
  `CODEX_HOME` for Codex, `CLAUDE_CONFIG_DIR` for Claude Code.
- **One directory per account.** Every account gets a profile directory
  with a random 32-character hexadecimal name (never derived from what you
  type), mode `0700`, under `CROFFLE_AI_HOME`. In Docker that is
  `/var/lib/croffle/ai` on its own named volume. Any number of accounts
  per provider can exist side by side; each login, status check, and run
  uses only its own directory. The CLI starts in a cleared environment
  that holds only `PATH`, `HOME` and `TMPDIR` inside the profile, the
  config directory variable, `BROWSER=true` (it never opens a browser),
  `NO_COLOR=1`, and for Claude Code `DISABLE_AUTOUPDATER=1` and
  `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`; its working directory is
  an empty, read-only `work` directory outside every profile. A chat run
  (never a login or status check) also gets the
  [channel helper](#channel-tools) variables.
- **Metadata only in PostgreSQL.** The database holds the provider, your
  account name, the directory name, the sign-in status, the time of the
  last check, and an account label (an email or user name) only when the
  CLI reports one in a form the engine can parse safely. No token, OAuth
  value, `auth.json` content, or API key is ever stored in the database,
  an event, or a log.
- **Per-bot choice in the database.** Accounts are rows of
  `croffle.ai_accounts`; provider session IDs per chat and account are in
  `croffle.ai_sessions`. Each bot's provider (`echo`, `codex`, or
  `claude`), optional model, and ordered account list are the setting
  `bot.<id>.ai` in `croffle.settings`, changed at runtime in the app and
  announced as a `settings_changed` event. A bot without its own setting
  uses the default provider (`ai.default`), its CLI's default model, and
  every account of that provider. `CROFFLE_AI` only sets `ai.default`
  when none is stored; after that it is ignored.
- **Streaming.** Replies arrive as events in the shared event log while
  they are written, so every paired device sees them live and a
  reconnecting device catches up from its cursor. The provider's session
  ID is stored per chat and account and resumed on the next turn.
- **Tools.** The CLIs get no shell, file, or other built-in tool on the
  engine. Their only tool is croffle's own, which carries one node command
  (`/run`, `/read`, `/write`, `/computer`) through the same risk
  classifier and approval rules as a command typed in chat, or one
  [channel action](#channel-tools).

### Protocols

Pinned versions: Codex CLI 0.179.0 and Claude Code 2.1.352
(`deploy/engine.Dockerfile`; the build also fails if a pinned CLI lacks a
flag or method listed here). The flags and the signed-out behavior below
were checked against those releases without an account; the signed-in
output of every command is unverified. That M6 check missed the sign-in
link the pinned Claude Code prints and Codex's need for an existing
config directory, so M6's in-app Claude login could never show its
link and a Codex login could fail before its prompt; both were found
by running the pinned login commands in a
development container without credentials and are fixed in M7
([ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md) item 7).

- **Codex login**: `codex login --device-auth` prints a link
  (`https://auth.openai.com/codex/device`) and a one-time code, and
  replaces any existing login in that account's directory. It fails
  with "path does not exist" unless `CODEX_HOME` already exists, so the
  engine creates the `0700` profile directory before it starts the
  login. Status is
  `codex login status` ("Logged in using ChatGPT" or "Not logged in"),
  which reports no account label; a Codex account's email appears only
  after its first chat run, from `account/read`.
- **Claude Code login**: `claude auth login --claudeai` (subscription
  login) prints a sign-in link on `https://claude.ai/oauth/authorize`
  whose query is one opaque base64url-like value (45 to 65 characters
  in the runs so far, with no `=`, `&`, or `redirect_uri`), and then a
  prompt to paste the code from that page, which it reads on stdin.
  The engine still accepts the M6 pages
  `claude.com/cai/oauth/authorize` and
  `platform.claude.com/oauth/authorize`, but only with the official
  manual callback (the exact rules are in
  [security.md](security.md#m6-ai-clis-and-accounts)).
  Status is `claude auth status --json` (`"loggedIn": false` when
  signed out).
- **Codex chat**: `codex app-server`, JSON-RPC over stdio. The engine
  reads the account with `account/read` first (a signed-out turn would
  otherwise retry the network indefinitely), starts or resumes a thread,
  starts a turn, and streams `item/agentMessage/delta` notifications.
  croffle's tool is a dynamic tool (`item/tool/call`); threads use the
  read-only sandbox and the `never` approval policy, no turn has an
  execution environment, and approval and elicitation requests are
  refused. The shell tool, unified exec, and other optional features
  are disabled by flag, but the code-mode host stays on: the pinned
  Codex offers dynamic tools only inside its code-mode `exec` tool, an
  isolated JavaScript dispatcher that calls `tools.croffle({action})`.
  The thread config turns web search, sub-agents, and model listing
  off; code mode, a clock, and a few message and wait tools remain, so
  this is a restricted configuration, not a hard sandbox. A thread keeps the
  code-mode setting it was created with, so a Codex bot used with an
  engine built before this fix cannot call `croffle` even after the
  upgrade; use a new bot for it.
- **Claude Code chat**: one `claude -p --verbose --input-format
  stream-json --output-format stream-json --include-partial-messages`
  process per turn, with `--setting-sources=`, `--disable-slash-commands`,
  `--permission-mode=dontAsk`, built-in tools off (`--tools=`),
  `--strict-mcp-config`, and croffle's tool served over the stream-json
  control channel as `mcp__croffle__croffle`, the only allowed tool;
  the next turn adds `--resume <session id>`. The engine never uses the
  Agent SDK.

### Channel tools

Posting to and reading from a linked Slack, Discord, or Telegram room is
for the agent, not for you: `/say` and `/react` typed in the app are
plain chat text for the bot. During a reply the agent can use:

| croffle tool action | Helper command | Effect |
| --- | --- | --- |
| `/say <platform> <text>` | `croffle channel say <platform> '<text>'` | post plain text to the linked room |
| `/react <platform> <message-id> <emoji>` | `croffle channel react <platform> <message-id> <emoji>` | react to a message received from that room |
| `/recent <platform>` | `croffle channel recent <platform>` | up to the last 10 messages received in the currently linked room and stored in this bot's conversation |

`<platform>` is `slack`, `discord`, or `telegram`. The vendor CLIs' own
shell tools stay off, so the agents normally use the croffle tool; the
helper offers the same actions as a program for a CLI that can run one.

The helper `croffle` is installed next to `croffle-engine`
(`/usr/local/bin/croffle` in the image). For each account attempt of a
reply, the engine creates a `0700` directory `/tmp/croffle-<random>`
holding the socket `s` and a `bin/croffle` link put first on the CLI's
`PATH`, and sets `CROFFLE_HELPER_SOCKET`, `CROFFLE_HELPER_TOKEN` (a fresh
random 256-bit credential, kept only in engine memory and that CLI's
environment, never stored or logged), `CROFFLE_HELPER_BOT`, and
`CROFFLE_HELPER_SESSION`. The credential works only for that bot and
chat, and the directory is removed when the attempt ends, so a fallback
attempt gets a new one. Each request is one JSON line of at most 32 KiB;
an attempt allows at most 4 requests at once and 256 in total, and only
the engine's own user may connect.

The helper prints the result on standard output and exits `0`; `say`
and `react` wait while an approval is pending. Errors go to standard
error with nothing on standard output:

| Exit | Message | Cause |
| --- | --- | --- |
| 2 | `usage: croffle channel say <platform> <text> \| …` | malformed command; nothing sent |
| 1 | `croffle: not inside a croffle AI turn` | run outside a reply |
| 1 | `croffle: the AI turn has ended or the engine is unreachable` | the attempt ended |
| 1 | `croffle: refused: <code>` | `unauthorized` (wrong or stale credential), `forbidden` (wrong bot or chat, or approval denied), `conflict` (the reply no longer runs), `limited` (request cap), `invalid`, `unavailable` |

Both paths end in the same checks: a post that looks sensitive waits for
an approval in the app, bound to the room linked at request time; others
go out directly. `/recent` starts with a line marking the data as untrusted,
followed by one line of JSON (`{"platform":…,"messages":[{"id":…,"text":…,"cut":…}]}`,
oldest first, each text at most 2000 bytes); it is never stored as an
event. Received messages go to the default bot's conversation, so other
bots get none, and messages received before the M6 upgrade are left
out. Text from a room can never authorize anything.

### Limits

- A reply ends with a failure when its CLI is silent for 2 minutes or
  one account's attempt runs longer than 1 hour; time spent waiting for
  an approval does not count as silence. There is no size cap below 4 MiB
  per reply; long replies are stored as several events.
- Each bot's conversation runs one reply at a time; different bots run
  in parallel, with no engine-wide limit.
- **Fallback.** Before each account the engine asks its CLI whether it is
  signed in and skips it if not. When an account fails with an auth
  error, a rate or quota limit, or a protocol error before it has
  produced any text or tool call, the engine moves to the next account in
  the bot's order and records an `ai_fallback` event. Once the reply has
  started, a tool was called, or the CLI timed out, a failure ends the
  turn: the engine never retries after possible side effects, so a partly
  answered turn is not continued on another account.
- **Order.** The first account in a bot's order must belong to the bot's
  provider; later ones may belong to either provider. The model applies
  only to the bot's provider; an account of the other provider runs with
  its CLI's default model. An empty order means every account of the
  bot's provider, oldest first. `echo` takes no model and no accounts.

### Without Docker

`cargo run -p croffle-engine` finds `codex` and `claude` through absolute
`PATH` entries of the engine's own environment; install them yourself
from the official sources. No CLI is needed to start. Profiles live under
`CROFFLE_AI_HOME` (must be an absolute path), else
`$XDG_DATA_HOME/croffle/ai`, else `$HOME/.local/share/croffle/ai`, else
`.croffle-ai` in the current directory. Nothing is created until an
account is first used. The engine refuses to run an account when that
directory or a profile is a symlink or readable by group or others, or
when its `work` directory is not empty.

## Licensing

The Codex CLI is Apache-2.0 and bundles third-party components; Claude
Code is proprietary. croffle does not redistribute either: the engine
image is built on your own machine, and the build downloads the pinned
official releases there and verifies them (Codex against pinned SHA-256
digests, Claude Code against Anthropic's signed release manifest). Both
are installed by default; set `INSTALL_CODEX_CLI=0` or
`INSTALL_CLAUDE_CLI=0` in `.env` to leave one out. **Never push, publish,
or share an engine image built with either CLI.** Using an account is
subject to its provider's terms; that remains the operator's
responsibility. The VM image definition does not include the CLIs.

## Network and storage trade-offs

- **Outbound network is on by default.** The CLIs need the providers'
  APIs, so the engine has an outbound network in `deploy/compose.yaml`.
  That also lets the engine, and any CLI it runs, reach whatever the
  Docker host can reach, including your LAN and the host itself. Docker
  does not filter this; see [Restricting egress](#restricting-egress).
- **No egress.** For an engine without outbound access (then only `echo`
  works, and no channel, push, or report endpoint), use the isolation
  override `deploy/compose.isolated.yaml`. It changes the engine's network,
  so stop the stack first when switching either way (volumes are kept), and
  pass the file on every later command:

  ```sh
  docker compose --env-file .env -f deploy/compose.yaml down
  docker compose --env-file .env -f deploy/compose.yaml \
    -f deploy/compose.isolated.yaml up -d
  ```
- **The AI volume holds credentials.** The named volume `ai-profiles`
  (`croffle_ai-profiles` in Docker), mounted at `/var/lib/croffle/ai`,
  holds every account's login. Treat it like a password store: anyone who
  can read the volume or `docker cp` from the engine container can act as
  your accounts. croffle does not encrypt it. Back it up only where you
  would keep the accounts' passwords; a database backup contains no
  credentials. `docker compose down -v` deletes the volume and with it
  every login.
- **Isolation between accounts** is by directory and environment, not by
  user: all CLIs run as the engine's user, so a CLI that ignores its
  config directory could read another account's directory on the same
  volume. The engine never passes one account's directory to another
  account's process, and removing an account deletes its directory before
  its database row.

### Restricting egress

croffle does not filter outbound traffic inside the stack (that would need
a privileged proxy or sidecar). On a Linux host with Docker's iptables
integration you can reject the engine's traffic to private and link-local
ranges in Docker's `DOCKER-USER` chain. This is a recipe, not something
croffle sets up or has tested on your host.

First set `BLOCKED_NETS` yourself to the space-separated CIDR ranges the
engine must not reach: typically the three private ranges of RFC 1918,
the IPv4 link-local range of RFC 3927, the shared address space of
RFC 6598, and any other network of yours. The recipe stops if it is
unset:

```sh
: "${BLOCKED_NETS:?set BLOCKED_NETS to the CIDR ranges to block}"
subnet=$(docker network inspect croffle_egress --format '{{(index .IPAM.Config 0).Subnet}}')
for net in $BLOCKED_NETS; do
  sudo iptables -I DOCKER-USER -s "$subnet" -d "$net" -j REJECT
done
# Services on the Docker host itself go through INPUT, not DOCKER-USER.
sudo iptables -I INPUT -s "$subnet" -j REJECT
# Only if your DNS resolver is on the LAN (Docker's embedded DNS forwards
# queries from the container). Run these after the rules above: -I inserts
# at the top, so they then come before the rejects.
sudo iptables -I DOCKER-USER -s "$subnet" -d <DNS_IP> -p udp --dport 53 -j RETURN
sudo iptables -I DOCKER-USER -s "$subnet" -d <DNS_IP> -p tcp --dport 53 -j RETURN
```

Limits: the rules are not persistent, and the subnet can change whenever
the network is recreated (`down` then `up`), so apply them again after
every reboot or network recreation.
If the resolver runs on the Docker host itself, the `INPUT` rule blocks
it too; allow port 53 to that address in `INPUT` the same way. IPv6 is
not enabled on the network.

## Upgrading an existing stack

**Warning: the upgrade deletes stored AI credentials.** The migration
`0009_ai_profiles.sql` drops the `croffle.accounts` table, so every
account imported with the former `croffle-engine import` is gone and
cannot be restored by croffle; sign each account in again in the app
afterwards. `croffle-engine import`, `CROFFLE_ACCOUNT_KEY`, and
`CROFFLE_AI_RUNTIME_DIR` no longer exist (leftovers in `.env` are ignored;
delete them). `0010_settings.sql` moves the telemetry answer into the new
settings table and keeps it. `0011_channel_event.sql` denies every
still-pending `/say` or `/react` approval typed by a user before the
upgrade (`approval_denied` with `expired`); nothing is sent. Migrations
run when the engine starts and cannot be undone by croffle.

From the repository root, with the stack's `.env`:

```sh
dc() { docker compose --env-file .env -f deploy/compose.yaml "$@"; }
pg() { dc exec -T postgres sh -c 'export PGPASSWORD="$POSTGRES_PASSWORD"; exec "$@"' sh "$@"; }
# 1. Optional backup. It still contains the sealed credentials of the old
#    accounts table: keep it private, and delete it once you no longer need it.
pg pg_dump --username=postgres --dbname=croffle --format=custom > croffle-before-m6.dump
# 2. Update the checkout, then edit .env: delete CROFFLE_ACCOUNT_KEY and
#    compare the rest with .env.example (INSTALL_* now default to 1).
git pull --ff-only
# 3. Build first (needs network: downloads the pinned CLIs and verifies them),
#    then recreate the stack; `down` replaces the old networks, volumes stay.
dc build engine
dc down
dc up -d
curl http://localhost:8080/healthz
```

The former `deploy/compose.egress.yaml` is gone because egress is now the
default: drop `-f deploy/compose.egress.yaml` from your commands, or the
command fails. On the first start after the upgrade the engine stores
the current `CROFFLE_AI` (default `echo`) once as the default provider;
from then on the provider is chosen per bot in the app, and changing
`CROFFLE_AI` has no effect.

## Accounts and bots in the app

Everything here needs an active paired device. A sign-in prompt (link
and code) is shown only on the device that started it, is never stored,
and expires after 10 minutes. The decisions behind the chat flow are in
[ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md) (proposed).

### Connect AI from chat

1. **First run.** After pairing, a "Getting started" hint says that bots
   only echo your messages until you connect an AI. "Show Connect AI"
   opens the chat (on a phone), "Not now" hides the hint on this page.
   It stays away once any account on the engine is signed in.
2. **Connect AI.** While the active bot uses Echo, or no signed-in
   account of its own provider would answer it, the chat shows a
   "Connect AI" card with "Sign in with Claude" and "Sign in with
   ChatGPT (Codex)" (when a fallback account of the other provider
   answers meanwhile, the card says so: "For now <name> answers as a
   fallback."). One tap creates a new account named "Claude 1" or
   "ChatGPT 1" (the next free number; rename it later in Settings) and
   opens the sign-in dialog; there is no form to fill. The card may
   also offer "Sign in <name> again" for a signed-out account of the
   bot, and up to two "Use <name>" buttons for signed-in accounts, which
   switch this bot to one; "More accounts" opens the header menu below.
3. **Sign in.** Press "Open sign-in page" (a new tab) and sign in there;
   the same link is shown as selectable text under "Sign-in link". For
   ChatGPT (Codex), enter the "Code to enter" from the dialog on that
   page. For Claude, the page shows a code after you sign in: paste it
   into "Code from the sign-in page" and press "Submit code". "Copy link"
   and "Copy code" appear only where the browser offers the clipboard
   (HTTPS or `localhost`); on a plain-HTTP LAN address (iOS Safari, for
   example) tap the link or the code to select it and copy it with your
   device's menu. The dialog asks the
   engine for progress on its own and ends with "Claude is connected" or
   "ChatGPT is connected"; press "Done".
4. **Cancel, retry, errors.** "Cancel sign-in" stops the CLI. For an
   account that has never been signed in, the engine deletes its profile
   directory before it answers (also when a sign-in fails, expires, or
   its device is revoked; if a reply or check is still using the account
   after 30 s, the directory stays), and "Try again" starts over with the
   same account; closing the dialog before a successful sign-in then
   deletes the account the dialog created, so an abandoned one-tap
   sign-in leaves nothing behind. It deletes the account only when the
   engine confirmed that it never signed in (the sign-in ended as
   failed, for example on a cancel or a refused code, a later check
   found it signed out, or the start was refused). If that cannot be
   confirmed (the engine is unreachable or a check fails), the dialog
   keeps the account, says so ("… The new account was kept in Settings,
   where you can check or remove it. Close again to leave it as it
   is."), and closes on the next "Close" (for an existing account it
   shows only the reason and "Close again to leave it as it is."); if
   deleting fails, it says "Could not delete the new account. It stays
   in Settings, where you can remove it." A "Cancel sign-in" the engine
   cannot confirm shows "The engine is unavailable right now. The
   sign-in ends by itself." (after at most 10 minutes). If the sign-in
   had finished unseen, for example while the page slept, closing shows
   the success state and "Done" instead. An
   existing account signed in again ("Sign in" on its row) is never
   deleted and keeps its files if it was ever signed in (see the re-login note
   under [Settings](#settings--ai-engines)). If
   the sign-in finished just before the cancel reached the engine, it
   stays connected. "Sign-in failed. Try again." means the CLI's sign-in
   ended without success, a wrong Claude code included; "The sign-in tool
   is not available on this engine right now." means the engine cannot
   start that CLI, for example because the image was built without it.
5. **Which AI answers afterwards.** On a fresh engine, the first
   successful sign-in also switches the default provider (`ai.default`)
   from Echo to the new account's provider, but only if nobody has chosen
   anything yet: no account on the engine was ever signed in before, the
   default is still the Echo the engine started with (not saved by a
   device), and the bot you signed in from has no own AI choice. The chat
   then says "<Bot> now answers with <name>.", and every device receives
   a `settings_changed` event. In every other case nothing changes on its
   own: the chat says "<Bot> keeps its saved AI: …" and offers "Use <name>
   for <Bot>". That first sign-in is the only chance: if it does not
   switch (because a choice existed, or the sign-in came from an API
   client that sent no bot), later sign-ins never do. "Check" and
   replies never switch anything (if they are the first to find an
   account signed in, they use up the chance), and an engine upgraded
   from M6 with an account already signed in never switches
   automatically. The success message appears only on the device that
   signed in; neither it nor the hint is stored.
6. **Header and quick switch.** The chat header always shows "AI for
   <Bot>: …", for example "Echo (test)", "Claude Code · Claude 1", or
   "Codex · not signed in" (the first signed-in account in the bot's
   order is the one that answers). Pressing it opens "AI for <Bot>":
   choose "Echo (test)" or any signed-in account to save that choice for
   this bot only (an account of the same provider keeps the model and the
   fallback order with the pick moved first; another provider starts
   with its default model and only that account), sign a signed-out
   account of the bot's provider in again under "Signed out", or start
   "Add Claude account" or "Add ChatGPT (Codex) account" under "Add
   another account".

### Settings → AI engines

Settings stays the full manager; changes made there also update the
chat's card and header.

1. **Add an account.** Under "Accounts", choose the "Provider of the new
   account" (Codex or Claude Code), enter an "Account name" (1 to 48
   letters, digits, spaces, `-`, `_`, `.`), and press "Add and sign in".
   That opens the same sign-in dialog as the chat, which creates the
   account; closing it before a successful sign-in deletes that new
   account again, as in the chat (step 4 above). "Sign in" on an
   account row starts a sign-in for an existing account and never
   deletes it.
2. **Rename.** "Rename" on a row asks for a "New name" (same rules) and
   "Save name" confirms with "Renamed to <name>.". Renaming works while
   the account is in use and changes nothing else.
3. **Check.** "Check" asks the CLI again; the row shows "Signed in",
   "Signed out", or "Not checked", plus the account email when the CLI
   reports one (Claude Code on sign-in or check, Codex only after its
   first chat run; cleared on sign-out). A signed-out account is
   skipped.
4. **Choose per bot.** Under "Bot AI", pick the "Bot", the "Provider"
   ("Echo (test)", "Codex", or "Claude Code"), fill "Model (optional)"
   if needed, and tick "Accounts in order", using the "Move … up" and
   "Move … down" buttons for the fallback order; with none ticked, every
   account of the provider is tried, oldest first. "Save AI choice"
   stores it for that bot only ("Saved."); "Discard changes" drops
   unsaved edits.
5. **Remove.** "Remove" asks "Remove <name>? Its sign-in files are
   deleted from the engine." ("Remove account" or "Keep") and then deletes the
   account's directory, then its row. A bot whose explicit order loses
   its last account switches to `echo` rather than silently using every
   other account. Removal is refused while the account is in use (a
   reply, check, or sign-in); try again once it is idle. If the directory
   cannot be deleted, the row stays so the files are not orphaned.

**Re-login note.** Starting a sign-in marks the account signed out
until the next check or reply, and while it runs "Check" answers that
the account is busy and replies skip it. croffle deletes nothing from an
account that was ever signed in, but the pinned Codex is believed to
clear an existing login as soon as a new device sign-in starts (not
observed in a run), so a cancelled or failed Codex re-login may leave
the account signed out; sign it in again.

## Expected events

Every turn writes events to `croffle.events`, which every device receives:

| Kind | Text | When |
| --- | --- | --- |
| `user` | your message | you send |
| `ai_started` | empty | the turn starts; its cursor identifies the turn |
| `ai_fallback` | `codex:<id>` or `claude:<id>` | the engine moves to the next account |
| `ai_delta` | a piece of the reply (≤ 16 KiB) | while the CLI writes |
| `assistant_part` | a 16 KiB slice of the final reply | only for replies over 16 KiB |
| `assistant` | the last slice of the reply | the turn finished |
| `ai_cancelled` | empty | a device pressed "Stop" |
| `ai_failed` | empty or a code such as `limited`, `unauthorized`, `unavailable` | the turn failed |

`assistant_part` events followed by the `assistant` event together are
exactly the full reply, committed at once. A turn ends with exactly one
of `assistant`, `ai_cancelled`, or `ai_failed`. `ai_failed` codes:
`unavailable` (the CLI crashed, broke the protocol, was idle for 2
minutes, ran for 1 hour, or the engine restarted during the turn),
`unauthorized` (no signed-in account in the order, or the device was
revoked), `limited` (every account rate limited or out of quota, or the
4 MiB reply budget was reached); `invalid`, `forbidden`, and `conflict`
are rare.

croffle tool calls interleave with these:

| Kind | Text | When |
| --- | --- | --- |
| `ai_tool` | the exact command | a command the classifier does not mark risky |
| `approval_requested` | the exact command | a risky command; waits for a device |
| `approval_approved`, `approval_denied` | | the decision; `approval_denied` with `expired` when the turn ended first |
| `result` | the node's output | the command ran |
| `error` | a fault code | the command failed |

The CLI gets the node's output, or only the fault code: `forbidden`
(denied, or `/say` and `/react`, which the AI cannot use), `unavailable`
(no node or node offline), `invalid` (malformed, or credential-shaped
command or output), `conflict` (the turn was cancelled or replaced), or
`unauthorized` (device revoked).

## Real sign-in start check (script)

`scripts/check-ai-login.mjs` checks that the real sign-in *starts* with
the pinned CLIs, without signing anything in. It is not part of
`pnpm quality`: it needs Linux, rootful Docker with BuildKit, Node 24,
the PostgreSQL server binaries (found like the quality runner's, or
set `PG_BINDIR`), and network access (the image build downloads and
verifies the pinned CLIs, and the Codex sign-in asks OpenAI for a
device code). Run it from the repository root as your normal user; it
takes a few minutes with a warm build cache and longer from a cold one:

```sh
node scripts/check-ai-login.mjs                 # build the image from this checkout
node scripts/check-ai-login.mjs --image <REF>   # or use an existing local engine image
```

With `--image` it checks that image, not necessarily the current source.

Without `--image` it builds `deploy/engine.Dockerfile` into a unique
local tag and removes it at the end (`--keep-image` keeps it). Everything
else is throwaway: a PostgreSQL cluster on a Unix socket only, an AI
home, and one read-only engine container without capabilities,
published on `127.0.0.1` only, all under a fresh `0700` directory that is
deleted at the end, also after a failure or Ctrl-C. It does not read
`.env`, and it touches no existing container, volume, or network.

It pairs two devices, creates the accounts "Claude 1" (Claude Code) and
"ChatGPT 1" (Codex), and for each starts the sign-in through
`POST /api/ai/login` (with the default bot), waits up to 60 s for the
prompt, and checks the link (an `https` page on one of the allowlisted
hosts and paths, without user information, port, or fragment) and, for
Codex, the device code's shape (Claude shows none); that the AI home and
the new profile directory are `0700` directories owned by the engine
user, the profile with a 32-character hexadecimal name; that the second
device can neither read nor take over the prompt; that `cancel` answers
without link or code and the directory is already gone (or empty) when
it answers, while the account stays listed and not signed in; and that
a second start and cancel work the same way. Then it
checks that the default bot still uses Echo with no `settings_changed`
event, and scans the database dump, the engine's output, the PostgreSQL
log, and the AI home's file names for every link, link query, and code
that was shown, the pairing token, the device keys, and
credential-shaped text (vendor key and token formats, JWTs, OAuth
parameter names, `Bearer` values, sign-in links). The engine container
runs as your user rather than the image's UID 65532, so the bind-mounted
directories need no ownership change. Links,
codes, tokens, and CLI output stay in memory and are never printed;
findings are reported as counts and labels. Exit status `0` means every
check passed, `1` a failed check, `2` a usage error.

**Result (2026-12-20, reported by the maintainer's run on the M7 image
built from this source):** passed for both CLIs, first start and retry:
Claude Code showed its `claude.ai` link with one opaque value and Codex
its device page and code; the profile directories were `0700`; the
second device was refused; `cancel` had removed the directory when it
answered; the database (events included), engine output, PostgreSQL
log, and profile file names held none of the shown values or
credential-shaped text; and the default bot stayed on Echo. No sign-in
was completed and no model was asked. Run it again after any change to
the pinned versions or the login code.

What it does not show: that a sign-in completes, that Claude's pasted
code is accepted, what the signed-in status reports, or anything about
replies. Those need the manual check below.

## Manual real-CLI check

Run this once per provider with a real account to replace "unverified"
with an observation. It uses only your own machine and accounts; do not
share the output of `docker compose config`, the volume, or the
sign-in link.

1. Build and start the stack (see the [README](../README.md#quick-start)):

   ```sh
   dc() { docker compose --env-file .env -f deploy/compose.yaml "$@"; }
   dc up -d --build
   dc exec engine croffle-engine pair device
   ```

   Open the printed link in a browser on the same machine.
2. On a fresh database, open the chat: expect the "Getting started"
   hint and the "Connect AI" card. Press "Sign in with ChatGPT (Codex)"
   and sign in (the link should be `https://auth.openai.com/codex/device`
   with a one-time code). Expect "ChatGPT is connected", the chat line
   "croffle now answers with ChatGPT 1.", and the header "AI for
   croffle: Codex · ChatGPT 1". Then use "Add Claude account" in that
   header menu and sign in (a `claude.ai` link, then paste the code the
   page shows into "Code from the sign-in page"). Expect "Claude is
   connected" and "croffle keeps its saved AI: …", because the first
   sign-in already happened. In **Settings → AI engines** rename the
   accounts to `codex-1` and `claude-1`, expect both rows to show "Signed
   in", and check that the link and code appear only on this device.
   Also start a third sign-in, press "Cancel sign-in", then close the
   dialog, and expect that account to disappear.
3. Under "Bot AI", choose the bot, provider "Codex", tick `codex-1`, and
   save. Send `Reply with the word ready.` in chat. Expect "Replying" and
   live text, then one final message.
4. Send a long request, for example `Count from 1 to 300, one number per
   line.`, and press "Stop" while it streams. Expect "Reply stopped by
   you".
5. Send `What word did you reply with first?` to check that the session
   is resumed.
6. Repeat 3 to 5 with provider "Claude Code" and `claude-1`.
7. Fallback: add a Codex account `codex-2`, press "Cancel sign-in" so it
   stays signed out, and save the bot with provider "Codex" and the order
   `codex-2`, `claude-1`. Send a message and expect "Switched to Claude
   account <id>" (`ai_fallback` with `claude:<id>`) and a reply from
   Claude Code. A real rate limit or exhausted quota cannot be forced; it
   stays unverified unless one happens.
8. With a paired node that has the `shell` scope (see the
   [README](../README.md#self-hosted-nodes)), ask `Use the croffle tool to
   run "ls" on the node.` and expect `ai_tool` and `result`, then ask for
   a risky one, for example `Use the croffle tool to run "rm -rf
   /tmp/croffle-check" on the node.`, and expect an approval request
   instead of a run; deny it and expect `approval_denied`.
9. Optional, with a linked channel (see the
   [README](../README.md#channels-ollo-login-and-telemetry-optional-mock-tested-only)):
   send a message in the room, then ask the bot `What was the last
   message in the Slack room?` and `Post "croffle check" to the Slack
   room.` Expect `ai_tool` and `result` events, the post in the room,
   and no event repeating the `/recent` output. Also type `/say slack
   hello` in the app yourself and expect it to reach the bot as plain
   text, not to be posted.
10. Inspect the events and confirm that the database holds no
    credential:

    ```sh
    pg() { dc exec -T postgres sh -c 'export PGPASSWORD="$POSTGRES_PASSWORD"; exec "$@"' sh "$@"; }
    pg psql --username=postgres --dbname=croffle --command="SELECT cursor, kind, bot_id, session_id, octet_length(text) AS bytes FROM croffle.events ORDER BY cursor DESC LIMIT 40"
    pg psql --username=postgres --dbname=croffle --command="SELECT id, provider, label, status, account_label, last_check FROM croffle.ai_accounts"
    pg psql --username=postgres --dbname=croffle --command="SELECT key, value FROM croffle.settings"
    pg pg_dump --username=postgres --dbname=croffle | grep -cE 'sk-ant-|eyJ[A-Za-z0-9_-]{20,}\.|refresh_token|access_token|id_token'
    ```

    Expect the event kinds from the tables above, `codex-1` and
    `claude-1` `signed_in` and `codex-2` `signed_out`, the bot's choice
    under `bot.<id>.ai`, and a count of `0`.
11. List the directories on the AI volume without extracting anything
    (the engine image has no shell). Expect one `0700` directory with a
    32-character hexadecimal name per account, owned by `65532`, plus
    `work`. The tar stream contains the credentials: only list it, never
    save or extract it.

    ```sh
    dc cp engine:/var/lib/croffle/ai - | tar -tvf - | grep -E '^d'
    ```

12. Save the bot with only `codex-1` again, remove `codex-2` in the
    app, and repeat step 11: its directory is gone.

Write down what you saw, including anything that differs from this
page; failures of the real CLIs are findings to report, not to hide.
