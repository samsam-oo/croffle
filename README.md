# croffle
Open-source bot platform: one engine, many computer-use nodes

croffle is a single-user bot platform built around one main engine that you
talk to, plus any number of nodes — computers the engine controls through
Computer Use. The core feature is watching each bot's browser or screen live
inside the app. You can self-host it or run it on OLLO cloud VMs.

## Status

Pre-alpha. Milestone M1 is a runnable skeleton: an engine with a `/healthz`
endpoint backed by PostgreSQL, a minimal offline node binary, a small
protobuf schema with Rust and TypeScript codegen, a static web shell with
light and dark themes, a local Docker Compose stack, and one quality runner.
Milestone M2 adds the engine core: pairing and device keys, one
conversation per bot shared by all paired devices over a WebSocket, chat
through an AI adapter, and approval of risky `/run`, `/write`, and
`/read` actions. Milestone M3 adds self-hosted nodes: a `croffle-node`
program you pair and start yourself, per-node scopes, shell, file, and
Computer Use actions, a screen relay, a checksum-verified installer, and
a VM image definition. Milestone M4 adds
the app: the engine serves the web client, which pairs, chats, approves
actions and nodes, shows a node's screen through noVNC, and lists and
revokes devices, plus a Tauri shell for one engine origin. Milestone M5
adds optional services whose external endpoints are all unset by
default: Slack, Discord, and Telegram channels that receive messages from
one linked room each and reply with `/say` and `/react`, a proposed OLLO
login and approval push interface, and telemetry and crash reporting,
preselected on but sent only after an explicit first-use answer and only
to an operator-set endpoint. The quality runner drives the web client in
headless Chromium against a local engine, node, and mock VNC server, and
tests the M5 services only against local
mocks: no real Slack, Discord, Telegram, OLLO, or report endpoint has
been called. Nothing has been tested on a real desktop, VM, or phone;
the native shell has not been bundled, and its release build has run
only on Linux under Xvfb with a throwaway Secret Service. Milestone M6
replaces the AI adapter: the locally built engine image contains the
Codex CLI and Claude Code, accounts sign in through the CLI itself from
the app's Settings (any number per provider), each bot picks its
provider, model, and account fallback order there, and replies stream
live to every device and can be stopped. The database keeps only
account metadata, never a token. Channel posts, reactions, and reading
a linked room become tools of the AI agent instead of commands you
type, and a node pairs from an "Add node" command in the app without
any environment variable. All of it is tested against fake CLI programs
only; no real Codex or Claude Code login or chat has been run (see
[docs/ai-engines.md](docs/ai-engines.md)). Milestone M7 makes signing
in part of the chat: a "Connect AI" card with one-tap "Sign in with
Claude" and "Sign in with ChatGPT (Codex)", one sign-in dialog shared
with Settings, an always-visible AI status with a quick switch, a
first-run hint, and a one-time switch of the default provider from Echo
to the first signed-in provider when nothing was chosen before. It also
fixes the login for the pinned CLIs and adds a script that starts and
cancels the real logins in a locally built image, which passed once
against the M7 image; completing a real sign-in is still unverified.
Most documents in this repository describe agreed directions, not
existing features; see [CONTEXT.md](CONTEXT.md#current-status),
[ADR 0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md),
[ADR 0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md),
[ADR 0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md),
[ADR 0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md),
[ADR 0020](docs/adr/0020-pairing-request-expected-kind.md),
[ADR 0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md),
[ADR 0022](docs/adr/0022-node-onboarding.md),
[ADR 0023](docs/adr/0023-agent-channel-tools.md), and
[ADR 0025](docs/adr/0025-m7-ai-sign-in-from-chat.md).

## Quick start

Requirements: Rust 1.99.1, Node 24, pnpm 12.14.0, PostgreSQL server binaries
(`initdb`, `pg_ctl`, `createdb`) for tests, and Docker Compose for the local
stack. The Tauri shell in `native/` is a Cargo workspace member, so
building the workspace needs Tauri's system libraries; on Debian or Ubuntu:
`pkg-config`, `libwebkit2gtk-4.1-dev`, and `libdbus-1-dev`. The end-to-end
gate needs Playwright's Chromium headless shell, installed once for your
user (no root, nothing system-wide).

```sh
pnpm install --frozen-lockfile    # web dependencies
pnpm --dir web exec playwright install --only-shell chromium  # e2e gate
pnpm quality                      # every gate (bash scripts/quality.sh)
pnpm --dir web build              # web UI into web/dist
DATABASE_URL='postgres://<USER>:<PASSWORD>@localhost/<DB>' \
  cargo run -p croffle-engine     # 127.0.0.1:3000: the app at /, GET /healthz
```

Run the engine from the repository root, or set `CROFFLE_WEB_ROOT` to the
built `web/dist`; without it the engine runs without the app. The app
talks only to the origin that served it, so open it from the engine, not
from the Vite dev server.

Local Docker Compose stack (engine, PostgreSQL, Caddy). Fill a local `.env`,
which is never committed, with a fresh `openssl rand -hex 32` value for
each of `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`, and `CROFFLE_PROXY_KEY`:

```sh
cp .env.example .env              # then replace every placeholder value
docker compose --env-file .env -f deploy/compose.yaml up --build
curl http://localhost:8080/healthz
docker compose --env-file .env -f deploy/compose.yaml down   # -v deletes data and AI logins
```

**Approvals are off by default.** With `CROFFLE_APPROVAL_MODE` unset
(or `auto`), the engine runs what used to wait for an "Approval needed"
card at once: risky `/run`, `/read`, and `/write` commands, every
`/computer` action on a node's screen, sensitive-looking channel posts,
and the agent's SOUL changes, skill activations, and schedules, also in
scheduled turns nobody watches. Text the agent reads (channel messages,
node output, files, web pages) can steer all of that; pairing, node
scopes, the secret guard, and revocation still apply. To be asked
first, set `CROFFLE_APPROVAL_MODE=manual` in `.env` and run the `up`
command above again so the engine restarts with it; an empty or other
value stops the engine. Requests
already pending stay pending either way. See
[docs/security.md](docs/security.md).

**Upgrading a stack from before M6 deletes its imported AI accounts and
needs other commands;** follow
[docs/ai-engines.md](docs/ai-engines.md#upgrading-an-existing-stack)
instead.

The engine image builds the web UI from the pnpm lockfile and serves it,
so the app opens at `http://localhost:8080` through the same Caddy
address as the API. The build also downloads the pinned Codex CLI and
Claude Code releases and verifies them, so it needs network access; such
an image is for your own use only: **never push, publish, or share it**
(see [AI engines](#ai-engines-codex-and-claude-code)). The engine has
outbound network access by default, which also reaches your LAN. By
default only Caddy is published, as plain HTTP on
`127.0.0.1:8080`. To use it from other devices on a trusted LAN, set
`CROFFLE_BIND_ADDR` in `.env` to the host's LAN interface address
(`<LAN_IP>`); never `0.0.0.0`.
The engine admits only loopback, private, ULA, and link-local client
addresses; `CROFFLE_ALLOW_PUBLIC=1` turns that off and is risky. Rootless
Docker and Docker's userland proxy (for example for an IPv6 client) can
replace the client address with a private gateway address, which then
passes that check, so the bind address is the real control: keep it
narrow and restrict the port with a host firewall where other networks
can reach that interface. Traffic is
plaintext and not safe on a shared or hostile network; see
[docs/security.md](docs/security.md#local-network-transport) and
[ADR 0015](docs/adr/0015-local-network-transport-and-ingress.md).

Optional HTTPS for `https://localhost:8443` on the host, with Caddy's
internal CA (HTTP stays up):

```sh
docker compose --env-file .env -f deploy/compose.yaml --profile https up --build
docker compose --env-file .env -f deploy/compose.yaml --profile https \
  cp caddy-https:/data/caddy/pki/authorities/local/root.crt /tmp/croffle-local-root.crt
curl --cacert /tmp/croffle-local-root.crt https://localhost:8443/healthz
```

### Pairing and operator commands

Operator commands talk to the database directly, need `DATABASE_URL`, and
apply pending migrations first. Secrets are never passed as arguments. With
the Compose stack, run them in the engine container, where `DATABASE_URL`
is already set; outside it, a missing `DATABASE_URL` stops the command
with a line that says what to set. On a fresh stack, pair your first
device:

```sh
dc() { docker compose --env-file .env -f deploy/compose.yaml "$@"; }
dc exec engine croffle-engine pair device      # one-time link for http://localhost:8080
dc exec engine croffle-engine devices          # id, kind, active|revoked
dc exec engine croffle-engine revoke <ID>
```

`pair` prints only the link on standard output and a hint on standard
error; without an origin it uses `http://localhost:8080`. Common errors
add a `next:` line that says what to do. `croffle-engine
import` no longer exists: AI accounts sign in from the app (see
[AI engines](#ai-engines-codex-and-claude-code)).

The link `http://localhost:8080/#pair=<PAIRING_TOKEN>` is valid once for 5
minutes and works only on the machine running the stack. To pair a
browser, phone, or node on another machine of a trusted LAN (with
`CROFFLE_BIND_ADDR` set, see above), create the link with that LAN
origin instead of `localhost`, for example `croffle-engine pair device
http://<LAN_IP>:8080`, and open the app at exactly that origin
afterwards. Open the link in a browser: the app removes the token from
the address bar, redeems it, and stores the device key it receives. You
can also paste the link or the 64-character token into the app's
"Pairing link or token" field. A node link pasted there is refused like
an invalid or expired one and stays unused, so you can still give it to
`croffle-node pair` before it expires; likewise `croffle-node pair`
refuses a device link without using it. If the browser already holds a key for
that address, the app asks
before replacing it. Before it uses the link, the app checks that it can
read its key store; if it cannot (a locked keychain, unreadable stored
data, or Android), it says so and leaves the link unused. If storing the
new key fails after the link was used, the app revokes the new device
again; if that fails too, for example because the network dropped, it
shows the device ID, which you then revoke from another device or with
`croffle-engine revoke <ID>`. The key survives closing the browser;
"Disconnect" in the app forgets it on that browser, and revoking the
device (in the app or with `croffle-engine revoke`) ends it everywhere.
The key is bound to the exact address: open the app under the same
scheme, host, and port you paired with. On `http://localhost` or
`http://127.0.0.1` the browser keeps the key encrypted under a
non-extractable key in IndexedDB; on a LAN
`http://` address browsers offer no Web Crypto, so the key is kept in
clear in `localStorage`. Either way, script running on that address can
read it; see
[docs/security.md](docs/security.md#m4-app-and-device-keys). Bots answer
with `echo`, which repeats the message, until you connect an AI: after
pairing, open a chat and use the "Connect AI" card (below).

Validate the Compose file without starting it:
`docker compose --env-file .env.example -f deploy/compose.yaml config --quiet`.
`docker compose config` and `docker inspect` print the secrets from `.env`;
do not share their output.

### Native app shell (largely unverified)

`native/` (`croffle-native`) is a Tauri v2 window for one engine origin
that keeps the device key in the OS credential store (never in web
storage). It has not been bundled, signed, or run on a physical device,
macOS, Windows, iOS, or Android; a release build was run only on Linux
under Xvfb, where it paired and stayed paired across a restart with a
throwaway Secret Service. `cargo build --workspace --release` compiles it
into `target/release/croffle-native`; to run it on a desktop against an
engine that serves the app:

```sh
CROFFLE_ENGINE_ORIGIN=http://127.0.0.1:8080 cargo run -p croffle-native
```

`CROFFLE_ENGINE_ORIGIN` (default `http://127.0.0.1:8080`) is a bare
`http(s)://host[:port]`; plain `http` only for `localhost` and loopback,
private, link-local, or unique-local addresses. Its value at build time is
the default on every platform; on desktop it can be overridden at run
time. The shell is a device of its own: pair it by pasting a device link
or token into its pairing field (a node link is refused and stays
unused), and pair again after switching origins.
On Linux it needs a running, unlocked Secret Service keyring (for example
GNOME Keyring or KWallet).
Android is a target platform, but this milestone has no Android key store:
the key commands fail closed there, so the shell refuses to pair on
Android (the link stays unused), and there is no plaintext or web storage
fallback (owner-approved, 2026-12-20). Storing the key in the Android
Keystore is remaining roadmap work.

iOS (macOS with Xcode and the Tauri CLI 2, which this repository does not
pin), with the origin set at build time:

```sh
cd native
cargo tauri ios init
CROFFLE_ENGINE_ORIGIN=http://<ENGINE_HOST>:8080 cargo tauri ios build
```

`native/Info.ios.plist` allows plain HTTP to local-network addresses
(`NSAllowsLocalNetworking`) and asks for the local network permission;
anyone on that LAN can read and change plain HTTP traffic. The generated
`native/gen/` stays untracked. See
[docs/security.md](docs/security.md#m4-app-and-device-keys).

### AI engines: Codex and Claude Code

The engine image you build contains the Codex CLI and Claude Code,
downloaded at build time from their pinned official releases and
verified (`INSTALL_CODEX_CLI` and `INSTALL_CLAUDE_CLI` in `.env`, each
`1` by default; `0` leaves that CLI out). croffle does not redistribute
either: Claude Code is proprietary and Codex bundles third-party
components, so **never push, publish, or share an image built with
them**. The build performs no login and the image holds no credentials.

Sign accounts in from the chat: while a bot uses Echo or has no
signed-in account of its provider, its chat shows a "Connect AI" card;
"Sign in with Claude" or "Sign in with ChatGPT (Codex)" creates an
account named "Claude 1" or "ChatGPT 1"
(rename it later) and runs the CLI's own login in a dialog: press "Open
sign-in page", sign in there, then enter the shown code on that page
(ChatGPT) or paste the page's code back into the dialog (Claude), until
it says "Claude is connected" or "ChatGPT is connected". The link and
code are shown only on that device. On a fresh engine where nothing was
chosen yet, this first sign-in also makes that provider the default
instead of Echo; otherwise the chat offers to use the new account and
changes nothing on its own. The chat header shows which AI answers and
switches it per bot; Settings → "AI engines" stays the full manager
(add, sign in, check, rename, remove, fallback order). Any number of
Codex and Claude Code accounts can exist.
Each account's login stays in its own `0700` directory on the
`ai-profiles` volume, which is therefore as sensitive as the accounts'
passwords; PostgreSQL holds only metadata (provider, name, status, last
check, directory name), never a token. Per bot you pick the provider,
an optional model, and an ordered account list; on a signed-out, rate
limited, or exhausted account the engine moves to the next one before
the reply starts. Replies stream to every device, and "Stop" cancels
them. `CROFFLE_AI` (`echo`, `codex`, or `claude`) only sets the default
provider once, for a fresh database.

Versions and digests are pinned in `deploy/engine.Dockerfile`; to change
Codex, pass all three together, for example `dc build --build-arg
CODEX_CLI_VERSION=<VERSION> --build-arg CODEX_CLI_SHA256_AMD64=<SHA256>
--build-arg CODEX_CLI_SHA256_ARM64=<SHA256> engine` with digests from the
official release; Claude Code takes `CLAUDE_CLI_VERSION` and is checked
against Anthropic's signed release manifest. `dc` is the function defined
above.

The engine and the CLIs have outbound network access by default and can
then reach your LAN and the Docker host; `deploy/compose.isolated.yaml`
removes all egress (then only `echo` works), and
[docs/ai-engines.md](docs/ai-engines.md#restricting-egress) has a host
firewall recipe. That document also covers upgrading, multiple accounts,
the events a reply writes, and the manual check with real accounts; see
also [docs/security.md](docs/security.md#m6-ai-clis-and-accounts) and
[ADR 0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md).
Real CLI behavior is unverified until that manual check has been run.

### Channels, OLLO login, and telemetry (optional, mock-tested only)

Channels and the OLLO login are off, and no report endpoint is set, until
you set their variables in `.env`; the commented block in
[`.env.example`](.env.example) lists them with placeholders. The
telemetry choice itself starts on but sends nothing before it is
answered or without an endpoint. Empty means unset, and a partial or
malformed set stops the engine at startup without printing the value.
They use the engine's default outbound network (none of them works with
`deploy/compose.isolated.yaml`); run only one engine while channels are
linked. Tokens are read only from
the environment, never stored in the database or logged; anyone who can
read `.env` or the container environment has them. None of this has
been run against the real services.

**Channels.** Each platform receives messages from exactly one linked
room over an outbound connection (no webhook, no public port) and puts
them into the default bot's conversation, which every paired device
sees, as external messages. They never run anything and never authorize
an action; the AI sees them only when it asks for them (below). Pair a
device for the channels to act as, and give its ID
(from `croffle-engine devices`) in
`CROFFLE_CHANNEL_DEVICE`; while that device is revoked, channels stop.

The sponsor and room IDs (never the tokens) are saved in the engine's
settings at the first start that enables a channel, as a
`settings_changed` event every device sees. Afterwards
`CROFFLE_CHANNEL_DEVICE` and the room variables may be left empty, and the
saved values are used; a set variable replaces the saved value at the
next start. Saved rooms are reused only for the sponsor that saved them,
so a new sponsor needs a room variable for every enabled platform. Tokens
are always required: removing a platform's tokens unlinks it at the next
start (its saved room ID stays and is reused if the tokens come back
without a room variable). Tokens without any room, a room variable
without its tokens, or an inactive sponsor stop the engine at startup.

- Slack (Socket Mode): create an app, enable Socket Mode, and create an
  app-level token with `connections:write` (`CROFFLE_SLACK_APP_TOKEN`).
  Give the bot the scopes `chat:write`, `reactions:write`, and
  `channels:history` (public) or `groups:history` (private), subscribe
  to the bot events `message.channels` or `message.groups`, install it
  (`CROFFLE_SLACK_TOKEN`, the bot token), and invite it to the channel
  whose ID (`C…` or `G…`) goes into `CROFFLE_SLACK_ROOM`. No request URL
  is needed. Direct messages are not supported.
- Discord (Gateway): create a bot with the privileged Message Content
  intent (`CROFFLE_DISCORD_TOKEN`), add it to the server with View
  Channel, Read Message History, Send Messages, and Add Reactions on the
  channel, and set the channel ID in `CROFFLE_DISCORD_ROOM`. Threads are
  not followed.
- Telegram (long polling): create a bot with BotFather
  (`CROFFLE_TELEGRAM_TOKEN`), add it to the chat, and set the numeric
  chat ID (negative for groups) in `CROFFLE_TELEGRAM_ROOM`. To receive
  every group message, turn privacy mode off (`/setprivacy`) or make the
  bot an admin; otherwise Telegram sends it only commands, mentions, and
  replies. The bot must have no webhook set, and no other program may
  poll it.

Only text from people is taken: bot messages (the bot's own included),
edits, and attachments are skipped, and very long messages are cut or
skipped. Received messages are marked "External, untrusted" with their
message ID.

You do not post or react yourself: you ask the bot in chat (for example
"tell the Slack room the deploy finished"), and the AI agent decides.
`/say` and `/react` typed in the app are ordinary chat text sent to the
bot; only the node commands `/run`, `/read`, `/write`, and `/computer`
remain commands you type. During a reply the agent can call croffle's
tool with `/say <platform> <text>`, `/react <platform> <message-id>
<emoji>`, or `/recent <platform>` (up to the last 10 messages the
linked room sent to the default bot's conversation, marked as untrusted
data),
or run the same through the `croffle channel` helper on its `PATH` (see
[docs/ai-engines.md](docs/ai-engines.md#channel-tools)). The helper works
only inside that one reply, with a credential that exists only for it.
A reaction works only on a message received from that room. Slack takes
emoji names, Discord a Unicode or custom `name:id` emoji, and Telegram
only its own reaction set. Posts go only to the platform's linked room,
as plain text without mentions, and are at most 2000 characters. They
are sent without approval; with `CROFFLE_APPROVAL_MODE=manual`, a post
that looks sensitive (for example
containing `password`, `token`, a private key marker, a croffle key or
pairing link, or a long random-looking string) makes the app show an
approval request first, and if the linked room changed in the meantime,
nothing is sent ("Not sent. The linked room changed since the
approval."). The check is a heuristic and misses some secrets; see
[docs/security.md](docs/security.md#m5-services) and
[ADR 0023](docs/adr/0023-agent-channel-tools.md).

**OLLO login (proposed interface).** `CROFFLE_OLLO_URL` names an OLLO
service origin; there is no default, and no real service exists yet.
Under "OLLO account (optional)" in the app's Settings you enter a
one-time code from OLLO (a masked field the app does not keep); the
engine keeps the resulting session only in memory (a restart logs out)
and, while logged in, sends one push per new approval request that says
only that an approval is waiting (only with
`CROFFLE_APPROVAL_MODE=manual`; the default makes none). Logging out
stops pushes at once.

**Telemetry and crash reports.** On first use after pairing, the app asks
"Share usage and crash reports?" with "Send usage and crash reports"
switched on; "Save choice" records the answer for the whole engine, and
any paired device can change it at any time under "Usage and crash
reports" in Settings. Nothing is sent before that answer, after an
opt-out (which also stops other open tabs and devices at once), or when
`CROFFLE_REPORT_URL` (an `https` URL) is unset, the default. Once on, the
app reports one `app_open` per page load and one `app_crash` on its
first uncaught error, without any detail of the error; the engine sends
each as `{"kind":"app_open"}` or `{"kind":"app_crash"}` plus its
version, once, without any ID, message, stack, or content. The receiving
server still sees the engine's address.

### Self-hosted nodes

A node is a computer the engine may control, as the OS user that runs
`croffle-node`. Granting `shell` hands that user's rights to every paired
device; it is not a sandbox. Read
[docs/security.md](docs/security.md#m3-nodes) first, and run the node as a
dedicated, unprivileged user.

There is no published release. Install the binary from the root of a
croffle checkout you trust (needs Rust; `~/.cargo/bin` must be on
`PATH`):

```sh
cargo install --locked --path node
```

Alternatively, `image/install.sh --source <FILE> --sha256 <SHA256>`
installs a binary you built (`cargo build --release -p croffle-node`)
after checking its hash; it also takes an `https` URL. Do not pipe a
downloaded script into `sh`: the hash protects the binary, not the
script, so download `install.sh`, read it, then run it.

**Pair from the app.** In the screen panel, "Add node" creates a
one-time node link (valid once for 5 minutes) and shows a command for
Linux, macOS, or Windows that installs and pairs in one go. With
"Clipboard" (the default) the link is never part of the command: paste
the command into a terminal without pressing Enter, press "Copy link",
then press Enter; the command pipes the clipboard into `croffle-node
pair`. With "Terminal prompt" (SSH or no clipboard tool) the command runs
`croffle-node pair`, which asks for the link; paste it there. If the app
is open at `localhost` or `127.0.0.1`, the link points there too and
works only for a node on the same computer: open the app at an address
the node can reach first.

**Pair from the command line.** The token never goes on a command line:

```sh
dc exec engine croffle-engine pair node        # one-time link for http://localhost:8080
croffle-node pair          # paste the link at the prompt; prints the node <ID>
```

On a terminal, `croffle-node pair` asks `Paste the node pairing link from
the app and press Enter:` (the link is shown as you paste it); from a
pipe it reads one link. On success it prints `paired node <ID> with
<ORIGIN>; approve it in the app before it can act` and where it saved
its state. An invalid, expired, used, or device link is refused with a
hint to create a new node link in the app.

The node keeps its key in a state file it creates on first pairing
(`0600` in a `0700` directory on Linux and macOS):
`$XDG_CONFIG_HOME/croffle/node.state` (when
that is an absolute path) or `~/.config/croffle/node.state` on Linux,
`~/Library/Application Support/croffle/node.state` on macOS, and
`%LOCALAPPDATA%\croffle\node.state` on Windows, where the directory gets
an access list that only your user can use (SYSTEM and Administrators
may stay), set and checked through the system Windows PowerShell, which
must be available in full language mode; this has not been run on
Windows. `CROFFLE_NODE_STATE`
overrides that path (absolute, in an existing directory). It refuses
symlinks (and junctions on Windows), loose permissions, and overwriting
an existing pairing; to
pair again, remove the node in the app (or `croffle-engine revoke
<ID>`), delete the state file, and run `croffle-node pair` with a new
link.

Approve and run (`CROFFLE_NODE_ROOT` is required: an existing absolute
directory outside the state directory that only you can write):

```sh
dc exec engine croffle-engine grant <ID> shell,files   # or approve in the app; or: none
mkdir -p -m 700 "$HOME/croffle-work"
CROFFLE_NODE_ROOT="$HOME/croffle-work" croffle-node run   # foreground; Ctrl-C stops
```

A paired node is pending until a device approves it in the app's screen
panel (every scope preselected; scopes can be edited or withdrawn later),
which calls `POST /api/nodes/{id}/scopes` `{"scopes":0..7}` (1 `shell`,
2 `files`, 4 `screen`), or the operator runs `croffle-engine grant`. The
node also limits itself with `CROFFLE_NODE_SCOPES`
(default `shell,files`; add `screen` explicitly). In chat, `/run`,
`/read`, `/write`, and `/computer` go to the only eligible node or to
`@<node-id>`, for example `/run@2 ls`. By default risky commands and
`/computer` run without asking (see "Approvals are off by default"
above); grant `shell` and `screen` only where that is acceptable.
Plain `http` links are for a trusted LAN only; elsewhere use `https`.

Screen (optional, unverified on real desktops): set `CROFFLE_VNC_PORT` to
a VNC server listening on the node's `127.0.0.1` for the live relay
(`GET /api/nodes/{id}/screen`, shown in the app's screen panel as a
view-only preview or, after "Take over", with your mouse and keyboard), and
`CROFFLE_CUA_DRIVER` to the absolute path of a
[Cua Driver](https://github.com/trycua/cua/tree/main/libs/cua-driver)
(MIT) executable you installed for `/computer` input such as
`/computer {"type":"click","x":10,"y":20}`. croffle does not install Cua
Driver; consider `cua-driver telemetry disable`.

### OLLO Linux VM image (definition only)

`image/build.sh` builds a cloud-init NoCloud seed for a Debian 13 cloud
image with the engine stack and the node preinstalled (node not paired or
started, no screen backend). It needs Docker and network access on your
build machine and a file of image digests you reviewed:

```sh
image/build.sh artifacts --pins <PINS_FILE> --out <ARTIFACTS_DIR>
image/build.sh seed --artifacts <ARTIFACTS_DIR> --out <SEED_DIR> --ssh-key <KEY.pub>
image/build.sh iso --seed <SEED_DIR> --out seed.iso
bash image/tests/run.sh          # offline tests, no Docker or network
```

Boot a Debian 13 cloud image verified against Debian's signed checksums
with `seed.iso` attached. On the VM: `sudo croffle-compose exec engine
croffle-engine pair node http://localhost:8080`, then
`sudo croffle-node-session pair` (link on stdin), approve, and
`sudo croffle-node-session run`. The engine listens on loopback only;
reach it through an SSH tunnel or a trusted LAN address. The bundle ships
the corresponding source of the AGPL engine. Its engine image is built
with `INSTALL_CODEX_CLI=0` and `INSTALL_CLAUDE_CLI=0`, so it contains
neither CLI and its bots can use only `echo`. Building and booting the
image have not been tested.

See [docs/quality.md](docs/quality.md) for every gate and
[ADR 0014](docs/adr/0014-m1-workspace-and-tooling.md) for the workspace and
tooling defaults.

## Documentation

- [CONTEXT.md](CONTEXT.md) — project context, glossary, and open questions.
- [docs/README.md](docs/README.md) — documentation index and architecture
  decision records.

## Contributing

External contributions are not accepted yet. See
[ADR 0010](docs/adr/0010-licensing-and-contributions.md) for the planned
contribution policy.

## Security

To report a vulnerability, see [SECURITY.md](SECURITY.md).

## License

The engine is licensed under AGPL-3.0-or-later (see [LICENSE](LICENSE)); the
root license also covers `proto/` and `web/`; no shared code is linked into
the node, which implements the node wire format independently. The `node/`
and `image/` directories carry their own Apache-2.0 licenses
([node/LICENSE](node/LICENSE), [image/LICENSE](image/LICENSE)). Cua Driver
is a separate MIT program that croffle runs but does not ship. See
[ADR 0010](docs/adr/0010-licensing-and-contributions.md) and
[ADR 0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md).
