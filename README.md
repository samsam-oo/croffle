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
Settings is a large window with its pages in a side rail (Appearance,
Privacy, Bot settings, AI Accounts, Devices, OLLO), a search for settings, and
no Save button: each change is stored as you make it (proposed
[ADR 0026](docs/adr/0026-settings-window-and-autosave.md)). A model is
"Auto" (the CLI's own default) unless Settings sets one, and a small
"Model for this chat" choice under the message field changes the first
one for one conversation on that device only (proposed
[ADR 0029](docs/adr/0029-per-conversation-model-choice.md)). The Echo
test provider is gone: a bot without an AI is "not connected" (proposed
[ADR 0030](docs/adr/0030-remove-echo-provider.md)). Instead of one
provider and model above an account list, each bot now has a numbered
"Model order": first, second, third, each one account with its own
model, effort, and, on models that offer it, Fast mode, tried in that
order; the first step's model, effort, and Fast mode can also change
for one chat (proposed
[ADR 0034](docs/adr/0034-ordered-account-and-model-steps.md)). The chat
header no longer shows or switches the AI; instead one "<account> ·
<model>" button under the message field lists the accounts and then the
chosen account's models, for one conversation only, and a model picked
there runs on that account alone, without fallback (proposed
[ADR 0040](docs/adr/0040-account-and-model-for-this-chat.md)). Each bot keeps
documents in the engine's database: a SOUL and a MEMORY that every new
AI session starts with, plus linked notes, decisions, and journals the
agent reads, writes, and searches with its `/doc` tool (keyword search
plus, with an optional Compose overlay, semantic search with a local
multilingual model and pgvector). While the bot is quiet, the engine
keeps confirmed facts from recent chats in MEMORY and in documents by
subject, and tidies them. If you turn it on,
it also drafts skills from finished work, which apply only once enabled.
The bot can also keep notes for one chat only (proposed
[ADR 0090](docs/adr/0090-capture-consolidation-and-skill-learning.md)).
One USER profile, shared by every bot in direct chats but
never in group chats or the automatic reviews, holds what the user says about
themselves, such as their name and how to address them (proposed
[ADR 0060](docs/adr/0060-one-user-profile-shared-by-every-bot.md)).
There is no app UI for them yet; devices use
`POST /api/documents` (proposed
[ADR 0031](docs/adr/0031-bot-documents-memory-and-search.md), see
[docs/documents.md](docs/documents.md)). Automated tests use fake CLIs;
one manual scenario on the full stack with the overlay and real
signed-in Claude Code and Codex accounts worked before ADR 0090 (not a
quality benchmark or production). Risky node commands, Computer Use, risky
channel posts, the agent's SOUL changes, skill activations, and
schedules no longer ask by default (proposed
[ADR 0046](docs/adr/0046-automatic-approval-by-default.md)). Each bot
has its own approval settings under Settings → Bot settings, where any
of seven categories can be switched back to Manual, which brings back
the approval cards for it; `CROFFLE_APPROVAL_MODE` (`auto` unless set
to `manual`) only applies to bots nobody has configured there (proposed
[ADR 0053](docs/adr/0053-approval-settings-per-bot.md)).
A macOS node shows its screen and takes "Take over" input without a VNC
server: it captures the main display with ScreenCaptureKit and posts
your mouse and keyboard as CoreGraphics events, while AI input still
goes through Cua Driver (proposed
[ADR 0051](docs/adr/0051-built-in-screen-on-macos-nodes.md)); it has not
been built or run on a real Mac.
With Cua Driver set up on a node, the AI agent can also look at the
screen (desktop screenshots, a window with its accessibility tree, and
zoom) and check what its clicks did; the images go to the AI vendor
(proposed
[ADR 0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md);
not run against a real Cua Driver). For a Mac there is a bundle, one
folder with a compiled `croffle-node` and the signed Cua Driver app:
nothing to install, `./croffle-node run --computer-use` turns AI control
on, and Cua's own AI cursor shows where the AI acts (proposed
[ADR 0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md);
none is published, and it has not been built or run on a real Mac). An
optional Compose service adds a browser node: each bot gets its own
persistent browser there, used by the AI
through page elements and watched or taken over by you in the app
(proposed
[ADR 0079](docs/adr/0079-browser-for-bots-on-a-node.md); see
[Browser for bots](#browser-for-bots)).
Most documents in this repository describe agreed directions, not
existing features; see [CONTEXT.md](CONTEXT.md#current-status),
[ADR 0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md),
[ADR 0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md),
[ADR 0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md),
[ADR 0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md),
[ADR 0020](docs/adr/0020-pairing-request-expected-kind.md),
[ADR 0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md),
[ADR 0022](docs/adr/0022-node-onboarding.md),
[ADR 0023](docs/adr/0023-agent-channel-tools.md),
[ADR 0025](docs/adr/0025-m7-ai-sign-in-from-chat.md), and
[ADR 0026](docs/adr/0026-settings-window-and-autosave.md).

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
talks only to the origin that served it: open it from the engine or from
`pnpm dev` (below), not from the standalone Vite dev server.

Local Docker Compose stack (engine, PostgreSQL, Caddy). Fill a local `.env`,
which is never committed, with a fresh `openssl rand -hex 32` value for
each of `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`, and `CROFFLE_PROXY_KEY`:

```sh
cp .env.example .env              # then replace every placeholder value
docker compose --env-file .env -f deploy/compose.yaml up --build
curl http://localhost:8080/healthz
docker compose --env-file .env -f deploy/compose.yaml down   # -v deletes data and AI logins
```

Semantic document search (a local multilingual embedding model and
pgvector) is an opt-in overlay for `linux/amd64` hosts; its build
downloads about 470 MB of pinned model files, and it then runs offline.
Pass it on every `up` and `down`; without it, keyword search still
works (see [docs/documents.md](docs/documents.md#embedding-service)):

```sh
docker compose --env-file .env -f deploy/compose.yaml \
  -f deploy/compose.semantic.yaml up --build
```

A browser for the bots is another opt-in overlay,
`deploy/compose.browser.yaml`; it needs pairing once, see
[Browser for bots](#browser-for-bots).

**Automatic memory costs model calls.** Two minutes after a direct chat
goes quiet, or after six turns, the engine asks the bot's AI account what
to remember. `CROFFLE_IDLE_REVIEW=0` in `.env` turns that off, and the
tidying with it. `CROFFLE_SKILL_REVIEW=1` also lets the engine draft skills
from finished work, for one more call each time; it is off by default, and
drafts do nothing until you have them enabled. See
[Automatic learning](docs/documents.md#automatic-learning).

**Approvals are off by default.** Unless you change a bot's approvals,
the engine runs what used to wait for an "Approval needed" card at
once: risky `/run`, `/read`, and `/write` commands, every `/computer`
action on a node's screen, every action in a bot's browser (signed-in
sites included), sensitive-looking channel posts, and the
agent's SOUL changes, skill activations, schedules, and handoffs to
other bots, also in scheduled turns nobody watches. Text the agent
reads (channel messages, node output, files, web pages) can steer all
of that; pairing, node scopes, the secret guard, and revocation still
apply. To be asked first, open Settings → Bot settings, choose the bot
under it in the sidebar,
and under "Approvals" set "Approval mode" to Manual, or open "Customize
approvals" to choose Auto or Manual separately for "Commands and
files", "Computer use", "Channel messages", "SOUL changes", "Skills",
"Schedules", and "Bot handoffs". A change is saved at once and applies
to the bot's next action, even in a reply already running. Bots you
never configure follow `CROFFLE_APPROVAL_MODE`: unset (or `auto`) runs
everything at once; to have them ask instead, set
`CROFFLE_APPROVAL_MODE=manual` in `.env` and run the `up` command above
again so the engine restarts with it; an empty or other value stops the
engine. Requests already pending stay pending either way, and switching
to Auto never approves them. See
[docs/security.md](docs/security.md#approval-mode).

When a bot runs a shell command without asking, the chat says only what
it did, for example "Ran tests" or "Ran a command", and whether it failed.
The command and its output are not stored in the chat's shared history;
to learn more, ask the bot. Commands you type, commands that wait for your
approval, and files a bot reads or writes are still stored with their
contents, and a bot can repeat output in its reply. Earlier commands and
output are hidden in the bot's steps where the app can tell what they
belong to, but they are not deleted and still reach your paired devices, so
replace any password or key that was in one. See
[docs/security.md](docs/security.md#shell-commands-of-the-agent) (proposed
[ADR 0088](docs/adr/0088-shell-commands-kept-out-of-the-shared-log.md)).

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

### The engine's secret key

The engine encrypts the MCP sign-ins, integration API keys, and channel
secrets you add under Settings → Connections with one secret key. On its
first start it generates one, so a new installation has nothing to do.

- **Back it up,** apart from backups of your data. Without it those
  entries are lost, and the engine does not start while they exist. In the
  Compose stack it is on a volume of its own, `engine-secrets`:

  ```sh
  docker compose --env-file .env -f deploy/compose.yaml \
    cp engine:/var/lib/croffle/ai.secrets/engine.key <KEY_BACKUP_DIR>/
  ```

- **Upgrading with `CROFFLE_MCP_OAUTH_KEY` in `.env`?** Before you start
  the new version, stop the old one, copy the database and the volumes,
  and rename the variable to `CROFFLE_SECRET_KEY` with exactly the same
  value. Older versions cannot read the files afterwards, so there is no
  way back without those copies. Follow the
  [steps](docs/security.md#upgrade-from-croffle_mcp_oauth_key).
- **Your own key instead:** set `CROFFLE_SECRET_KEY` (from
  `openssl rand -hex 32`) before the first start and keep it set. This is
  safer when it comes from a secret manager, because the generated key is
  on the same machine as the data.

It replaces none of the three values in `.env` above, and it does not
encrypt your AI logins or chats, nor keys and tokens on their way from
your browser to the engine; only HTTPS does that. Signing in to MCP
servers still needs the app on `localhost` or over `https`. See
[docs/security.md](docs/security.md#engine-secret-key), also for when the
engine does not start because of the key.

### Development with `pnpm dev`

`pnpm dev`, run from the repository root, starts everything for working
on croffle with one command: the database and the Rust engine run in
Docker, the web server runs on the host. It needs Node 24, pnpm, and
Docker Compose (Rust is not needed on the host); run
`pnpm install --frozen-lockfile` first. It does not use or change the
Compose stack above.

- **Database.** A PostgreSQL container in its own Compose project,
  `croffle-hot` (`deploy/compose.dev.yaml`), with a persistent volume. It
  publishes no host port; only the engine container reaches it. Its random
  passwords are generated on the first run into `.env.hot` in the
  repository root (mode `0600`, ignored by git); never create, edit,
  share, or commit it. The passwords apply only when the volume is
  created, so do not delete `.env.hot` without also deleting the database
  (`down -v`, below).
- **Engine.** A debug build that is compiled, watched, and run inside the
  `engine` container of the same project, published only on
  `127.0.0.1:3000`. If another `pnpm dev` is running, or a program other
  than a leftover `croffle-hot` engine container uses that port,
  `pnpm dev` stops before starting anything. The container runs as your
  user and group, sees `engine/`, `proto/`, `native/`, and `node/`
  read-only (never the repository root, so not `.env`, `.env.hot`, or
  `.git`), and gets only the environment `deploy/compose.dev.yaml` sets,
  so channels, OLLO, telemetry reports, and semantic search stay off. It
  keeps its state in `croffle-hot` under `~/.local/share` (or
  `XDG_DATA_HOME`), outside the repository, created with mode `0700`:
  - `ai/` is the engine's AI account directory, with your CLI logins;
  - `ai.secrets/` holds the engine's generated
    [secret key](#the-engines-secret-key);
  - `cache/` holds Cargo's downloads and build output; delete it to
    reclaim disk space or force a clean build;
  - `workspace/` holds only copies of the root `Cargo.toml` and
    `Cargo.lock`, which `pnpm dev` keeps in step with the repository.
- **Web.** Vite on the host on `0.0.0.0:5173` with hot module
  replacement. Vite forwards `/api`, `/ws`, `/node`, and `/healthz` to
  the engine on `127.0.0.1:3000`, so the app talks to the real engine at
  `http://127.0.0.1:5173` or, from another device on a trusted LAN,
  `http://<LAN_IP>:5173`.

Web and Rust edits reload differently. Saving a file under `web/`
updates the open page through hot module replacement, usually without
a reload. Saving an engine source or migration, a source under
`proto/`, an `engine/` or `proto/` build script, the `Cargo.toml` of
`engine/`, `proto/`, `native/`, or `node/`, or the root `Cargo.toml` or
`Cargo.lock` rebuilds the engine in the container and then restarts it;
other changes under `native/` and `node/` do not. On a compile error
the last good build keeps running and the next save tries again.
After a successful build the running engine first drains: it finishes
the replies it has, including messages queued behind them, messages
sent while they run, and approved node actions, while Stop, approvals,
and history keep working, and starts no scheduled turn or work between
bots until the new build runs. Once nothing is pending it exits and
the newest successful build starts; a message sent in that moment is
refused, so send it again after the reload. A drain has no limit of
its own beyond each reply's 61-minute limit; Ctrl-C still stops at
once.
On each restart open connections drop and the app reconnects on its
own, without a page reload; anything else running in the engine at
that moment, such as a sign-in, ends, and a reply cut by Ctrl-C or a
crash fails as interrupted
([ADR 0048](docs/adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md),
proposed).

The first run is a cold build: it builds the development image (Rust,
Node 24, and by default the pinned Codex CLI and Claude Code releases,
downloaded and checksum-verified, so it needs network access) and then
compiles every Rust dependency into `cache/`. That takes several minutes;
later runs reuse the image and the cache. Like the engine image above,
**the development image is for your own use only: never push, publish,
or share it** (see [AI engines](#ai-engines-codex-and-claude-code)).

Pair a browser with `pnpm dev:pair`; it starts the database if needed,
runs the engine's pairing command in an engine container (building the
engine first with the same cache if needed, without watching), and
prints a one-time link. `pnpm dev` itself never prints one:

```sh
pnpm dev:pair                          # link for http://127.0.0.1:5173
pnpm dev:pair http://<LAN_IP>:5173     # link for another device on the LAN
```

Open the app at exactly the origin you paired with. Ctrl-C stops the web
server and the engine container but leaves the database running; stop
both containers with:

```sh
docker compose -p croffle-hot --env-file .env.hot -f deploy/compose.dev.yaml stop
```

`down -v` instead of `stop` deletes the development database; the
`croffle-hot` directory with the AI accounts and the build cache stays.
The design preview at `http://127.0.0.1:5173/#design-preview` shows the
app with fixture data and needs no engine.

**Browser for bots (optional).** `pnpm dev` does not start the browser
node. The requirements and risks under
[Browser for bots](#browser-for-bots) apply here too; read them first.
Then set it up once, from the repository root, while `pnpm dev` is
running and its engine is up:

```sh
dc() { docker compose -p croffle-hot --env-file .env.hot \
  -f deploy/compose.dev.yaml --profile browser "$@"; }
dc build browser
dc up -d --no-deps caddy
dc exec -T engine /cache/target/debug/croffle-engine pair node |
  dc run --rm -T --no-deps browser pair    # prints the node's <ID>
dc exec -T engine /cache/target/debug/croffle-engine grant <ID> browser
dc up -d --no-deps browser
```

Keep `--no-deps`: without it Compose may recreate the running engine
without the settings `pnpm dev` gives it.

- **Reuse.** The pairing and the bots' profiles, with their sign-ins, stay
  in the project's `browser-state` and `browser-profiles` volumes, apart
  from those of the Compose stack. Ctrl-C in `pnpm dev` leaves `caddy` and
  `browser` running, and the node reconnects when the engine is back. Stop
  them with `dc stop browser caddy` and start them again with
  `dc up -d --no-deps caddy browser`; do not pair again. After changes
  under `node/` or `deploy/browser/`, run `dc build browser` and then
  `dc up -d --no-deps browser`.
- **Delete.** `dc down -v` deletes both volumes together with the
  development database.
- **Network.** Neither service publishes a host port; do not add one. The
  browser cannot reach the database directly, but its outbound access is
  not filtered: a bot or a page can reach the internet, this host, and
  your LAN (see [docs/security.md](docs/security.md#browser-node)).

**Port 5173 listens on every IPv4 interface,** including VPN and
container networks. It drops connections from addresses other than
loopback, private, and link-local ones, but every device on your LAN or
VPN passes that check, and the engine sees all of them as the same
private Docker network address. The Vite dev server serves the web
source, not a production build, over plain HTTP, and it is not hardened
for exposure. On a LAN `http://` origin the paired device key is stored
in clear in the browser (see
[docs/security.md](docs/security.md#development-server)). Use `pnpm dev`
only on a trusted network, block port 5173 with a host firewall on any
interface other networks can reach (VPNs included), and never forward
it from a router.
For a loopback-only web server without the engine, use
`pnpm --dir web run dev` (see [web/README.md](web/README.md)).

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
dc exec engine croffle-engine devices          # active ones only: id, kind, active
dc exec engine croffle-engine revoke <ID>      # deletes it; repeating is fine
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
says so, and you then revoke the new device yourself: in Settings →
Devices on another device, where its details show when it was paired, or
with `croffle-engine revoke <ID>`; `croffle-engine devices` lists the
newest entry last. The key survives closing the browser;
"Disconnect" in the app forgets it on that browser, and revoking the
device (in the app or with `croffle-engine revoke`) ends it everywhere.
The key is bound to the exact address: open the app under the same
scheme, host, and port you paired with. On `http://localhost` or
`http://127.0.0.1` the browser keeps the key encrypted under a
non-extractable key in IndexedDB; on a LAN
`http://` address browsers offer no Web Crypto, so the key is kept in
clear in `localStorage`. Either way, script running on that address can
read it; see
[docs/security.md](docs/security.md#m4-app-and-device-keys). Bots give
no AI reply until you connect an AI (node actions such as `/run` still
work): after pairing, open a chat and use the "Connect AI" card (below).
The list on the left holds the chats with all your bots side by side,
like tabs, in an order you set and every device shares (proposed
[ADR 0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md)).
The icon buttons beside the croffle logo at its top are "Organize" and
"New folder".

- **New chat** opens an empty message. "To" starts with the bot you used
  last; choose another, or add more bots for a group chat. The chat is
  created when you send the first message, and it is always a new one
  with its own history, even if you already have a chat with the same
  bots.
- **New bot** creates a bot and opens an empty message to it, ready to
  type. A message you had not sent yet stays and is now addressed to the
  new bot. The list shows a chat with the bot once you send the first
  message. Other paired devices stay on the page they show.
- **Titles** are made in the background from that first message. Rename a
  chat with F2 or from "Actions for <title>"; your name always stays.
- **Order, pins, and folders:** drag a chat above or below another, into
  "Pinned", or onto a folder (after a long press on a phone). From the
  keyboard, Alt+Up and Alt+Down reorder, and Ctrl+X and Ctrl+V (⌘X and
  ⌘V) move a chat into or out of a folder. "New folder" is optional;
  folders only sort, and one folder can hold chats with different bots.
- **Organize** sorts related chats outside folders into folders by their
  titles. A chat without a title yet counts by the start of its first
  message, as the list shows it; that text is compared only in your
  engine. Organize leaves alone what is pinned, what you have moved
  yourself, and what does not belong together; if that is everything, it
  says "No related chats found". "Undo" takes the last one back for an
  hour, unless you changed its result.
- **Archive**, the archive icon on a chat's row, takes the chat out of the
  list and search; it is never deleted. "Undo" in the notice above
  "Settings" or Settings → Other → Archived chats brings it back; until
  then it cannot be opened.

Titles and Organize use the **helper model** in Settings → Other →
Helper model. "Automatic" uses Luna when a signed-in ChatGPT account
offers it, otherwise the default model of a connected account. The first
message of every new chat, and for Organize the saved titles of up to 150
chats, go to that account, which may be another provider than the chat's
bot, and count against its quota. Choose a fixed account there to control
that; if it is signed out, chats are not named, Organize cannot use it,
and no other account is used.

Settings, the theme switch, and Disconnect sit at the foot of the list;
paired devices are in Settings → Devices. The theme you
choose is remembered on this browser or device,
also after Disconnect. On a desktop you can drag the edge of the chat list
(or use the arrow keys, Home, and End on it) to make it wider or
narrower; the width is remembered the same way, and a double click on the
edge restores its default. On a phone the list and a chat show one at a
time.

What a bot works on shows in a small floating view over the open chat.
The "Screen" button in the chat's header pins it: on, the view stays;
off, it opens and closes by itself with the bot's work. With nothing
open, a press also offers a "Preview". The switch below the picture
chooses between "Computer", the desktop of a node, and "Browser", the
bot's own browser on a browser node (see
[Browser for bots](#browser-for-bots)). It starts with the one the AI
used last in a reply that is still running; "Preview" connects to it. If
there are several nodes, or several bots in a group chat, you choose
there too.

When a bot in that chat uses a node's screen or its browser, the view
opens by itself, view-only, and follows the bot from one to the other. It
closes 30 seconds after the work ends, and stays when the bot goes on
within that time; shell and file work does not open it. While it is
pinned or large it stays on what it shows. A view you open with
"Preview", or switch yourself, is pinned; press "Screen" or the pin on
the view again to let it follow the bot and close by itself. Drag it to
another corner (or focus it and press an arrow key). "Stop preview"
closes it and keeps it from opening by itself for the rest of that reply.
Opening another chat closes it too.

"Expand screen" (or a click or tap on it) makes it large, full screen on
a phone, and only there you can act yourself. "Take over" gives you a
computer's mouse and keyboard until "Exit takeover", while the bot can
still act on it too. "Take control" gives you the browser until "Return
control", and the bot's browser actions wait meanwhile. Shift+Esc ends
either. One device at a time can watch a computer; several can watch a
browser (proposed
[ADR 0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) and
[ADR 0082](docs/adr/0082-one-screen-for-computer-and-browser.md)).

"Step screenshots in chat", under the picture and off by default, puts a
small picture of the view into the chat after the bot's steps on that
screen and at the end of its reply; click one to enlarge it. They may show
private content. The newest 12 stay in the memory of that page only, and
go when you turn the choice off, leave the chat, or reload; nothing is
saved or sent to the AI. While you act yourself none are taken (proposed
[ADR 0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md)).

Nodes themselves are managed in Settings → Connections → Nodes and are
the same for every bot; a badge beside Settings means that a node waits
for your approval, and opens that page.

On a phone the app keeps to the part of the screen the keyboard leaves
visible, so the message field stays above it (proposed
[ADR 0059](docs/adr/0059-phone-chat-in-the-visible-screen.md); not yet
tried on a real phone or in Safari). Enter, the "Send" key on a phone
keyboard, sends the message and Shift+Enter adds a line, so a phone
keyboard alone cannot type a new line.

In a group chat, just write: the chat's lead answers at once. When
another participant suits part of your message better, or you ask for
several views or speak to everyone, the lead can bring others in; they
answer right after it, without a mention in the chat. To judge that, the
lead's AI also gets a short part of each participant's SOUL (proposed
[ADR 0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md); not
tried with a real AI CLI).

To choose yourself, start the message with one or more mentions, or with
`@all` for every participant; everyone you name answers at the same
time, each with its own saved model, and "Stop all replies" stops them
together (proposed
[ADR 0064](docs/adr/0064-several-group-members-answering-at-once.md)).
Type `@` at the start to list the participants and "Everyone (@all)",
then pick with the arrow keys and Enter, a click, or a tap (Escape
closes the list), or use "Mention a participant". Participants with the
same name are numbered, such as "Helper (1)". A mention that names
a participant gets a soft blue background, in the field, in the sent
message, and in a bot's reply that starts with one; a message whose
leading `@` names no one cannot be sent. A command such as `/run` goes
to one participant: the one you mention, or else the lead. A bot you
mention alone can bring in others like the lead. Either may also ask
other participants by starting its reply with their mentions and a
question; those brought in answer once and bring in no one further
(proposed
[ADR 0054](docs/adr/0054-one-visible-question-between-group-members.md)).
To start a group chat, press "New chat" and add two or more bots under
"To"; the first one is the lead.
Ordinary chat messages show basic Markdown: bold `**`, italic `*`,
strikethrough `~~`, inline code `` ` ``, quotes `>`, lists, headings, and
fenced code, with line breaks kept; only `http` and `https` links become
links, HTML is not interpreted, and images are not loaded. Commands,
approvals, and tool output stay literal. To format a draft, select text,
open the formatting tools by right-clicking
in the composer, pressing Shift+F10 or the context-menu key, or tapping
"Formatting" on a touch screen, and pick Bold, Italic, Strikethrough,
Inline code, or Quote (hover or focus one for its name and any
shortcut); Escape or a click outside closes them. Ctrl+B or ⌘B for bold
and Ctrl+I or ⌘I for italic work without opening them.
The message is sent exactly as typed, and the "Copy message" and "Quote
reply" quick actions (right-click a message) keep its source Markdown,
with hidden characters spelled out. "Copy message link" in the same menu
copies a link to that message, described after the address table below.
Settings opens on Appearance, with Privacy, Bot settings, AI Accounts,
Nodes, Devices, MCP servers, Integrations, OLLO, Helper model, and Archived chats in the rail on its left; "Search
settings" (or Ctrl+F or ⌘F) finds a setting by name. On a phone it shows the page list first, and
"Back to settings" returns to it. "Bot settings" expands in the rail to
list every bot under it (proposed
[ADR 0056](docs/adr/0056-bots-in-the-settings-sidebar.md)); choose a
bot to open its page with its "Model order" and "Approvals". There is no
Save button: a switch, a
choice, or a new order is stored at once, a text field when you press
Enter or leave it, and a failed save says so with a button to retry.
Removing an account or revoking a device still asks first.

The address bar names the chat or Settings page you are on, so you can
copy it, bookmark it, reload it, or open it in a new window and land on
the same page. The browser's Back and Forward buttons move between the
pages you opened. Each address starts with your engine's own, for example
`http://localhost:8080`:

| Address | Opens |
|---|---|
| `/` | croffle, which picks the page to show. |
| `/chats/16` | That chat; the number stays the same when you rename or move it. |
| `/chats/16/messages/2048` | That chat, at one message. |
| `/chats/new` | A new, empty chat. |
| `/chats` | The chat list, on a phone. |
| `/settings/appearance` | Settings → Appearance; every page has its own name. |
| `/settings/bot-settings/2` | The page of bot number 2 in Bot settings. |
| `/settings` | The list of Settings pages, on a phone. |

Settings opens over your chat, and closing it brings that chat back. Its
address does not name the chat, so in a new window croffle picks the page
behind it.

An address gives no access by itself: it works only in a browser paired
with the same engine at the same address; any other asks to be paired
first. It never holds a message or draft, so text you have not sent stays
in the window where you typed it. A link to an archived chat does not
open it: restore the chat first in Settings → Other → Archived chats.

**Link to a message.** Right-click a message, yours or a bot's, and
choose "Copy message link".
With the keyboard, focus the message and press Shift+F10 or the
context-menu key. When a reply is split into several messages, each one
has its own link.

Opening the link shows the chat at that message and marks it for a
moment. An older message is loaded from the chat's history first. If it
cannot be loaded you can retry, and if it is not found croffle says so.
"Jump to latest" returns to the end of the chat.

Like every address here, the link works only in a browser paired with the
same engine at the same address: one copied from `http://localhost:8080`
opens only on that computer. It holds the chat's and the message's
numbers, not the text.

Over plain HTTP on a LAN address, browsers may refuse to copy. croffle
then shows the link selected, so you can copy it yourself. "Copy message"
is not offered there.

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

Sign accounts in from the chat: while a bot is not connected or has no
signed-in account of its provider, its chat shows a "Connect AI" card
that leads with one step: sign a signed-out account in again, choose a
signed-in account ("Use Work · Codex"), or sign in.
"Sign in with Claude" or "Sign in with ChatGPT (Codex)" creates an
account named "Claude 1" or "ChatGPT 1"
(rename it later) and runs the CLI's own login in a dialog that walks
through "Prepare", "Sign in", "Verify", and "Done": press "Open
sign-in page", sign in there, then enter the shown code on that page
(ChatGPT) or paste the page's code back into the dialog (Claude); the
dialog then verifies the connection (shown for at least about 600 ms)
and says "Claude is connected" or "ChatGPT is connected". The link and
code are shown only on that device. On a fresh engine where nothing was
chosen yet, this first sign-in also makes that provider the default;
otherwise nothing changes on its own and the new account can be chosen
under the message field. The chat adds no line of its own after a
sign-in; the dialog's "Done" is the confirmation. Settings stays the full manager, with "AI Accounts"
(add, sign in, check, rename, remove) and "Bot settings" (its bots
listed under it in the sidebar; each bot's page has its "Model order"
and "Approvals").
Any number of
Codex and Claude Code accounts can exist.
Each account's login stays in its own `0700` directory on the
`ai-profiles` volume, which is therefore as sensitive as the accounts'
passwords; PostgreSQL holds only metadata (provider, name, status, last
check, directory name), never a token. Per bot you list the models to
try in order, each step one account (Codex or Claude Code, in any mix)
with its model ("Auto", a model the account's CLI reports, or a custom
ID), its effort ("Auto" or a level the CLI reports for that model),
and, where the CLI reports it for that model, a Fast mode toggle; the
same account may appear again with another model. croffle ships no
model, effort, or Fast mode list of its own: the engine asks each
signed-in account's CLI (no prompt, no turn) and, when it cannot, the
app still offers "Auto", the saved values, and custom IDs. Fast mode
costs more (usage credits or more of the plan's allowance) and croffle
does not check that the plan includes it. On a
signed-out, rate limited, or exhausted account the engine moves to the
next step before the reply starts, never after it has started. A bot
always has at least one step: until an account is chosen it shows
"Choose an account" with "Auto" and cannot answer (croffle never picks
another account for it), and removing an account removes its steps,
leaving that same step when none is left. Whether a model or effort
works for a turn is still up to the provider. Under the message field,
one "<account> · <model>" button (for example "Work · Auto") opens the
signed-in accounts ("Default" first, which follows the saved order),
then the chosen account's models; "Effort for this chat" and Fast mode
sit beside it. These choices last for that conversation in this page's
memory only; they save nothing and other devices keep the saved order.
A model picked there runs on that account alone: if it is signed out
or removed, the message fails instead of reaching another account, and
an engine from before this change is not sent such a message (the text
stays in the message field). The chat header shows no AI status any
more; the Connect AI card's "Use …" and "More accounts" still choose
an account for the bot and save it. Replies stream
to every device, and
"Stop" cancels them. `CROFFLE_AI` (`codex` or `claude`; empty or unset,
the default, leaves bots not connected) only sets the default provider
once, for a fresh database; `echo` is no longer accepted and stops the
engine at startup.

Versions and digests are pinned in `deploy/engine.Dockerfile`; to change
Codex, pass all three together, for example `dc build --build-arg
CODEX_CLI_VERSION=<VERSION> --build-arg CODEX_CLI_SHA256_AMD64=<SHA256>
--build-arg CODEX_CLI_SHA256_ARM64=<SHA256> engine` with digests from the
official release; Claude Code takes `CLAUDE_CLI_VERSION` and is checked
against Anthropic's signed release manifest. `dc` is the function defined
above.

The engine and the CLIs have outbound network access by default and can
then reach your LAN and the Docker host; `deploy/compose.isolated.yaml`
removes all egress (then no AI answers, only node actions), and
[docs/ai-engines.md](docs/ai-engines.md#restricting-egress) has a host
firewall recipe. That document also covers upgrading, multiple accounts,
the events a reply writes, and the manual check with real accounts; see
also [docs/security.md](docs/security.md#m6-ai-clis-and-accounts) and
[ADR 0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md).
Real CLI behavior is unverified until that manual check has been run.

### Integrations: Composio

Optional
([ADR 0070](docs/adr/0070-optional-integration-providers.md)); not run
against a real Composio project yet. Bots can use your Gmail, GitHub,
Google Calendar, and other app accounts through
[Composio](https://composio.dev). MCP servers work without it, and
croffle contacts Composio only once you add a project.

**Know this first.** Composio is a cloud service. It stores the sign-in
to each app you connect and receives what your bots send to and read
from it; by default it
[keeps that content in its logs for up to one year](https://docs.composio.dev/docs/security/data-retention).
Results also go to the AI provider of the bot that uses them. By default
bots call tools without asking, sending mail included; to approve each
call, set the bot's "Commands and files" to Manual under Settings → Bot
settings.

The engine encrypts your Composio key with its own
[secret key](#the-engines-secret-key). There is nothing to set up for
that, but back that key up.

**Connect.** Use a web browser; the desktop app cannot open the sign-in
pages. Over plain HTTP from another device the key crosses the network
unencrypted, and someone who can change the traffic could also swap the
sign-in link. Do this only on a network you trust; `https`, or
`http://localhost:8080` on the engine's own computer, is safer. An engine
reachable from the internet must be behind HTTPS.

1. Open Settings → Connections → Integrations. "Get a key from Composio"
   opens Composio's API keys page. Use a project API key (`ak_…`), best
   from a project used only for croffle, not a user key (`uak_…`).
2. Paste it under "Project API key" and choose "Connect Composio".
3. "Use existing" lists what is already connected in that Composio
   project; pick a connection and no new sign-in is needed. For anything
   else use "Connect new": pick an app, choose "Sign in to …", finish on
   Composio's page in the new tab, and come back. With nothing to use, the
   app list opens by itself.
4. Check the account, give it a label such as Work, choose its bots, and
   choose "Add account".

"Connect app" opens the same choice again at any time, also for a project
you added earlier. Add one account at a time, a second one of the same app
included; "Add profile" adds another Composio project. Accounts can be
given to bots separately, and each bot's settings page lists its own.

**Existing connections**
([ADR 0091](docs/adr/0091-use-existing-composio-connections.md),
proposed). The list shows every active connection of the project that
croffle does not have yet, other people's included. No bot can use one
until you add it and choose its bots. If croffle asks for the "Composio
User ID", enter the user ID under which the connection was made in
Composio; a connection works only for its owner unless it is shared.
Composio keeps managing these connections: croffle can remove one from its
own list, but does not reconnect, revoke, or delete it.

**Several accounts of one app.** A bot that has more than one asks in the
chat which to use, once per request, before anything is sent. This is not
an approval of what it then does. Scheduled and other automatic work
cannot ask and stops there, so give such a bot only one account of the
app. After you take one of two accounts away, the bot keeps asking until
you choose "Use … without asking" on the Integrations page.

**Disconnect.** The bin beside an account offers "Remove and revoke
access", which also asks Composio to give up and delete the sign-in, and
"Remove from croffle", which leaves it at Composio. An account added with
"Use existing" can only be removed from croffle; to end its access, delete
it in Composio. Removing a profile leaves its accounts signed in at
Composio too. A sign-in you finished there but did not add in croffle also
stays in your Composio project, where "Use existing" can find it.

| What you see | What to do |
|---|---|
| "Composio refused this key" | Copy a project API key again. Projects in Composio's EU region are not supported. |
| "Sign-in expired. Reconnect needed." | Choose "Reconnect" and sign in as the same person. Where Composio does not report a unique identity (today all but Google and GitHub accounts), it becomes a new account without bots. |
| The sign-in of an account added with "Use existing" expired | Repair the connection in Composio. If the account still does not work, remove it from croffle and add it again with its label and bots. |
| "This key could not be shown to belong to the same Composio project" | A new key must reach an account the profile already has. For another project, add a profile. |
| "Composio or the engine could not be reached" for every account of a profile, after restoring a backup | The profile's stored key may be missing from the backup. Use "Replace key". |
| An app is missing under "Connect new" | Only apps that Composio offers a ready sign-in for are listed; ones that need your own OAuth app or an API key are not. Connect those in Composio, then choose "Use existing". |
| A connection is missing under "Use existing" | Only active, enabled connections of that profile's project that croffle does not have yet are listed. Load further pages if there are any, and check the connection in Composio. |

Limits: 16 profiles and 64 accounts. See
[docs/security.md](docs/security.md#integrations) for what is protected
and what is not.

### Discord, Slack, and webhooks

Connect a Discord or Slack bot to one of your croffle bots under
Settings → Connections → Channels. People you list can then talk to it
there, by mention, by keyword, or freely, in the channel or in threads,
and it can post on its own, for example every morning. Webhooks let other
services hand a bot an event or receive one from it. People outside can
only talk with the bot: their messages are answered without tools or
nodes, and without the bot's memory or your profile unless you turn those
on, which can disclose them to everyone in the conversation. You can
change which bot answers. While the bot works on an answer, Discord and
Slack show that it is typing. The app does not show what is said in a
channel, nor the results of incoming webhooks.

Tokens are entered in the app and stored encrypted. Over plain HTTP they
cross the network unencrypted, so prefer HTTPS and otherwise use only a
network you trust. Setup, step by step:
[docs/channels.md](docs/channels.md); risks:
[docs/security.md](docs/security.md#channel-connections). This is
proposed
([ADR 0076](docs/adr/0076-channel-connections-owned-by-one-bot.md)) and
has not been run against real Discord or Slack or a real webhook sender.

### Connected apps: other AI apps talking to a bot

An AI app outside croffle, such as a coding agent, can write to one of
your bots, ask it questions, and request tasks, if it supports remote MCP
servers with OAuth. This is proposed
([ADR 0077](docs/adr/0077-external-ai-apps-connect-to-a-bot.md)) and has
not been run against a real AI app. It is the opposite of Settings →
Connections → MCP servers, where your bots use outside tools.

**Address.** There is one for all bots: croffle's own HTTPS address plus
`/mcp`, for example `https://engine.example.com/mcp`. The page below shows
it to copy.

- With the Compose stack, HTTPS is needed also on the same computer:
  `http://localhost:8080` does not work for this. Start the `https`
  profile from the [quick start](#quick-start) and use
  `https://localhost:8443/mcp`; the AI app must trust the root certificate
  copied there.
- For other computers, add an HTTPS site with your own name and
  certificate to the engine's Caddy that imports
  `deploy/caddy/engine-proxy.caddyfile`. Another HTTPS proxy in front of
  the plain HTTP port does not work.
- An engine run without Docker also takes
  `http://127.0.0.1:3000/mcp` from the same computer.
- The app must return from the sign-in to an `https` address or to
  `http` on its own computer (`127.0.0.1`, `[::1]`, or `localhost`). Apps
  that return through a custom scheme such as `app://callback` cannot
  connect. An app that picks a new port for each sign-in has to use
  `127.0.0.1` or `[::1]`; with `localhost` the port must stay the one it
  registered.
- Apps that run in the cloud cannot reach an engine on your local network.
  `CROFFLE_ALLOW_PUBLIC=1` would admit them, but opens all of croffle to
  the internet, not only this address.

**Connect.**

1. Open croffle at that same address in your browser and pair it if it is
   not paired there yet; `http://localhost:8080` and
   `https://localhost:8443` count as different places.
2. Add the address to the AI app as a remote (HTTP) MCP server, and start
   its sign-in. croffle opens in the browser.
3. Check the address the app returns to, since its name is not verified.
   Choose the bot under "Bot it may reach", untick what the app does not
   need (everything it asked for starts checked), and press "Allow
   access". Press "Deny" for a request you did not start.

The bot belongs to the connection. To use another bot, connect again and
choose it there. Many apps keep one sign-in per address, so a new one
replaces the old; disconnect the one you no longer use.

**Use.** Everything is under Settings → Bot settings → the bot:

- **Shared with apps** holds the bot's profile, which every connected app
  can read, and shared notes, which apps with that permission can search.
  Put nothing private there. The app gets neither your chats nor the bot's
  memory or documents, so the bot answers its questions from these alone.
- **App inbox** holds messages, information, and task requests waiting for
  you; press "Refresh" to see new ones. Nothing runs by itself: do a task
  yourself or with your bot and choose "Send result", or choose "Decline".
  Information becomes a shared note only with "Save as note".
- **Connected apps** lists the apps. "Manage" changes permissions, writes
  to the app, and disconnects it. The app sees your message only when it
  next checks its inbox; croffle cannot wake it. Disconnecting deletes
  what was exchanged with that app, and so does revoking the device you
  approved it with.

A question can be refused while the bot is busy in a chat; the app has to
ask again. An app can ask at most 30 questions an hour, and they use the
bot's AI account.

| What you see | What to do |
|---|---|
| No URL under "MCP server URL", or the app gets `403` | croffle is open over plain HTTP. Use the HTTPS address, as above, also instead of `http://localhost:8080`. |
| The app reports a certificate error | Make it trust the certificate of your HTTPS site, or Caddy's local root. |
| The consent request is no longer valid | It lasts 10 minutes. Start the sign-in again in the app. |
| The app is signed out | A connection ends after 90 days without use, when disconnected, or when the approving device is revoked. Connect again. |

See [docs/security.md](docs/security.md#connected-apps) for what is
protected and what is not.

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

**Channels.** This is the older way to link a room, through environment
variables, and the only one for Telegram; for Discord and Slack bots that
answer people, see [above](#discord-slack-and-webhooks). Each platform
receives messages from exactly one linked
room over an outbound connection (no webhook, no public port) and stores
them with the default bot's conversation. The app does not show them.
They never run anything and never authorize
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
skipped. To know what was said, ask the bot in the app.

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
are sent without approval; when the bot's "Channel messages" approval
is Manual, a post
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
On the "OLLO" page of the app's Settings you enter a
one-time code from OLLO (a masked field the app does not keep); the
engine keeps the resulting session only in memory (a restart logs out)
and, while logged in, sends one push per new approval request that says
only that an approval is waiting (only with
a bot's approvals set to Manual; the default makes none). Logging out
stops pushes at once.

**Telemetry and crash reports.** On first use after pairing, the app asks
"Share usage and crash reports?" with "Send usage and crash reports"
switched on; "Save choice" records the answer for the whole engine, and
any paired device can change it at any time with the "Usage and crash
reports" switch on Settings → Privacy. Nothing is sent before that
answer, after an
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

**Mac bundle.** For a Mac that should need no Rust, developer tools, or
installer, build a ready-to-run bundle once, on a Mac with macOS 14 or
later, Rust, and Apple's developer tools (see "Build tools" below):

```sh
bash image/package-macos.sh croffle-node-0.0.0-macos-arm64.tar.gz
```

It is for the processor type of the Mac that builds it (`arm64` for
Apple silicon, `x86_64` for Intel). The script downloads the pinned Cua
Driver release and checks its SHA-256 and signature; to use a copy you
already have, pass it as the second argument. Cargo may still download
crates. An existing output file is never replaced. The bundle unpacks to
one folder:

```text
croffle-node-0.0.0/
  croffle-node     the compiled node
  CuaDriver.app    the official app, unmodified, signed by Cua
  LICENSE          croffle-node's licence
  licenses/        notices for Cua Driver and the Rust code in the node
```

Without a Mac to build on, start the `macos-node` workflow by hand in
GitHub Actions. It builds both processor types and keeps them for 14 days
as the artifacts `croffle-node-macos-arm64` and
`croffle-node-macos-x86_64`; it publishes nothing. GitHub offers it only
once the file is on the default branch, and it has not run yet. How to
use a bundle is under "AI control and vision with Cua Driver".

**Pair from the app.** In Settings → Connections → Nodes, "Add node" creates a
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

A paired node is pending until a device approves it in Settings →
Connections → Nodes (every scope but Browser preselected; scopes can be
edited or withdrawn later; a badge beside Settings leads there while a
node waits),
which calls `POST /api/nodes/{id}/scopes` `{"scopes":0..15}` (1 `shell`,
2 `files`, 4 `screen`, 8 `browser`), or the operator runs
`croffle-engine grant`. The
node also limits itself with `CROFFLE_NODE_SCOPES`
(default `shell,files`, on macOS `shell,files,screen`; an explicit list
such as `shell,files` or `none` always wins; `browser` is only ever
offered when listed). In chat, `/run`,
`/read`, `/write`, and `/computer` go to the only eligible node or to
`@<node-id>`, for example `/run@2 ls`. By default risky commands and
`/computer` run without asking (see "Approvals are off by default"
above); grant `shell` and `screen` only where that is acceptable.
Plain `http` links are for a trusted LAN only; elsewhere use `https`.

A node is shown by its computer's host name once `croffle-node run` has
connected, and as "Unnamed node" before that. To give it another name, open
Settings → Nodes or Settings → Devices, open the node's details, and
type in its name field; Enter saves it, and an empty name goes back to
the host name. Commands still take the number, as in `/run@2 ls`, which
the app does not show: `croffle-node pair` prints it, and
`croffle-engine devices` lists the numbers of all devices and nodes. The
engine and the node can be updated in either order; until both are, the
host name does not show.

Screen (unverified on real desktops): the floating screen in a chat shows
a node's screen through the relay `GET /api/nodes/{id}/screen` as a
view-only preview or, expanded and after "Take over", with your mouse and
keyboard.
On Linux and Windows set `CROFFLE_VNC_PORT` to a VNC server listening on
the node's `127.0.0.1`; on macOS the node has its own screen (see
"Screen on a Mac" below). Separately, Cua Driver lets the AI agent act
on and look at the screen (next section).

### AI control and vision with Cua Driver

Unverified against a real Cua Driver, desktop, or model (proposed
[ADR 0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md)).
It is off unless you choose it when you start the node, and the node
sends no screenshot by itself; the AI gets one only when it calls
`computer_observe`.

**On a Mac with the bundle.** Nothing to install or build (proposed
[ADR 0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md);
not yet run on a real Mac). You need macOS 14 or later and the bundle for
your Mac's processor (see "Mac bundle" above):

1. Unpack it where you like and keep `croffle-node` and `CuaDriver.app`
   in the same folder. Open Terminal in that folder, in your desktop
   session (not over SSH). `croffle-node` is not notarized by Apple, so
   macOS may block a copy you downloaded with a browser until you allow
   it in System Settings → Privacy & Security.
2. The first time only, pair: in "Add node" choose macOS and "Let AI see
   and control this Mac", copy the link, and run
   `pbpaste | ./croffle-node pair`, or `./croffle-node pair` to paste it
   at a prompt. If this Mac is already paired, skip this step and stop
   the running node; the bundle uses the same pairing.
3. Grant the node Screen in the app. The agent's `/nodes capabilities`
   then lists `computer` and `computer_observe`, always together.
4. Start it:
   `mkdir -p ~/croffle-work && CROFFLE_NODE_ROOT="$HOME/croffle-work" ./croffle-node run --computer-use`
5. The first time, Cua Driver's own window should ask for Accessibility
   and Screen Recording. Allow both for `CuaDriver` in System Settings →
   Privacy & Security. They belong to Cua Driver, not to your terminal,
   and are separate from the grants for the live screen ("Screen on a
   Mac" below). Until both are on, the AI's screen tools say that they
   are waiting; the rest of the node works.

The bundled driver starts and stops with the node, also when the node
crashes. Each start checks that the app is unmodified and signed by Cua,
and the node never uses another copy when the one in the folder fails
that check.

**The AI cursor.** On a Mac, with the bundle or the installed app, Cua's
own cursor is meant to show where the AI clicks, moves, scrolls, or types
(not yet seen on a real Mac). It fades
after about 15 seconds without use. The Mac's real pointer still moves
when the AI clicks, moves, or scrolls, so expect the two to get in each
other's way if you use the Mac at the same time.

**On a Mac from a checkout.** The earlier way still works, for example if
you build croffle yourself (proposed
[ADR 0069](docs/adr/0069-cua-driver-bundled-with-the-macos-node.md);
not yet run on a real Mac):

1. Install, in your croffle checkout: `bash node/install-macos.sh`. It
   needs macOS 14 or later, Apple's developer tools with Swift (see
   "Build tools" below), and `cargo` on `PATH`. It puts the official,
   signed `CuaDriver.app` in `/Applications` and installs
   `croffle-node` with `cargo install --locked --force`. When it needs
   the app, it downloads the pinned driver release from GitHub and checks
   its SHA-256. It pairs nothing, asks for no permission, changes no
   shell profile, and uses no `sudo`. "Add node" in the app does not show
   this line.
2. Allow the driver's permissions:
   `DO_NOT_TRACK=1 /Applications/CuaDriver.app/Contents/MacOS/cua-driver permissions grant`,
   then switch on Accessibility and Screen & System Audio Recording for
   `CuaDriver.app` in System Settings → Privacy & Security. These are
   the driver's own grants, separate from the terminal's grants for the
   live screen in the app ("Screen on a Mac" below). Clicks need screen capture
   too, because coordinates come from a screenshot.
3. Start the node from a terminal in your desktop session (not over
   SSH):
   `CROFFLE_NODE_ROOT="$HOME/croffle-work" croffle-node run --computer-use`.
   With no `CuaDriver.app` beside `croffle-node`, it uses only
   `/Applications/CuaDriver.app` and checks its signature
   (Cua AI, team `YCK386LBJ7`, `com.trycua.driver`) once at start;
   `CROFFLE_CUA_DRIVER` is ignored with `--computer-use`. Without the
   flag the node starts as before: AI control only with a
   `CROFFLE_CUA_DRIVER` you set yourself, otherwise off; the app's plain
   macOS start line empties it.
4. Grant the node Screen in the app, as above.

**On Linux and Windows (your own driver).**

1. Install [Cua Driver](https://cua.ai/docs/cua-driver/quickstart)
   (MIT) yourself as the node's user, inside its desktop session;
   croffle does not install, pin, or update it there. Read upstream's
   install script before you run it: it may also connect the driver
   straight to Claude Code or Codex on that machine, outside croffle.
   Consider `cua-driver telemetry disable`.
2. Start the node from a terminal in that desktop session with
   `CROFFLE_CUA_DRIVER` set to the driver's absolute path
   (`command -v cua-driver` prints it), for example
   `CROFFLE_CUA_DRIVER="$HOME/.local/bin/cua-driver" CROFFLE_NODE_ROOT="$HOME/croffle-work" croffle-node run`.
   Keep that file writable only by you: the node runs whatever it
   names. The same still works on a Mac without `--computer-use`.
3. Check the line `croffle-node run` prints at start: AI control is on
   (with the driver's path) or off with the reason: Screen not among the
   node's own scopes, `CROFFLE_CUA_DRIVER` unset or empty, a relative
   path or bare name, a missing path or one that is not a file, or a
   file that is not executable or not accessible. "On" only means the
   path is usable. The node reads the variable at start, so restart it
   after changing it.
4. Grant the node Screen in the app, as above.

**If the AI cannot see or act.**

- `croffle-node run --computer-use` stops at start with a message: it
  names the next step. The `CuaDriver.app` beside `croffle-node` is
  modified, not signed by Cua, or too old: unpack the bundle again. No
  app there or at `/Applications/CuaDriver.app`: keep the bundle's two
  parts together, or run the installer from a checkout. The app in
  `/Applications` is not signed by Cua or was modified (also a symbolic
  link): move it aside and run the installer again.
  `CROFFLE_NODE_SCOPES` without `screen`: unset it or add `screen`. On
  Linux or Windows the flag is refused; use `CROFFLE_CUA_DRIVER`.
- "Cua Driver is waiting for macOS permissions" (bundle): follow its
  window on the Mac and allow Accessibility and Screen Recording for
  `CuaDriver`.
- "computer use backend is still starting" (bundle): nothing was sent;
  try again in a few seconds.
- The start line says off (plain `run`): fix the reason it names and
  start the node again. A call then fails with "computer use is not
  configured on this node".
- `/nodes capabilities` lists neither tool: the node is not running,
  started with AI control off, or lacks Screen in the app.
- Only `computer`, no `computer_observe`: the node or the engine
  predates AI vision. Update the engine and the node (on a Mac use a new
  bundle or `bash node/install-macos.sh`), and start it again.
- Both are listed but calls fail with another "computer use backend …":
  with the app in `/Applications` run
  `DO_NOT_TRACK=1 /Applications/CuaDriver.app/Contents/MacOS/cua-driver permissions status`
  (elsewhere `cua-driver permissions status`), allow what is missing for
  the driver, and try again. Allowing Screen Recording for your
  terminal does not cover the driver.

**Installer messages on a Mac.** The installer never replaces, moves,
or deletes an app it did not just install. An `/Applications/CuaDriver.app`
signed by Cua at 0.78.0 or later is kept. An older one: quit Cua Driver,
move it to the Trash yourself, and run the installer again. Anything
else at that path (another app, another signer, a modified copy): move
it out of `/Applications` yourself first. `/Applications` not writable
for you: an administrator has to run it once. A checksum mismatch or
unexpected archive contents install nothing; run the installer again.
Missing developer tools, Swift, a macOS 14 SDK, or `cargo` are named with
what to install. It refuses to run as root or with `sudo`. When it
installs the app, Cua Driver's `LICENSE` and
`THIRD_PARTY_NOTICES.md` go to
`~/Library/Application Support/croffle/cua-driver-rs-0.78.0/`.

The agent sends `/computer` through croffle's tool: inputs such as
`{"type":"click","x":10,"y":20}` and observations
`{"type":"screenshot"}`, `{"type":"list_windows","app":"Safari"}`,
`{"type":"get_window_state","pid":…,"window_id":…}`, and
`{"type":"zoom","pid":…,"window_id":…,"x1":…,"y1":…,"x2":…,"y2":…}`.
Screenshots are at most 1280 pixels on the long edge, and click
coordinates are pixels of that desktop screenshot. A zoom takes a fresh
window snapshot first, so its corners are pixels of that window's
1280-pixel screenshot. One image of at most 4 MiB per look; a window
without a screenshot (for example on native Wayland) fails, unless the AI
asks for its accessibility tree alone with `"screenshot":false`. The desktop
screenshot covers the primary display only. You can type `/computer` inputs in chat
yourself, but an observation you type is refused (`invalid`): there is
nowhere to show you the picture; use "Screen" in the chat instead. The chat
never shows the picture either, only a line such as "Checked the screen"
or "Couldn't check the screen".

**Working beside the AI.** The AI can click, scroll, and type in one
window in the background, so you can use another window meanwhile
(proposed
[ADR 0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md);
not tried with a real Cua Driver). It names the window with `pid` and
`window_id`, and click coordinates are then pixels of that window's
picture. Not every app or system allows this, for example not for a
minimized window on a Mac. The action then fails, and the AI should ask
you instead of taking over what you have in front. Tasks on the desktop
itself still use your real pointer and keyboard. The AI has to have looked
at that window or the desktop in the last two minutes, or croffle refuses
the input; only a desktop input that is the very first thing it does on
that screen in a reply still goes through. With approvals set to Manual,
approve within that time, or the AI has to look and ask again.
This needs the engine and the node of this version; an older node refuses
inputs to a window.

**What this sends where.** By default the agent looks and clicks
without asking, also in scheduled turns; set the bot's "Computer use"
approval to Manual to approve each one (the card shows the request,
not the picture). A screenshot holds whatever is on screen, passwords
and tokens included: croffle's secret guard checks text only, never
images. Images go to Anthropic or OpenAI under the bot's signed-in
account and stay in that CLI's session files in the account's profile
directory, which archiving the chat does not remove. Codex models
without image input get a placeholder instead; with Codex's code mode
the model has to open the image itself. An image near 4 MiB may exceed
Anthropic's per-image limit; normal captures are far smaller.

### Screen on a Mac

On macOS (14 or later) `croffle-node` captures the main display itself
and posts your "Take over" input as mouse and keyboard events; no VNC
server, port, or password is needed (proposed
[ADR 0051](docs/adr/0051-built-in-screen-on-macos-nodes.md); not yet
built or run on a real Mac, so treat it as untested).

**Build tools.** Besides Rust, the build needs Apple's Swift tools 5.9
or later and a macOS 14 or later SDK; full Xcode is recommended (the
Command Line Tools from `xcode-select --install` also carry them). Build
with `MACOSX_DEPLOYMENT_TARGET=14.0`, as the app's macOS install command
does.

**Update a node that is already paired.** Pairing and the node's
approval stay as they are; the state file is not touched:

1. Stop the running node with Ctrl-C.
2. In your croffle checkout, rebuild and replace the binary:
   `MACOSX_DEPLOYMENT_TARGET=14.0 cargo install --locked --force --path node`,
   or, for AI control with the driver in `/Applications`,
   `bash node/install-macos.sh`. With the Mac bundle, unpack the new one
   instead and use its `./croffle-node`; nothing is built (see "AI control
   and vision with Cua Driver").
3. Unset `CROFFLE_VNC_PORT` unless you want your own VNC server (see
   below). If you set `CROFFLE_NODE_SCOPES` yourself, add `screen` to
   it or unset it.
4. In the app, make sure the node's scopes include Screen (approving a
   node preselects it; you can edit scopes later in Settings →
   Connections → Nodes), or run
   `dc exec engine croffle-engine grant <ID> shell,files,screen`.
5. Start it again, from a terminal in your logged-in desktop session
   (not over SSH): `CROFFLE_NODE_ROOT="$HOME/croffle-work" croffle-node run`,
   or with `--computer-use` at the end if you use AI control.

**Permissions on first use.** The node asks macOS for nothing at start.

- *Screen Recording*: the first time the app opens the screen, macOS
  asks to allow screen recording, that attempt ends with "The node is
  offline or does not offer its screen.", and the node prints
  `croffle-node: Screen Recording is not allowed; …`. macOS usually
  names the app that started the node (Terminal, iTerm2, …), not
  `croffle-node`. Allow it in System Settings → Privacy & Security →
  Screen & System Audio Recording (Screen Recording on older versions),
  quit and reopen that app if macOS asks, start the node again, and open
  Screen again.
- *Accessibility*: needed only for "Take over". Your first click or key
  makes macOS ask; nothing is sent and the screen closes. Allow the same
  app in System Settings → Privacy & Security → Accessibility, then open
  Screen and take over again (restart the node if input still does
  nothing).

Both grants cover everything that terminal app runs. Turn them off in
the same places when you no longer need them.

**Take over versus AI control.** "Take over" is you: your mouse and
keyboard from the app, posted by `croffle-node` itself. The AI agent and
`/computer` never use that path; they need Cua Driver
(`croffle-node run --computer-use` with the app from the Mac bundle or
`node/install-macos.sh`, or your own `CROFFLE_CUA_DRIVER`), which
macOS asks to allow separately, and by
default they act without asking, unless the bot's "Computer use"
approval is Manual. The AI sees the screen only through Cua Driver's
screenshots (see "AI control and vision with Cua Driver"), never
through this preview.

**What granting Screen means on a Mac.** Every active paired device can
watch the whole main display while it is open, and once Accessibility
is allowed, take over as your logged-in user. Preview versus "Take over"
is only the state of the app's viewer, not a second permission. Grant
Screen only to nodes and devices you trust with that, and withdraw it
in the app or with `croffle-engine grant <ID> shell,files`. See
[docs/security.md](docs/security.md#m3-nodes).

**Your own VNC server instead.** Setting `CROFFLE_VNC_PORT` to a valid
port relays a VNC server on `127.0.0.1` as on Linux. A set but invalid
value (for example empty) turns the screen off instead of falling back
to the built-in one.

**Troubleshooting.**

| What you see | What to check |
|---|---|
| "This node does not allow screen viewing." | The node's scopes in the app lack Screen (step 4). |
| "The node is offline or does not offer its screen." | The node is not running, `CROFFLE_NODE_SCOPES` lacks `screen`, the binary predates this change, `CROFFLE_VNC_PORT` is set (wrong port or invalid), Screen Recording is not allowed yet (the node's terminal says so) or the node was not restarted after allowing it, macOS is older than 14, or the node was started outside your desktop session. |
| The screen closes on your first click or key in "Take over" | Accessibility is not allowed for the app that started the node. |
| The AI cannot see or click | See "If the AI cannot see or act" above; the macOS grants of the live screen do not cover Cua Driver. |
| "Another device is viewing this screen." | One viewer per node: stop the other preview. |
| The preview ends while the Mac's display sleeps or is blanked | Expected: wake the display and open Screen again. |
| Swift bridge errors while building | Install or update Xcode; check the Swift and SDK versions above. |

### Browser for bots

An optional Compose service runs a **browser node**: each bot gets its
own Chromium there with a persistent profile, so cookies and site data
survive restarts; open tabs may not.
It is separate from Screen and Cua Driver and needs no desktop (proposed
[ADR 0079](docs/adr/0079-browser-for-bots-on-a-node.md)). It needs Docker
Engine 28 or later and Compose 2.33.1 or later, on `linux/amd64` or
`linux/arm64`. Read
[docs/security.md](docs/security.md#browser-node) first: by default a bot
acts on every site it is signed in to without asking.

Set it up once, from the repository root, with the stack's `.env` filled
in:

```sh
dc() { docker compose --env-file .env -f deploy/compose.yaml \
  -f deploy/compose.browser.yaml "$@"; }
dc build engine browser   # both: an older engine refuses a browser node
dc up -d engine caddy     # recreates them with the new image and network
dc exec -T engine croffle-engine pair node | dc run --rm -T browser pair
dc exec engine croffle-engine grant <ID> browser
dc up -d
```

The pipe passes the one-time link on stdin, so it is never shown or put
in an argument; `pair` prints the node's `<ID>`. Keep the default address
`http://localhost:8080` in that link: inside the container it leads to
Caddy. Instead of `grant` you can start the node and allow Browser in
Settings → Connections → Nodes, where it is not preselected. Pass both
files, and any other overlay you use, on every later command.

**Use it.** Ask the bot in chat to do something on the web. It opens
pages, reads them, and clicks and types on their elements with
`/browser`, a tool only the AI has; typed by you it is ordinary text. The
same browser shows live in the chat's floating screen, which opens by
itself when the bot uses it. You can also open it with "Screen" in the
chat header and "Browser" in the switch; in a group chat you choose the
bot there, and with several browser nodes the node. When the bot opens an
address that one of its tabs already shows, it goes back to that tab as it
is instead of loading the page again (proposed
[ADR 0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md)).
The view starts view-only.
After "Expand screen", "Take control" waits for the bot's current step
and then gives you the mouse, keyboard, tabs, and address field, while
the bot's browser actions wait; "Return control" or Shift+Esc gives them
back, as does minimizing, switching, or closing the view.

**Signing in.** Take control and type passwords and codes there yourself.
Do not send them in chat.

**Approvals.** Every browser action, looking included, belongs to the
bot's "Computer use" approval: Auto by default, or one card per action
with Manual. A card leaves out typed text and the query of an address.

**Limits.** Only `http` and `https` pages; no uploads, downloads, or
local files; no sound, and only a few pictures per second. A browser
closes after 10 minutes without use; its profile stays, its open tabs may
not. A site can still end a sign-in on its own.

**Update.** After updating croffle, rebuild both images:
`dc build engine browser`, then `dc up -d`. With only the engine updated,
the bot's `open` fails. Chromium comes from Debian
and is not pinned, so also rebuild it regularly for security updates:
`dc build --no-cache --pull browser`, then `dc up -d`.

**Pair again.** The profiles stay:

```sh
dc exec engine croffle-engine revoke <ID>
dc stop browser
dc run --rm --no-deps --entrypoint rm browser \
  /var/lib/croffle-node/state/node.state
```

Then repeat from the `pair` line. The volume `browser-state` holds the
node key and `browser-profiles` the profiles with their sign-ins;
`down --volumes` deletes both.

| What you see | What to check |
|---|---|
| "No browser yet. Pair a browser node, …" | No node has the Browser scope: approve it, or run `grant`. |
| "The browser node is offline. …" | `dc ps browser` and `dc logs browser`; an unpaired container exits and restarts. |
| "The node allowed to use Browser does not offer one. …" | `CROFFLE_NODE_SCOPES` on that node lacks `browser`, or the paths it needs are not set; the Compose service sets both. |
| The view never shows a page | Chromium may not start where the host forbids unprivileged user namespaces, which its sandbox needs. |

The same works on a Linux or macOS node you run yourself, if you install
agent-browser 0.45.0 and Chrome or Chromium: list `browser` in
`CROFFLE_NODE_SCOPES` and set `CROFFLE_AGENT_BROWSER` to the program and
`CROFFLE_BROWSER_PROFILES` to a private directory, both absolute;
`AGENT_BROWSER_EXECUTABLE_PATH` names the browser. Prefer the container:
there the browser is apart from your own files.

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
neither CLI and its bots cannot answer with an AI. Building and booting the
image have not been tested.

See [docs/quality.md](docs/quality.md) for every gate and
[ADR 0014](docs/adr/0014-m1-workspace-and-tooling.md) for the workspace and
tooling defaults.

## Documentation

- [CONTEXT.md](CONTEXT.md) — project context, glossary, and open questions.
- [docs/README.md](docs/README.md) — documentation index and architecture
  decision records.
- [docs/documents.md](docs/documents.md) — bot documents: API, agent
  tool, search, embedding service, and automatic learning.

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
is a separate MIT program (Copyright (c) 2025 Cua AI, Inc.) that the node
runs as its own process and never links. On Linux and Windows croffle
does not ship it. On macOS the Mac bundle built by
`image/package-macos.sh` contains the unmodified `CuaDriver.app` of the
official
[`cua-driver-rs-v0.78.0`](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.78.0)
darwin-universal archive (SHA-256
`546c5d851bb98229ad40180dc990d00951d51564fa1e5c45d88b89d1216a8248`),
with its `LICENSE` and `THIRD_PARTY_NOTICES.md` in
`licenses/cua-driver/`; `node/install-macos.sh` installs the same app and
those two files. The notices also cover
MPL-2.0 crates linked into it, with links to their source. "Cua Driver"
is Cua AI's trademark, used here only to name their app. See
[ADR 0010](docs/adr/0010-licensing-and-contributions.md),
[ADR 0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md),
[ADR 0069](docs/adr/0069-cua-driver-bundled-with-the-macos-node.md), and
[ADR 0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md).
