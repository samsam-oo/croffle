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
only on Linux under Xvfb with a throwaway Secret Service.
Most documents in this repository describe agreed directions, not
existing features; see [CONTEXT.md](CONTEXT.md#current-status),
[ADR 0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md),
[ADR 0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md),
[ADR 0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md),
[ADR 0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md),
and [ADR 0020](docs/adr/0020-pairing-request-expected-kind.md).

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
each of `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`, `CROFFLE_PROXY_KEY`, and
`CROFFLE_ACCOUNT_KEY`:

```sh
cp .env.example .env              # then replace every placeholder value
docker compose --env-file .env -f deploy/compose.yaml up --build
curl http://localhost:8080/healthz
docker compose --env-file .env -f deploy/compose.yaml down   # -v deletes data
```

The engine image builds the web UI from the pnpm lockfile and serves it,
so the app opens at `http://localhost:8080` through the same Caddy
address as the API. By default only Caddy is published, as plain HTTP on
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
the Compose stack, run them in the engine container:

```sh
dc() { docker compose --env-file .env -f deploy/compose.yaml "$@"; }
dc exec engine croffle-engine pair device http://localhost:8080  # one-time link
dc exec engine croffle-engine devices          # id, kind, active|revoked
dc exec engine croffle-engine revoke <ID>
dc exec -T engine croffle-engine import codex < auth.json   # or: import claude
```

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
[docs/security.md](docs/security.md#m4-app-and-device-keys). The engine
uses the `echo` adapter unless `CROFFLE_AI` is `codex` or `claude`; those
need a private build with the CLI and network egress (below).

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

### Opt-in AI CLIs (private builds only)

The default engine image contains no AI CLI. To use Codex or Claude Code,
build a private image with the CLI installed from the vendor's pinned,
integrity-checked release, and give the engine network egress. Set
`INSTALL_CODEX_CLI=1` and/or `INSTALL_CLAUDE_CLI=1` (each `0` or `1`) and
`CROFFLE_AI=codex` or `claude` in `.env`, then:

```sh
dc build engine
dc -f deploy/compose.egress.yaml up -d      # pass the egress file on every up
dc exec -T engine croffle-engine import codex < auth.json   # or: import claude
```

`dc` is the function defined above. Versions and digests are pinned in
`deploy/engine.Dockerfile`; to change Codex, pass all three together, for
example `dc build --build-arg CODEX_CLI_VERSION=<VERSION> --build-arg
CODEX_CLI_SHA256_AMD64=<SHA256> --build-arg CODEX_CLI_SHA256_ARM64=<SHA256>
engine` with digests from the official release; Claude Code takes
`CLAUDE_CLI_VERSION` and is checked against Anthropic's signed release
manifest. Such an image is for your own use only: do not
push, publish, or share it (Claude Code is proprietary; Codex bundles
third-party components). The build performs no login; credentials come
only from `croffle-engine import` and stay sealed in PostgreSQL. See
[docs/security.md](docs/security.md#opt-in-ai-clis).

### Channels, OLLO login, and telemetry (optional, mock-tested only)

Channels and the OLLO login are off, and no report endpoint is set, until
you set their variables in `.env`; the commented block in
[`.env.example`](.env.example) lists them with placeholders. The
telemetry choice itself starts on but sends nothing before it is
answered or without an endpoint. Empty means unset, and a partial or
malformed set stops the engine at startup without printing the value.
Any of them needs network egress, so add `deploy/compose.egress.yaml` to
every `up`
(`dc -f deploy/compose.egress.yaml up -d`, with `dc` defined above), and
run only one engine while channels are linked. Tokens are read only from
the environment, never stored in the database or logged; anyone who can
read `.env` or the container environment has them. None of this has
been run against the real services.

**Channels.** Each platform receives messages from exactly one linked
room over an outbound connection (no webhook, no public port) and puts
them into the default bot's conversation, which every paired device
sees, as external messages. They are never sent to the AI and never run
anything. Pair a device for the channels to act as, and give its ID
(from `croffle-engine devices`) in
`CROFFLE_CHANNEL_DEVICE`; while that device is revoked, channels stop.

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
skipped. Reply from the app's chat:

```text
/say slack Deploy finished.
/react slack <MESSAGE_ID> thumbsup
/react discord <MESSAGE_ID> <EMOJI>
```

Received messages are marked "External, untrusted" and show the
`/react` line with their message ID; a reaction works only on a message
received from that room. Slack takes emoji names, Discord a Unicode or
custom `name:id` emoji, and Telegram only its own reaction set. Replies
go only to the platform's linked room, as plain text without mentions,
and are at most 2000 characters. Replies and reactions are sent without
approval unless they look sensitive (for example contain `password`,
`token`, a private key marker, a croffle key or pairing link, or a long
random-looking string); then they wait for approval like a risky action,
and if the linked room changed in the meantime, nothing is sent ("Not
sent. The linked room changed since the approval."). The
check is a heuristic and misses some secrets; see
[docs/security.md](docs/security.md#m5-services).

**OLLO login (proposed interface).** `CROFFLE_OLLO_URL` names an OLLO
service origin; there is no default, and no real service exists yet.
Under "OLLO account (optional)" in the app's Settings you enter a
one-time code from OLLO (a masked field the app does not keep); the
engine keeps the resulting session only in memory (a restart logs out)
and, while logged in, sends one push per new approval request that says
only that an approval is waiting. Logging out stops pushes at once.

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

Build and install the binary (there is no published release; the SHA-256
must come from a source you trust, here your own build):

```sh
cargo build --release -p croffle-node
sha256sum target/release/croffle-node     # macOS: shasum -a 256 ...
sh image/install.sh --source target/release/croffle-node --sha256 <SHA256>
```

`image/install.sh` also takes an `https` URL. Do not pipe a downloaded
script into `sh`: the hash protects the binary, not the script, so
download `install.sh`, read it, then run it.

Pair, approve, and run (the state file must be outside the root, in a
directory only you can write; on Windows use a per-user directory such as
one under `%LOCALAPPDATA%`):

```sh
mkdir -p -m 700 "$HOME/.config/croffle" "$HOME/croffle-work"
dc exec engine croffle-engine pair node http://localhost:8080  # one-time link
export CROFFLE_NODE_STATE="$HOME/.config/croffle/node.state"
croffle-node pair          # paste the node link on stdin; prints the node <ID>
dc exec engine croffle-engine grant <ID> shell,files   # or: none
CROFFLE_NODE_ROOT="$HOME/croffle-work" croffle-node run   # foreground; Ctrl-C stops
```

A paired node is pending until a device approves it in the app's screen
panel (every scope preselected; scopes can be edited or withdrawn later),
which calls `POST /api/nodes/{id}/scopes` `{"scopes":0..7}` (1 `shell`,
2 `files`, 4 `screen`), or the operator runs `croffle-engine grant`. The
node also limits itself with `CROFFLE_NODE_SCOPES`
(default `shell,files`; add `screen` explicitly). In chat, `/run`,
`/read`, `/write`, and `/computer` go to the only eligible node or to
`@<node-id>`, for example `/run@2 ls`. Plain `http` links are for a
trusted LAN only; elsewhere use `https`.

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
the corresponding source of the AGPL engine. Building and booting the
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
