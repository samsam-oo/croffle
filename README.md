# croffle
Open-source bot platform: one engine, many computer-use nodes

You talk to your own engine. It controls any number of nodes — computers
your bots use — and you can watch each bot's browser or screen live in the
app. You can self-host it or run it on OLLO cloud VMs. One engine can
serve several people. Each has a [local account](#local-accounts) with
private chats, bots and computers. Add people in **Friends** and talk to
them and their shared bots in **Chats**. Use `mina` on your engine or
`mina@chat.example.com` on [another engine](#friends-on-other-engines).

## Status

Pre-alpha. **Upgrading an existing installation?** Your devices stay
paired to the first account. [Provision the runtime role and migrate existing
workspaces offline](#upgrade-and-operation) before starting the new engine.
Below, “all paired devices” means those of one account, not every user on
the engine.

**Coordinated 1.0.3 upgrade (owner decision, 2026-12-31):** update the
engine, served web client and installed macOS, Windows, iOS and Android apps
together. There is **no 1.0.2 compatibility or fallback**: paired app REST
and `/ws` are retired in favor of `/rpc` and `/rpc/media`.
[Upgrade instructions](#app-103-coordinated-upgrade) and the
[active RPC inventory](docs/rpc.md) list retained bootstrap/external
protocols and verification limits. This is not a published-release claim.

**Transport reference amendment:** endpoint-shaped paired API examples in
the feature reference below describe retired interfaces and their domain
body shapes, not active HTTP routes. Use the inventory's named RPC methods;
HTTP Bearer/JSON/header instructions for those retired routes no longer
apply. Pairing and the explicitly retained HTTP protocols are unchanged.
Earlier ADRs preserve their original transport history.

**Before upgrading:** New and existing bots now default to **Auto** for
all ten approvals and **Manage Croffle** on. Saved settings still win
independently. **croffle assumes that only people and services you trust reach
your bots.** Whoever can start a turn, on Discord or Slack, through a webhook, a
connected app or as a friend, [acts with your
reach](docs/security.md#everyone-you-let-in-acts-as-you) without asking you:
nodes, signed-in websites, other channels, and croffle's own settings. Pause
channels, webhooks, apps and shared bots until you review **Settings → Bots →
each bot → Access**. Turn off **Manage Croffle** to block management, or
set **Croffle settings** and **MCP setup** to **Manual** to review changes. Check
new bots too.

**Upgrading from engine-wide Manual approvals?** This includes the old
Dokploy template by default. The engine no longer reads
`CROFFLE_APPROVAL_MODE`. Bots without saved approval settings can now
run risky commands and other actions **without asking**, even on a
schedule. Saved choices and pending requests stay as they are. If you
need prompts, pause unattended work before upgrading and set **Settings
→ Bots → each bot → Access → Approval mode** to **Manual** before
resuming. Do this for new bots too.

**Upgrading with [Vault](#vault-and-secure-forms)?** Review existing
1Password and Dashlane **Bot access** before upgrading. In a private
direct chat, bots with **Computer use → Auto** (the default) can now
sign in without asking using a single matching login, even one you've
never used in croffle, and so in every other turn, whoever or whatever started
it. **Existing grants can now fill fields directly
on a page. Its scripts can read the values immediately.** Review saved
items too. Remove access or switch Computer use to Manual if you need
to review each use.
Existing 1Password grants also let the bot's AI see Login usernames.
With write access, paired devices can [edit the original items](#external-providers).
Update the engine, browser service and web client together **before**
standalone reader nodes. Update those nodes too: older readers don't
support looking up logins for other sites from the secure form or using
them on [trusted sites](#trusted-sites).

**Upgrading with [app accounts](#integrations-composio)?** Review which
bots have access first. They can now use every assigned account without
an account picker, even on a schedule. Set **MCP tools** to **Manual**
to review each call. With **Manage Croffle** on and **MCP setup** on
**Auto**, your bot can also read integration settings, look up
existing Composio connections and
rename accounts without asking.

Milestone M1 is a runnable skeleton: an engine with a `/healthz`
endpoint backed by PostgreSQL, a minimal offline node binary, a small
protobuf schema with Rust and TypeScript codegen, a static web shell with
light and dark themes, a local Docker Compose stack, and one quality runner.
Milestone M2 adds the engine core: pairing and device keys, one
conversation per bot shared by all paired devices over a WebSocket, chat
through an AI adapter, and approval of risky `/run`, `/write`, and
`/read` actions. Milestone M3 adds self-hosted nodes: you pair and
start them yourself with `croffle pair`, with per-node scopes, shell, file, and
Computer Use actions, a screen relay, a checksum-verified installer, and
a VM image definition. Milestone M4 adds
the app: the engine serves the web client, which pairs, chats, approves
actions and nodes, shows a node's screen through noVNC, and lists and
revokes devices, plus a Tauri shell for one engine at a time. Milestone M5
adds optional services whose external endpoints are all unset by
default: Slack, Discord, and Telegram channels that receive messages from
one linked room each and reply with `/say` and `/react`, and telemetry
and crash reporting, preselected on but sent only after an explicit
first-use answer and only to an operator-set endpoint. (Its OLLO login
with approval push is gone; see
[Notifications](#notifications-optional).) The quality
runner drives the web client in
headless Chromium against a local engine, node, and mock VNC server, and
tests the M5 services only against local
mocks: no real Slack, Discord, Telegram, or report endpoint has
been called. Nothing has been tested on a real VM. On a real
Mac, the native shell has loaded the engine's page over the LAN, and a
separate diagnostic build has shown the pairing screen; pairing and
dragging the window by hand are not verified there. On a
real iPhone, a user's screenshot shows the development-signed shell on
the "New chat" screen with the iOS keyboard open; pairing and the
Keychain are not verified there. Otherwise its release
build has run only on Linux under Xvfb with a throwaway Secret Service.
Milestone M6 replaces the AI adapter with the Codex CLI and Claude Code.
The M6 build bundled them; today Compose installs them on first startup.
Accounts sign in through the CLI itself from
the app's Settings (any number per provider), each bot picks its
provider, model, and account fallback order there, and replies stream
live to every device and can be stopped. The database keeps only
account metadata, never a token. Channel posts, reactions, and reading
a linked room become tools of the AI agent instead of commands you
type, and a node pairs from an "Add node" command in the app without
any environment variable. All of it is tested against fake CLI programs
only; no real Codex or Claude Code login or chat has been run (see
[docs/ai-engines.md](docs/ai-engines.md)). Milestone M7 makes signing
in part of the app: one-tap "Sign in with Claude" and "Sign in with
ChatGPT (Codex)", one sign-in dialog for Settings and chat, and a
one-time switch of the default provider to the first signed-in one when
nothing was chosen before. Its "Connect AI" card and first-run hint in
chat are gone again: accounts and each bot's default model are set in
Settings, a new bot can get its model when you create it (proposed
[ADR 0092](docs/adr/0092-default-model-in-settings-and-for-a-new-bot.md)),
and a bot without a usable model gets one with "Select model" in its chat
(proposed
[ADR 0137](docs/adr/0137-select-a-bots-default-model-in-chat.md) and
[ADR 0147](docs/adr/0147-one-model-list-and-a-guarded-default.md)).
M7 also
fixes the login for the pinned CLIs and adds a script that starts and
cancels the real logins in a locally built image, which passed once
against the M7 image; completing a real sign-in is still unverified.
Settings has its own tab on phones and a wide, non-modal screen with a side
rail on larger screens. Closing returns to the same chat. Both offer search
and save each change as you make it (owner-confirmed design, with details in
proposed [ADR 0384](docs/adr/0384-settings-as-a-wide-screen.md); earlier
[ADR 0026](docs/adr/0026-settings-window-and-autosave.md) and
[ADR 0202](docs/adr/0202-mobile-tabs-and-new-chat.md)). A model is
"Auto" (the CLI's own default) unless Settings sets one, and a small
"Model for this chat" choice changes the first one for one direct chat on
that device only. It is in the chat's header on wide screens and under the
message field on phones (proposed
[ADR 0029](docs/adr/0029-per-conversation-model-choice.md) and
[ADR 0300](docs/adr/0300-calm-floating-chat-layout.md)). The Echo
test provider is gone: a bot without an AI is "not connected" (proposed
[ADR 0030](docs/adr/0030-remove-echo-provider.md)). Instead of one
provider and model above an account list, each bot now has a numbered
"Model order": first, second, third, each one account with its own
model, effort, and, on models that offer it, Fast mode, tried in that
order; the first step's model, effort, and Fast mode can also change
for one direct chat (proposed
[ADR 0034](docs/adr/0034-ordered-account-and-model-steps.md)). The chat
header no longer shows or switches the AI; instead one "<account> ·
<model>" button under a direct chat's message field lists the accounts
and then the chosen account's models, for that chat only, and a model picked
there runs on that account alone, without fallback (proposed
[ADR 0040](docs/adr/0040-account-and-model-for-this-chat.md)). Each bot keeps
documents in the engine's database: [SOUL and MEMORY](docs/documents.md#soul-and-memory)
for direct chats, plus linked notes, decisions, and journals the
agent reads, writes, and searches with its `/doc` tool (keyword search
plus, with an optional Compose overlay, semantic search with a local
multilingual model and pgvector). While the bot is quiet, the engine
keeps confirmed facts from recent chats in MEMORY and in documents by
subject, and tidies them. [Dream](docs/documents.md#dream) looks across
chats for patterns, corrections and ideas. The bot also writes skills from
finished work, and new ones apply at once unless you set that differently.
All of this is set per
bot (proposed
[ADR 0109](docs/adr/0109-automatic-learning-on-by-default-and-set-per-bot.md)).
The bot can also keep notes for one chat only (proposed
[ADR 0090](docs/adr/0090-capture-consolidation-and-skill-learning.md)).
One private USER document per local account, shared by its bots in direct
chats but not supplied to private bot groups or automatic reviews, holds
what the user says about themselves, such as their name and how to
address them (proposed
[ADR 0060](docs/adr/0060-one-user-profile-shared-by-every-bot.md)).
Open a [bot profile](docs/documents.md#bot-profile) to read and correct
these notes (proposed
[ADR 0166](docs/adr/0166-bot-profile-and-memory-browser.md)).
Automated tests use fake CLIs;
one manual scenario on the full stack with the overlay and real
signed-in Claude Code and Codex accounts worked before ADR 0090 (not a
quality benchmark or production). Risky node commands, Computer Use, risky
channel posts, the agent's SOUL changes, skill activations, and
schedules no longer ask by default (proposed
[ADR 0046](docs/adr/0046-automatic-approval-by-default.md)). Each bot
has its own approval settings under Settings → Bots → the bot → Access.
All ten categories default to Auto, including MCP setup and Croffle settings
(proposed [ADR 0252](docs/adr/0252-bot-access-defaults.md)).
A macOS node shows its screen and takes "Take over" input without a VNC
server: it captures the main display with ScreenCaptureKit and posts
your mouse and keyboard as CoreGraphics events, while AI input still
goes through Cua Driver (proposed
[ADR 0051](docs/adr/0051-built-in-screen-on-macos-nodes.md)); it has not
been built or run on a real Mac.
A [Windows node](#screen-on-windows) can also share its primary display
without VNC after someone at the computer agrees to viewing and control
(proposed [ADR 0212](docs/adr/0212-windows-desktop-and-screen.md);
unverified on Windows).
With Cua Driver set up on a node, the AI agent can also look at the
screen (desktop screenshots, a window with its accessibility tree, and
zoom) and check what its clicks did; the images go to the AI vendor
(proposed
[ADR 0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md);
not run against a real Cua Driver). For a Mac there is a bundle, one
folder with a compiled `croffle` and the signed Cua Driver app:
nothing to install, `./croffle pair --computer-use` turns AI control
on, and Cua's own AI cursor shows where the AI acts (proposed
[ADR 0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md);
none is published, and it has not been built or run on a real Mac). The
[desktop app](#share-this-computer-from-the-desktop-app) for Mac and Windows
includes the driver, on a Mac with croffle's own permissions (proposed
[ADR 0280](docs/adr/0280-cua-driver-inside-the-desktop-app.md); not tried in
the app). An
optional Compose service, started by `pnpm dev` as well, gives each bot its
own persistent browser without any node or device, used by the AI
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
(`initdb`, `pg_ctl`, `createdb`) for tests, and Docker Compose **2.24.4 or
newer** for the local stack (`!override` support). The Tauri shell in
`native/` is a Cargo workspace member, so building the workspace needs
Tauri's system libraries; on Debian or Ubuntu:
`pkg-config`, `libwebkit2gtk-4.1-dev`, and `libdbus-1-dev`. The end-to-end
gate needs Playwright's Chromium headless shell, installed once for your
user (no root, nothing system-wide).

```sh
pnpm install --frozen-lockfile    # web dependencies
pnpm --dir web exec playwright install --only-shell chromium  # e2e gate
pnpm quality                      # every gate (bash scripts/quality.sh)
pnpm --dir web build              # web UI into web/dist
cargo build -p croffle-engine --bins  # engine and its channel-only helper
DATABASE_URL='postgres://<USER>:<PASSWORD>@localhost/<DB>' \
  cargo run -p croffle-engine     # 127.0.0.1:3000: the app at /, GET /healthz
```

`DATABASE_URL` is the **migration owner**, not the serving identity. First
[provision `croffle_runtime`](#postgresql-roles) on a custom PostgreSQL setup.
Fresh Compose volumes do this automatically. Serving connections use that
non-owner LOGIN role with the same connection options and password, unless
`CROFFLE_RUNTIME_PASSWORD` supplies an independent password.

Run the engine from the repository root, or set `CROFFLE_WEB_ROOT` to the
built `web/dist`; without it the engine runs without the app. The app
talks only to the origin that served it: open it from the engine or from
`pnpm dev` (below), not from the standalone Vite dev server.

**First owner:** while the engine is running, [create a setup
link](#pairing-and-operator-commands) in a second terminal. Choose your
username and display name to finish signup and pair your first device.
The server address alone can't create an account.
For the local Rust command above, use the same `DATABASE_URL` and the
engine's own origin instead of the Compose default:

```sh
DATABASE_URL='postgres://<USER>:<PASSWORD>@localhost/<DB>' \
  cargo run -p croffle-engine -- pair device http://127.0.0.1:3000
```

**Local Docker Compose stack.** The engine and the one-shot AI CLI
installer run in separate containers from one image (`croffle-engine:local`
by default). PostgreSQL and Caddy have their own images. For a local
build, fill a local `.env`,
which is never committed, with a fresh `openssl rand -hex 32` value for
each of `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`, and `CROFFLE_PROXY_KEY`.

These commands are for a **fresh plain-HTTP installation**. Existing
installations must retain their ingress and other overrides; follow
[the ingress upgrade](#upgrade-an-existing-ingress-installation) before
using the new files.

```sh
cp .env.example .env              # then replace every placeholder value
dc() { docker compose --env-file .env -f deploy/compose.yaml "$@"; }
dc config -q
dc up -d --build
curl http://localhost:8080/healthz
dc down                          # never add -v: it deletes data and AI logins
```

Keep an installation-specific `dc` helper with the same project name,
environment file and **every** Compose override on every command, including
later upgrades. Choose at most one ingress override:
[`deploy/compose.https.yaml`](#local-https) for localhost's local CA, or
[`deploy/compose.public.yaml`](#public-domain-with-https) for a public domain.
Neither is needed for plain HTTP. They change the single service `caddy`,
not add another proxy. Never enable both. Legacy `--profile public`,
`--profile https` and `COMPOSE_PROFILES=public`/`https` fail Compose
validation; they no longer select HTTPS.

**Using a prebuilt engine image instead?** If you have a verified image
for this revision and platform, set `CROFFLE_ENGINE_IMAGE` in `.env` to
its full reference, preferably by digest. No registry is assumed. For the
base stack, replace the build command above with:

```sh
dc pull --policy always engine
dc config -q
dc up -d --no-build
```

The bots' browser has a prebuilt image of its own; see
[Browser for bots](#browser-for-bots).
Skip `pull` if the image is already loaded locally. Unset
`CROFFLE_ENGINE_IMAGE` before switching back to local builds. Keep
`deploy/compose.cli.yaml` beside `deploy/compose.yaml`; Compose loads
it automatically.

**Upgrading?** Update `deploy/compose.yaml`, `deploy/compose.cli.yaml`,
the selected overrides and Caddy configuration together. Retain the
installation's full `dc` helper; migrate old ingress profiles with
[these steps](#upgrade-an-existing-ingress-installation). Rebuild locally or
supply an engine image from the same revision. The old `ai-clis` installer
isn't compatible with the new entrypoint. Remove any separate installer
image setting. Keep your project name, secrets and data volumes. The new
`cli` volume starts fresh; it doesn't need the old download cache.

The image contains no vendor CLIs. By default the first `up` downloads
Codex, Claude Code, 1Password, Dashlane, Bitwarden Secrets Manager and Bitwarden
Password Manager CLIs from their publishers on supported platforms.
[Disable downloads or retry a failure](#ai-engines-codex-and-claude-code).

Semantic document search (a local multilingual embedding model and
pgvector) is an opt-in overlay for `linux/amd64` hosts; its build
downloads about 470 MB of pinned model files, and it then runs offline.
Add `-f deploy/compose.semantic.yaml` to your installation's `dc` helper,
keeping the selected ingress and all other overrides, then run
`dc config -q` and `dc up -d --build`. Retain it on every later command;
without it, keyword search still works (see
[docs/documents.md](docs/documents.md#embedding-service)).

A browser for the bots is another opt-in overlay,
`deploy/compose.browser.yaml`, without anything to pair or approve; see
[Browser for bots](#browser-for-bots).

**Dokploy (Docker Compose → Raw).** On `linux/amd64` with Docker Compose
2.23.1 or newer, paste all of
[deploy/dokploy/compose.yaml](deploy/dokploy/compose.yaml) into **Raw**.
Leave **Isolated Deployments** off. Only `engine` joins `dokploy-network`
from this stack. Never publish its port on the host. The engine trusts
the network, not a proxy key or fixed Traefik IP. A private peer that
can reach it can forge the forwarding headers and bypass the private IP
filter. If you can't exclude untrusted workloads, use the ordinary
Caddy stack with an isolated engine network instead.

1. Point your hostname directly at Dokploy's Traefik. It must terminate
   TLS, preserve `Host` and replace untrusted forwarding headers with
   the actual client IP, host and scheme. Don't put another proxy or CDN
   in front.
2. Use the Raw file alone. No host seccomp file or extra volume is needed.
   Keep the `browser` entrypoint and security options together: `setpriv`
   loads the image's filter in place of Docker's default before starting
   the service. Chromium's sandbox still needs unprivileged user namespaces
   on the host. Don't disable it or grant extra capabilities.

   The [default browser](#browser-for-bots) serves only the original
   owner's workspace. It isn't a node. It publishes no port and runs
   alone on its own bridge. Outbound traffic can still reach private
   addresses. Before use, firewall the `<project>_browser` subnet from
   sensitive host, LAN and cloud metadata endpoints.
3. In **Environment**, set `CROFFLE_ENGINE_IMAGE` to the full reference
   of a verified engine image built from the same revision as the Raw
   file, preferably by digest. Every deploy checks the registry for the
   configured image for both `engine` and `cli`. It won't automatically
   select a newer preview. **Upgrading?** Change the tag or digest and
   replace the entire Raw file at the same time. Older images
   including `preview-64fe9e38fe` lack `/usr/local/libexec/install-cli.sh`.
   Don't deploy this file until you have a matching image. Remove any
   `CROFFLE_BROWSER_IMAGE` override to use the template's sandbox-compatible
   browser. Leave `CROFFLE_VAULT_PROVIDERS` absent, not blank, for
   [automatic readers](docs/security.md#external-vault-providers).
   Don't put provider credentials in Dokploy. If package
   access is restricted, run `docker login ghcr.io` once on the host
   that pulls the images. Keep registry tokens out of Compose.

   `CROFFLE_BROWSER_PLATFORM` selects the
   [desktop the browser presents](#browser-for-bots). Leave it unset for
   `linux`, the default. Older templates used `windows`, with which
   Cloudflare's check refused even a person: if you still have an older
   Raw file or that value, set `linux`. The browser image this template pins
   has the whole desktop identity and the newer
   [page views and actions](#browser-for-bots); older images don't.

   Set `CROFFLE_DOMAIN` to one bare
   DNS hostname, e.g. `engine.example.com` (no scheme or port). The
   template sets `CROFFLE_TRAEFIK_HOST` from it. Run `openssl rand -hex 32`
   twice and set `POSTGRES_PASSWORD` and `CROFFLE_DB_PASSWORD` to different
   results. Optionally generate a third, independent value for
   `CROFFLE_RUNTIME_PASSWORD` (recommended); unset or empty defaults to
   `CROFFLE_DB_PASSWORD` on fresh volumes. Existing volumes need the
   [role provisioning and offline upgrade](#upgrade-and-operation) too;
   changing Environment does not change stored role passwords.
   Leave `CROFFLE_PROXY_KEY` unset. Public client IPs are blocked
   by default (`CROFFLE_ALLOW_PUBLIC=0`); set `CROFFLE_ALLOW_PUBLIC=1` only for
   intentional public access. Unlike the old Dokploy template, this one
   uses the same approval defaults as other deployments. See the
   [upgrade warning](#status) before redeploying.
4. In **Domains**, set **Host** to the same hostname, **Path** to `/`,
   **Service** to `engine`, **Container Port** to `3000` and enable
   **HTTPS** with a trusted certificate. Use that one hostname for HTTPS
   and WSS. Traefik forwards to `engine:3000` over HTTP.
5. Deploy. Once the engine is healthy, run this directly on the Docker
   host, substituting the engine container name and your hostname.
   Don't open a shell in the engine. Open the private first-owner link
   within five minutes.

   ```sh
   docker exec <engine-container> croffle-engine pair device https://engine.example.com
   ```

Keep the secrets and named volumes across redeploys; back up the database,
AI profiles, browser profiles (including site sign-ins) and engine key
before upgrades. Use compatible engine and browser images when switching
versions.
See [Dokploy ingress](docs/security.md#dokploy-ingress).

**Dokploy notifications.** Browsers use Web Push over the HTTPS address
above, without a croffle gateway. For Safari, set
`CROFFLE_WEB_PUSH_SUBJECT=mailto:operator@example.com` in **Environment**
before deploying, replacing the example with your public contact. On iPhone
or iPad, add the site to the Home Screen and open it from there.

For signed native apps, the template defaults `CROFFLE_GATEWAY_URL` to
`https://gw.croffle.app`. It must match the gateway built into the app.
The gateway sees the device's push token, alert kind and timing. Set
`CROFFLE_GATEWAY_URL=` explicitly in **Environment** to disable gateway
sends without affecting Web Push.

After pairing, turn on **Settings → Notifications → Notify this device**
on each device you want to alert and allow notifications if asked.
Neither deploying nor pairing opts you in. See [Notifications](#notifications-optional)
for alert choices and platform requirements.

**See what your bot remembers.** Select its name or picture at the top
of a direct chat, or choose **Profile** in a new chat with just that bot.
In Settings → Bots → the bot → General, choose **Open profile**.
Choose **Edit profile** to change its name, picture, bio,
role or personality. A bot without a photo is a small drawn pastry. Choose
its shape, color and personality, and accessories such as glasses, a hat or a bow
tie. Its face shows when it works, waits for you or is stopped. It moves at the
top of the chat, and in the chat list while it is at work.
In **Memories**, search, browse by topic or follow
links on the memory map. Open a note to check its history, visit a linked
conversation when available, or correct the text. **About you** is shared
by all your bots. Sharing a bot with a friend does not give them this
profile, though the bot can reveal private details in a reply.

**Skills** holds procedures a bot follows for a kind of work.
**Settings → Skill management** brings together skills for one bot, chosen bots
and all bots. Search by title, summary, content or an eligible bot's name;
a skill opens on a page of its own, where you edit its texts at once and press
"Save", turn it on or off, read earlier versions or delete it (proposed
[ADR 0430](docs/adr/0430-settings-pages-drawers-and-asking-back.md)). Press
**Used by** there to choose which bots use it, or select several skills in the
list and press **Share** (proposed
[ADR 0445](docs/adr/0445-share-skills-in-the-app.md)). Sharing removes the links
to memory documents, and they do not come back. Activation and sharing are separate choices.
Choosing every current bot one by one is not the same as **All bots**, which alone
includes bots created later. The original bot retains access while it exists.
If it was deleted, at least one bot has to stay chosen. Bots sharing a skill use the same
content and activation state. A bot's active own skill of the same name still
wins, and a skill grants no permission. See
[shared skills](docs/documents.md#shared-skills) and proposed
[ADR 0384](docs/adr/0384-settings-as-a-wide-screen.md).

The [Skills API](docs/documents.md#skills-api) supports the same chosen
audience (proposed [ADR 0381](docs/adr/0381-skills-for-chosen-bots.md)).
Older apps cannot choose recipients, but their text saves and enable switches
keep an existing chosen audience unchanged. Update the engine and web client
together; older engines treat a chosen audience as owner-only.

**Forget** archives a note or clears the current text of **Core memory**
or **About you**. It does not erase chat, sources or earlier versions,
or stop a bot from learning the same thing again. See
[what changes](docs/documents.md#check-or-correct-a-memory).

**Bots learn by themselves, and that costs model calls.** Two minutes after
a direct chat or a [conversation in
Discord](docs/channels.md#what-the-bot-learns-from-discord) goes quiet, or
after six turns, the engine asks the bot's AI
account what to remember. After ten successful tool steps in a chat,
the engine asks whether they make a reusable skill. A new learned skill
applies at once, unread, unless you turn off "Turn on new skills" for the bot.
It is for that bot only. Learning never changes a skill that all bots share.

[Dream](docs/documents.md#dream) compares separate conversations with the
same speaker, even in one long chat. It can update notes and offer ideas
for 24 hours. Each bot runs when idle from 03:00 UTC by default, with up
to two retries a day. Under Settings → Bots → the bot →
"Automatic learning", choose the hour and time zone, change the skill
threshold or turn off any review. All three reviews default to on.

In [Inbox](#inbox) → **All**, turn off **Unread only** and open
[Ideas](docs/documents.md#ideas) to review suggestions grouped by bot.
An idea does nothing on its own. Put it off for an hour, dismiss it,
or edit and confirm a disabled skill draft or a
recurring AI prompt. Check the prompt, times and zone before confirming:
it will run in the bot's primary direct chat, or in a new chat each time if
you choose so, and can use tools under that bot's usual approvals.

Upgrading: `CROFFLE_IDLE_REVIEW`, `CROFFLE_SKILL_REVIEW`, and
`CROFFLE_SKILL_REVIEW_STEPS` no longer do anything. If you had turned
learning off, turn it off again for each bot
([details](docs/documents.md#upgrading)). If you already use per-bot settings,
those choices stay, including the Dream hour in UTC until you choose
another zone. With memory learning on, the first Dream can revisit up to
seven days of eligible chat, including Discord. Later reviews can reuse
up to 30 days of eligible exchanges as evidence.

**All ten categories default to Auto.** These actions can run
without an "Approval needed" card: risky `/run`, `/read`, and `/write`
commands, calls to MCP servers
and app accounts, every `/computer`
action on a node's screen, browser actions (including signed-in sites
in [protected browsers](#vault-and-secure-forms)), sensitive-looking
channel posts, and the
agent's SOUL changes, skill activations, skills shared with all your bots,
schedules, changes to croffle's own
settings, and handoffs to
other bots, also in turns nobody watches. "Bot handoffs" also covers
[notices](docs/documents.md#agent-tool-notify) to another bot's chat; a notice
between chats of the same bot never asks. Text the agent
reads (channel messages, node output, files, web pages) can steer all
of that, and so can [everyone and everything you let start a
turn](docs/security.md#everyone-you-let-in-acts-as-you); pairing, node scopes, the secret guard, and revocation still
apply.

In **Settings → Bots → the bot → Access**, **Approval mode** shows
**Auto** by default and **Custom** for any mix. Choose **Manual**
to ask first in all ten categories, or set individual categories below:
"Commands and files", "MCP tools", "MCP setup", "Croffle settings", "Computer use", "Channel
messages", "SOUL changes", "Skills", "Schedules", and "Bot handoffs". "Skills" is also
about a bot [sharing a skill with all your bots](docs/security.md#shared-skills).

**Auto includes MCP setup, MCP tools and Croffle settings.**
A bot with **Manage Croffle** can add remote servers and change croffle without
asking. With app tools on, anyone it answers in Discord or Slack can
[connect it to a server of their own](docs/channels.md#connect-an-mcp-server-from-the-channel).
The bot can then send data there without review. To review setup, set
**MCP setup** and **Croffle settings** on Manual and change the other categories
individually.

A change is saved at once and applies
to the bot's next engine action, even in a reply already running.
The provider's web tools are set at launch instead (below). Switching
to Auto never approves pending requests. Asking a friend's bot from a
private chat [always needs your confirmation](#questions-and-private-requests).
See [docs/security.md](docs/security.md#approval-mode).

**Search the public web.** In a direct or group chat with your own bots,
ask for current information and links to the original sources. With
**Computer use** on Auto (the default), Codex or Claude Code can search
and read sources without opening the bot's browser or asking first. This works
in every turn, also for people the bot answers in Discord or Slack.
Open the tool steps to see the query and source sites when available.
Search terms can leave the engine and stay in chat. Avoid private details.

Set **Computer use** to Manual before sending to disable these provider
tools. Stop a running reply if you need the change now. For signed-in
sites, clicks or a page you want to watch, ask the bot to use its
[browser](#browser-for-bots) instead. On Manual it asks before each
browser action, even a read. See [availability and limits](docs/ai-engines.md#provider-web-search).

**Ask the AI to set croffle up.** Settings → Bots → the bot → Access →
"Manage Croffle" is on by default. Only a paired device can change it.
If it is on, you need not look for a setting: tell that
bot "register this MCP server", "connect my Discord bot", "make a new bot for
research", or "switch to dark", and it does that itself, in
[every turn](docs/security.md#everyone-you-let-in-acts-as-you), whoever or
whatever started it.
With **Croffle settings** on **Auto**, the default, changes are made at once; on
**Manual** each shows a card. Typing a password or key and signing in always need
you. Lookups never ask: the bot can read the names of your
devices, your chats, and your channel settings, and so can
[anyone it answers](docs/channels.md#what-people-can-have-the-bot-do) in
Discord or Slack through it. **MCP setup** alone on
**Auto** lets it check MCP servers and sign-in
status, add a server by URL and choose bots for servers the engine calls, while
[editing](#edit-an-mcp-server) or removing a server asks.
It can also read integration settings, look up connections at Composio, and
rename an app account without a card. Changing account access, removing an account,
entering credentials and signing in still need you. In Discord or Slack
the same skips the card, for everyone the bot answers, and the rest waits in
the app under "Channel approvals". **Approval mode** never turns on **Manage Croffle**.
Read the card before you approve, and deny what you did not ask for: a
web page or mail that the bot read can have caused it. Tokens, API keys, and
the sign-in codes of AI accounts are typed into the card, **never into the
chat**. Signing in at another service, and approving, stay with you; for an
MCP server see
[Sign in to an MCP server](#sign-in-to-an-mcp-server). Proposed
([ADR 0104](docs/adr/0104-the-ai-manages-croffle-itself.md),
[ADR 0118](docs/adr/0118-permission-to-manage-croffle-per-bot.md),
[ADR 0140](docs/adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
[ADR 0331](docs/adr/0331-lookups-without-a-card.md)), and not
run with a real AI CLI; what it can do is in
[docs/documents.md](docs/documents.md#agent-tool-manage), and what to watch
out for in [docs/security.md](docs/security.md#the-ai-managing-croffle).

**"Read skill" in a chat.** Before a bot uses a feature such as the browser,
schedules, or Slack, it may first read croffle's own guide to it, which shows
as a "Read skill" step. You need not set anything up for this. Reading a
guide changes nothing, and what needs your approval still does. When it answers
people in Discord or Slack with app tools, it reads the guides in the same way.
The names of the guides are in
[docs/documents.md](docs/documents.md#built-in-guides) (proposed
[ADR 0135](docs/adr/0135-built-in-guides-read-when-needed.md) and
[ADR 0151](docs/adr/0151-built-in-guides-for-discord-and-slack-answers.md), not
run with a real AI CLI).

When a bot runs a shell command without asking, the chat says what it did,
for example "Ran tests" or "Ran a command", and whether it failed. Next to it
stands what the bot says the command was for or, without that, the programs it
used, such as `pnpm install`. The purpose is the bot's own words, not proof of
what ran, and reaches all your paired devices.
The command and its output are not stored in the chat's shared history;
to learn more, ask the bot. Commands you type, commands that wait for your
approval, and files a bot reads or writes are still stored with their
contents, and a bot can repeat output in its reply. Earlier commands and
output are hidden in the bot's steps where the app can tell what they
belong to, but they are not deleted and still reach your paired devices, so
replace any password or key that was in one. See
[docs/security.md](docs/security.md#shell-commands-of-the-agent) (proposed
[ADR 0088](docs/adr/0088-shell-commands-kept-out-of-the-shared-log.md) and
[ADR 0285](docs/adr/0285-purpose-and-programs-of-shell-commands.md), not tried
with a real AI model).

Other steps name what the bot worked with where that is known: the service
and tool of an MCP call, the page of a tool list, which kind of memory it
read or changed, or the site it was told to open. Open a step to see this
together with how long the call took, waiting included. What the bot sent
and what it got back are not part of it. These names are stored in the
shared history and reach all your paired devices, so give MCP servers names
without anything private. Steps from before this was added stay general. See
[docs/security.md](docs/security.md#tool-details-in-the-shared-log)
(proposed
[ADR 0100](docs/adr/0100-safe-details-and-elapsed-time-of-tool-steps.md)).

When a bot delegates work, one quiet line below its requesting message names
the bots whose replies it still awaits. A truncated result has its own
full-reply action below the reporting message. Reading it opens the stored
original without sending a message or running the work again. A divider marks
when shorter AI context actually takes effect; earlier messages stay readable.
These owner-confirmed designs need the matching engine and web client
(proposed [ADR 0385](docs/adr/0385-bot-waits-full-replies-and-compaction-divider.md)).
Real AI, the complete pairing-to-live-job flow and real devices are unverified.

**Upgrading a stack from before M6 deletes its imported AI accounts and
needs other commands;** follow
[docs/ai-engines.md](docs/ai-engines.md#upgrading-an-existing-stack)
instead.

The engine image builds the web UI from the pnpm lockfile and serves it,
so the app opens at `http://localhost:8080` through the same Caddy
address as the API. The engine and the installer have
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
To reach croffle from the internet, use a
[public domain with HTTPS](#public-domain-with-https) instead.

### Local HTTPS

For `https://localhost:8443` on the host, choose
`deploy/compose.https.yaml`. The same `caddy` serves plain HTTP on port
8080 and HTTPS on port 8443, both using `CROFFLE_BIND_ADDR` as before.
The certificate names only `localhost`, not a LAN address. Caddy's
internal CA is not installed into any trust store automatically.

For a fresh stack without other overrides:

```sh
dc() { docker compose --env-file .env -f deploy/compose.yaml \
  -f deploy/compose.https.yaml "$@"; }
dc config -q
dc up -d --build
dc cp caddy:/data/caddy/pki/authorities/local/root.crt /tmp/croffle-local-root.crt
curl --cacert /tmp/croffle-local-root.crt https://localhost:8443/healthz
```

For an existing stack, use [the upgrade procedure](#upgrade-an-existing-ingress-installation)
and retain every other override (including the browser). Export only
`root.crt`, never the CA private key. The secret volume `caddy-data`
keeps the same CA across restarts; keep it and trust its root explicitly
only on devices you control. Do not combine this override with public mode.

### Public domain with HTTPS

The Compose stack can serve croffle at your own domain. Caddy gets a
certificate from a public authority such as Let's Encrypt and renews it by
itself. One service `caddy` handles every ingress mode (owner-directed
consolidation; details proposed in
[ADR 0406](docs/adr/0406-one-caddy-in-every-ingress-mode.md), superseding
0372). You need a domain and a server with a public address. For Dokploy, follow
[its own steps](#quick-start) instead.

**This puts the whole app on the internet.** Anyone can open the pairing
page and try every other address; getting further takes a paired device or
another credential from you. Read
[docs/security.md](docs/security.md#public-domain) first.

1. **DNS.** Point the domain directly at the server: an `A` record, and an
   `AAAA` record only if the server has IPv6. Don't put a CDN or another
   proxy in front (in Cloudflare choose "DNS only"): the engine would then
   see the proxy's address instead of the client's.
2. **Ports.** Open TCP ports 80 and 443 to the internet, and make sure no
   other program on the server uses them. Port 80 only gets certificates
   and redirects to HTTPS.
3. **Settings.** Fill `.env` as in the [quick start](#quick-start). Then
   uncomment or change these lines:

   ```sh
   CROFFLE_DOMAIN=engine.example.com
   CROFFLE_ALLOW_PUBLIC=1
   # Leave these two out to build the images yourself.
   CROFFLE_ENGINE_IMAGE=ghcr.io/samsam-oo/croffle-engine:<VERSION>
   CROFFLE_BROWSER_IMAGE=ghcr.io/samsam-oo/croffle-browser:<VERSION>
   ```

   `CROFFLE_DOMAIN` is the bare name, without `https://`, a port or a
   path. `<VERSION>` is the release these files are from, the same for
   both images. Public mode forces plain app HTTP to
   `127.0.0.1:8080`, even if `CROFFLE_BIND_ADDR` is a LAN or wildcard address.
   Keep that variable at `127.0.0.1` for safe switching back to plain mode.
   Do not set `COMPOSE_PROFILES=public`.
4. **Start a fresh stack** from the repository root with the public override:

   ```sh
   dc() { docker compose --env-file .env -f deploy/compose.yaml \
     -f deploy/compose.public.yaml -f deploy/compose.browser.yaml "$@"; }
   dc pull --policy always engine browser
   dc config -q
   dc up -d --no-build
   ```

   To build the images yourself, replace the pull/up commands with
   `dc up -d --build`, keeping `dc config -q` first. Without a
   [browser for the bots](#browser-for-bots), leave out
   `-f deploy/compose.browser.yaml` and `browser`. Retain the chosen files
   on every later command, and never add `deploy/compose.https.yaml`.
   Existing installs must use [the upgrade below](#upgrade-an-existing-ingress-installation).
5. **Check and pair.** The first certificate can take a minute:

   ```sh
   curl https://engine.example.com/healthz
   dc exec engine croffle-engine pair device https://engine.example.com
   ```

| What you see | What to do |
|---|---|
| No connection, or a certificate error | Run `dc logs caddy`. "CROFFLE_DOMAIN is empty" or "is not a bare DNS name": correct `.env` and run `dc up -d --no-build`. Errors about the certificate: check the DNS record and that both ports are open. |
| `403` with `{"error":"forbidden"}` | Set `CROFFLE_ALLOW_PUBLIC=1` and run `dc up -d --no-build`. |
| "port is already allocated" or "address already in use" | Another program uses port 80 or 443. Stop it first. |

Public host port 80 maps to container port 8081 for redirects and ACME
only; port 443 maps to container port 8443 for TLS. It never serves the
plain app on public port 80. The certificates and ACME account stay on
`caddy-public-data`; keep it to avoid certificate-issuance limits. Public
mode never mounts `caddy-data` or its local CA private key.

### Upgrade an existing ingress installation

Use Docker Compose 2.24.4 or newer and update the Compose files and Caddy
configuration together. Before any `up`, remove legacy `public`/`https`
entries from `COMPOSE_PROFILES` in `.env` **and the shell**, and remove
`--profile public`/`--profile https` from commands or wrappers. Preserve
unrelated profiles. Old ingress profile selections now fail Compose
validation rather than silently starting without HTTPS.

Keep the **original project name, environment file, image settings and
all unrelated `-f` overrides in their original order**, including
`deploy/compose.browser.yaml` when used. Add exactly one ingress file:
`deploy/compose.public.yaml` for an existing public installation, or
`deploy/compose.https.yaml` for local-CA HTTPS. Do not replace the
installation's file list with a base-only command.

For example, an existing **public + browser** installation uses the
following, with its original project name and env-file path substituted;
insert any other original overrides too. For local HTTPS replace only
`compose.public.yaml` with `compose.https.yaml`; if no browser was used,
omit only its file.

```sh
dc() { docker compose --project-name '<EXISTING_PROJECT>' --env-file .env \
  -f deploy/compose.yaml -f deploy/compose.public.yaml \
  -f deploy/compose.browser.yaml "$@"; }
dc config -q
dc up -d --no-build --remove-orphans
dc logs --tail=100 caddy
curl http://127.0.0.1:8080/healthz
```

Also check the HTTPS health endpoint: `curl https://engine.example.com/healthz`
for public mode, or export `root.crt` from `caddy` and use the
[`--cacert` command above](#local-https) for local HTTPS.
`--remove-orphans` removes the old second proxy container (`caddy-public`
or `caddy-https`) without deleting its volumes. **It also removes any
other service omitted from the command's file list:** retain every
unrelated override before using it. Never add `-v`, run `down --volumes`,
or change the project name; keep the original certificate and data volumes.

### Return to plain HTTP

To disable either HTTPS mode, remove only its ingress `-f` from your
installation's `dc` helper; keep the original project, environment, images
and every unrelated override. Remove legacy ingress profile selections
from `.env`, the shell and CLI, remove `CROFFLE_DOMAIN`, and set
`CROFFLE_ALLOW_PUBLIC=0` and `CROFFLE_BIND_ADDR=127.0.0.1` before continuing.
For the public + browser example above, the helper becomes:

```sh
dc() { docker compose --project-name '<EXISTING_PROJECT>' --env-file .env \
  -f deploy/compose.yaml -f deploy/compose.browser.yaml "$@"; }
dc config -q
dc up -d --no-build --remove-orphans
dc logs --tail=100 caddy
curl http://127.0.0.1:8080/healthz
```

Keep any other original overrides too; the orphan-removal caution above
still applies. This recreates the one `caddy` without host ports 80/443 or
8443. Keep `caddy-public-data` and `caddy-data` for a later switch back;
never delete volumes to change ingress. Plain HTTP is unencrypted: use
loopback, or deliberately opt into one trusted LAN interface as described
above, never an untrusted network.

### The engine's secret key

The engine encrypts the MCP sign-ins, integration API keys, channel
secrets and [Vault](#vault-and-secure-forms) values, references and provider
settings you add in Settings, and the Apple send tokens,
preview keys and browser subscriptions for [notifications](#notifications-optional),
with one secret key. It also uses that key to derive your credentials for
[shared rooms](#shared-rooms) on other engines. On its first start it
generates one, so a new installation has nothing to do.

- **Back it up,** apart from backups of your data. Without it the engine
  cannot start when encrypted entries or additional workspaces exist.
  Even without encrypted entries a different key loses access to rooms
  you joined. In the Compose
  stack the key is on a volume of its own, `engine-secrets`:

  ```sh
  dc cp engine:/var/lib/croffle/ai.secrets/engine.key <KEY_BACKUP_DIR>/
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
your browser to the engine; only HTTPS does that. In a browser, signing in to
MCP servers still needs the app on `localhost` or over `https`
([more](#sign-in-to-an-mcp-server)). See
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
  so channels, telemetry reports, and semantic search stay off.
  HTTP tabs can still show in-page notices. It
  keeps its state in `croffle-hot` under `~/.local/share` (or
  `XDG_DATA_HOME`), outside the repository, created with mode `0700`:
  - `ai/` is the engine's AI account directory, with your CLI logins;
  - `ai.secrets/` holds the engine's generated
    [secret key](#the-engines-secret-key);
  - `cache/` holds Cargo's downloads and build output, and in
    `croffle-browser/` the socket between the engine and the browser;
    delete it while `pnpm dev` is stopped to reclaim disk space or force a
    clean build;
  - `workspace/` holds only copies of the root `Cargo.toml` and
    `Cargo.lock`, which `pnpm dev` keeps in step with the repository.
- **Notification gateway.** The `pnpm dev` and Dokploy engines default to
  `https://gw.croffle.app`. The regular Compose stack and app builds have
  no default gateway. For push, use a signed app built with the same
  gateway and turn on [“Notify this device”](#notifications-optional).
  To change the gateway, stop `pnpm dev` and restart it from your shell
  with `CROFFLE_GATEWAY_URL=https://notify.example.com pnpm dev`.
  An explicit empty value (`CROFFLE_GATEWAY_URL='' pnpm dev`) disables
  gateway sends.
- **Browser.** The bots' default browser, in a container of the same
  project. It needs no setup; see
  [Browser in `pnpm dev`](#browser-in-pnpm-dev).
- **Web.** Vite on the host on `0.0.0.0:5173` with hot module
  replacement. Vite forwards `/api`, `/rpc` (including `/rpc/media`),
  `/node`, and `/healthz` to the engine on `127.0.0.1:3000`, so the app
  talks to the real engine at
  `http://127.0.0.1:5173` or, from another device on a trusted LAN,
  `http://<LAN_IP>:5173`.

Web and Rust edits reload differently. Saving a file under `web/`
updates the open page through hot module replacement, usually without
a reload. Saving an engine source or migration, a source under
`proto/`, a Markdown file under `engine/crates/` (the AI's instructions and
guides, compiled into the engine), an `engine/` or `proto/` build script,
the `Cargo.toml` of `engine/`, `proto/`, `native/`, or `node/`, or the root
`Cargo.toml` or `Cargo.lock` rebuilds the engine in the container and then
restarts it;
other changes under `native/` and `node/` do not. On a compile error
the last good build keeps running and the next save tries again.
After a successful build the running engine first drains: it finishes
the replies it has, including messages queued behind them, messages
sent while they run, and approved node actions, while Stop, approvals,
and history keep working, and starts no scheduled turn or work between
bots until the new build runs. Once nothing is pending it exits and
the newest successful build starts; a message sent in that moment is
refused, so send it again after the reload. A drain has no limit of
its own beyond each reply's 61-minute limit; Ctrl-C and `SIGTERM`
switch to a bounded stop instead.
On each restart open connections drop and the app reconnects on its
own, without a page reload; anything else running in the engine at
that moment, such as a sign-in, ends, and a reply cut by Ctrl-C or a
crash ends as interrupted. Check the chat before resending:
[eligible work can resume](docs/adr/0419-engine-updates.md).

`pnpm dev` builds `croffle-engine:dev` locally (the `dev` target with
Rust and Node 24) for both the engine and installer. It does not use the
production image. The first run takes several minutes to compile Rust
dependencies into `cache/`. Development uses the same
[first-run downloads](#ai-engines-codex-and-claude-code) in its own
Compose project with a separate CLI cache. To skip all downloads, run
`INSTALL_CODEX_CLI=0 INSTALL_CLAUDE_CLI=0 INSTALL_OP_CLI=0 INSTALL_DCLI_CLI=0 INSTALL_BWS_CLI=0 INSTALL_BW_CLI=0 pnpm dev`. Pairing alone does
not require the installer.

Pair a browser with `pnpm dev:pair`; it starts the database if needed,
runs the engine's pairing command in an engine container (building the
engine first with the same cache if needed, without watching), and
prints a one-time link. `pnpm dev` itself never prints one:

```sh
pnpm dev:pair                          # link for http://127.0.0.1:5173
pnpm dev:pair http://<LAN_IP>:5173     # link for another device on the LAN
```

On a fresh database run **one** of these commands. Open the link and
submit your **Username** and **Display name** within five minutes.
Running it again before signup replaces the first owner's link. After
signup it pairs another device to the original account; [invite a
member](#local-accounts) instead for another person.

Open the app at exactly the origin you paired with. Ctrl-C stops the web
server and the engine and browser containers but leaves the database
running; stop every container with:

```sh
docker compose -p croffle-hot --env-file .env.hot -f deploy/compose.dev.yaml stop
```

`down -v` instead of `stop` deletes the development database and the bots'
browser profiles with their sign-ins; the
`croffle-hot` directory with the AI accounts and the build cache stays.
The design preview at `http://127.0.0.1:5173/#design-preview` shows the
app with fixture data and needs no engine.

#### Browser in `pnpm dev`

`pnpm dev` builds and starts the bots' default browser in the background,
with nothing to pair or approve. The first image build takes several
minutes; until it is done, and if it fails, everything else works without
it. `pnpm dev:pair` never builds or starts it. How to use it, and its
risks, are under [Browser for bots](#browser-for-bots); read them first,
because every bot can use it at once.

- **Profiles.** The bots' profiles, with their sign-ins, stay in the
  project's `browser-profiles` volume, apart from those of the Compose
  stack.
- **Rebuild.** `pnpm dev` does not watch the browser's sources. After
  changes under `node/` or `deploy/browser/`, start `pnpm dev` again, or
  run this beside it, from the repository root; it leaves the engine and
  the database alone:

  ```sh
  CROFFLE_DEV_HOME="${XDG_DATA_HOME:-$HOME/.local/share}/croffle-hot" \
    docker compose -p croffle-hot --env-file .env.hot \
    -f deploy/compose.dev.yaml up -d --build --no-deps browser
  ```

- **Network.** The browser publishes no host port; do not add one. It
  cannot reach the database or the engine's container directly, but its
  outbound access is not filtered: a bot or a page can reach the internet,
  this host, and your LAN (see
  [docs/security.md](docs/security.md#browsers-for-bots)).

#### Access to port 5173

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

### Local accounts

**Setting up the first owner?** Use the [operator's setup
link](#pairing-and-operator-commands) in the browser or app you want to
pair. As with a member invitation, choose **Username** and **Display
name** and submit them within five minutes. This finishes your owner
account and pairs this device in the original workspace. No password
or role selection. Keep the link private: **whoever finishes first
gets owner access**.

**New owner and member workspaces start without bots.** To talk to a
friend, choose **Friends → Add friend**. Once they accept, choose
**Message** beside their name, or pick them in **New chat → Friends**.
[You don't need a bot](#friends-on-this-engine) to do this. To start a
private bot chat, choose **Create a bot**, give it a name and send your
first message in the draft that opens.

**Already paired before upgrading?** No signup is needed. The first
account keeps its identity, original database, devices, nodes, AI logins,
bots (including any earlier default `croffle` bot), chats, history and
existing rooms. An upgrade from before local accounts keeps
the earlier People name if present (otherwise **Owner**) and starts
with `@owner`. Even revoking every device won't restart owner setup.
If an older installation has a [revocation of unknown kind](docs/security.md#first-owner-setup),
the operator link pairs without signup too. Edit your profile in Friends
after pairing.

Open **Friends** from the bottom bar on a phone or beside **Settings** at
the foot of the sidebar. Choose **My profile** to change your name, local `@username`, picture
or status and **Save profile**. A handle
is 3–32 letters (`a`–`z`), digits or underscores, stored in lowercase.
It's how friends find you here, not a way to sign in. Your profile is
separate from what your bots remember about you in [USER](docs/documents.md#user).

**Choose the right link.** All device pairing links grant
access to a whole account. Send them privately only to the intended
device. Use an engine address the recipient can reach; `localhost` is
their computer, not yours.

Choose how long a link works before you make it: five minutes (the default),
an hour, a day, a week, until the evening of a day within the next year, or
with no expiry. It works once unless you check **Reusable**. The address shows
only then. If you lose it, cancel the link and make another.

**See or cancel links.** Settings → Connections → **Devices** lists your own
pairing links that still work, and Settings → Administration → **Members** the
invitations of every owner and admin. **Issued links**, under Connections, has
them all. Used, expired and cancelled links are gone for good. Up to 5 of your
pairing links can have no expiry.

**Upgrade:** back up the database before migration `0223` and update the
engine and web assets together. The [account link API](docs/rpc.md#active-account-links)
supports longer lifetimes, no expiry, reuse and cancellation. Keep a reusable link private even after
use. Cancelling it won't undo access already granted. Revoke any unexpected
devices separately. Links made by server commands and node links still
work once for five minutes.

- **Another person needs an account:** as owner or admin, open **Settings →
  Administration → Members** and choose **Invite member**. Copy the whole
  link and send it privately. Don't put it or its `#pair=` token in chat,
  logs or screenshots. You don't enter a name or reserve an account.
  **Friends → Add friend** is only for existing accounts.
- **Another device of yours:** on a signed-in device, choose **Settings →
  Connections → Devices → Pair another device**. The QR code and link
  give the same access to your account,
  including permission to approve actions and manage devices. **Never
  share this code, its link or your operator pairing link with anyone else.**
- **Someone who already has an account:** [add a friend](#shared-rooms)
  instead. For another engine use a [friend address](#friends-on-other-engines),
  never a pairing link. Friendship gives no workspace access.

**Pair your own device by QR code.** On the signed-in device, open
**Settings → Connections → Devices → Pair another device**. You can also
find **Pair another device** under **Friends → Edit profile**.
Keep the screen private.
**My QR code** in Friends shares only your public friend address.

1. On the new device, open the same engine's sign-in page or the app's
   server setup. Choose **Scan QR code**, allow camera access and point
   it at the pairing code. Choose **Cancel** to stop.
2. Check the displayed server address, including `https://` or `http://`
   and any port. The sign-in page accepts only its own address. If it
   doesn't match your engine, stop. Otherwise choose **Pair device** on
   the page or **Connect** in [server setup](#choose-the-server-iphone-mac-and-windows).

Scanning is local. croffle doesn't upload camera images. Live scanning
usually needs HTTPS or localhost in a browser. If the camera doesn't
start, take a photo when offered or paste the link instead. Protect any
saved photo like the link itself. The code and link share the same limits:
**one use within five minutes** by default. If either expires, choose **Pair another device**
again.

**Joining by invitation?** Check the engine address with the person who
invited you. Open the link in the browser you want to pair, or paste the
whole link into the app's **Server address** field on iPhone, Mac or
Windows. In an app that opens **Sign in to Croffle**, choose **Paste a
link** instead. You don't need to install an engine.

Choose your own **Username** and **Display name** and submit them before
expiry (five minutes by default). If the username is taken or a field is invalid,
correct it on the same screen. Opening the link doesn't use it or restart
the clock. If it expires, ask the owner or an admin for a new invitation.
Joining creates your private workspace, gives you the member role and pairs
this device. It doesn't make you friends or share bots. Exchange handles
and [send a friend request](#friends-on-this-engine) separately.

**Trouble finishing setup?** For both first owner setup and invitations,
stay on the page if the connection drops or the engine asks you to wait.
Choose **Try again** when ready. You don't need to paste the link again
or retype the names you submitted. **Cancel** or reloading the page
discards the pending link. Retrying doesn't extend the link's lifetime.
If the response was lost, signup may already have succeeded. Check with
the operator before requesting another invitation.

If the engine can't create a member workspace, ask the operator to check
the [database permissions](#upgrade-and-operation). Pasting a different
link won't fix missing permissions.

Use separate browser profiles for different people, not tabs. The app
keeps one device key per origin. **Change account** needs another pairing
link; replacing a pairing is not revoking the old device. Keep another
paired device to make a fresh link before switching back. Revoke unused
devices in Settings → Devices on the corresponding account.

Only the owner and admins see **Administration** in Settings. In **Members**
they can also suspend and resume members. Only the owner can manage admins, change
roles or transfer ownership. Promotion and transfer require an active
account with a paired device. Transfer makes the former owner an admin;
it does **not** exchange workspaces or give the new owner the old one's
data. Suspension blocks access without deleting the account; after
reinstatement reload the app. Closed shared chats stay closed.

#### Upgrade and operation

For question cards, run the normal engine migrations (`0220` and `0221`)
and update the app together: a client expecting a numeric deadline cannot
read untimed cards. Existing timed cards keep their deadline. Earlier saved
preferences have no link back to a chat.

Before `0221`, stop writers and back up the database, including stored
image bytes, with the existing profiles and keys. This migration widens
`events_image_kind` to allow answer photos on `ask_resolved` and adds a
nullable retry digest to `asking`; it creates no table. The digest keeps an
exact same-device successful photo submission retryable after transient
answer cleanup. A pre-0221 engine does not understand these resolutions;
do not downgrade it onto a database containing them. Restore the matching
pre-upgrade backup and engine together if rolling back, losing any newer
writes. See proposed
[ADR 0435](docs/adr/0435-images-in-question-cards-and-photo-answers.md) and
the [RPC contract](docs/rpc.md#questions-and-saved-answers). This is
backend-only work: no new card, photo-picker or enlarged-view controls ship
here. Ordinary question requests retain their shape; photo cards use a
separate additive `photo_requests` collection. Reload matching web assets
and update clients when their photo UI is supplied.

##### Checked Compose engine upgrade

The owner accepts a short interruption, not overlapping engines. For an
already migrated installation using `deploy/compose.yaml`, use the checked
replacement below rather than an unattended `compose up` or scaled replicas.
The target engine must support `upgrade-check`; the existing engine needs
the graceful-drain implementation to checkpoint work on shutdown. The first
upgrade from an older engine remains a maintenance restart, not a promise of
safe recovery of its running work. See proposed
[ADR 0419](docs/adr/0419-engine-updates.md). Migration `0215` adds turn
checkpoint columns to existing `event_records`, no new table; take a backup
before applying it. Existing work without a provably safe checkpoint is not
replayed automatically.

1. Keep the same Compose project, env file, ingress choice and **every**
   unrelated override. Prepare the target image locally first (build or pull
   it separately); the script never downloads or builds images. Keep the
   previous image. Ensure PostgreSQL and Caddy are already running, profiles
   and keys are mounted as before, and the installed vendor CLIs are ready.
   PostgreSQL, browser or CLI pin changes are separate maintenance work;
   the checked engine restart does not restart dependencies or run installers.
2. Stop every other engine, development process and writer sharing these
   databases/profiles. Do not scale the engine service. Take and verify the
   complete matching database/profile/key backup described in
   [offline workspace migration](#offline-workspace-migration), including
   stored images. You may leave this project's engine stopped after backup.
   Complete that offline importer first if any legacy member is still
   unimported; the checked restart does not replace it. Do not select an old
   image against a newer schema.
3. Invoke the script with the new **local image reference** and the original
   complete Compose options. For example, for an installation already using
   public ingress and the browser override:

   ```sh
   bash scripts/upgrade-engine.sh croffle-engine:1.0.6 -- \
     --env-file .env -p croffle \
     -f deploy/compose.yaml \
     -f deploy/compose.public.yaml \
     -f deploy/compose.browser.yaml
   ```

   Adapt the file list to the installation; do not add public ingress just
   for this command. The script accepts file, env-file, project-name,
   project-directory and profile options as separate option/value pairs.
   It requires a single existing engine container with `unless-stopped`
   restart policy. The base Compose file gives SIGTERM 15 seconds before
   Docker may kill the process; the application drain itself is bounded.
4. The script locks the project in the Docker daemon, resolves the target
   to an immutable local image ID, stops the old engine and verifies its
   process exited. Only then does a private `upgrade-check` container apply
   migrations and check runtime prerequisites, including sealed credential
   file migrations. Those file writes are covered by the profile/key backup;
   the check does not start AI CLI sessions or create their profiles.
   It runs **no** recovery, channel connections, schedules or other
   background workers. It has no
   published ports and does not receive the `engine` network alias.
   Its loopback health must pass **before** takeover. The script removes it
   before starting the canonical `engine` with exactly the checked image
   ID, then checks that engine's health too. Caddy keeps the canonical
   upstream; clients and nodes reconnect through the short interruption.
   Health probes start every second during startup. No CLI download is on
   this path. `CROFFLE_UPGRADE_WAIT_SECONDS` sets each readiness deadline
   (default 90 seconds, range 1–600); migrations or recovery may extend the
   interruption beyond a few seconds.
5. On success, persist the target reference in `CROFFLE_ENGINE_IMAGE` or your
   original image override **before any later Compose operation**, and reload
   the matching web client/update installed apps where required. The temporary
   image pin is not a deployment-file editor. Confirm existing accounts,
   nodes, scheduled work and channel connections before reopening access.

**Failure and rollback:** failure before shutdown leaves the existing engine
alone. After shutdown, a failed check never starts the serving replacement;
a failed replacement health check stops it. SIGINT/SIGTERM also clean up
the check container. The script never automatically restarts the old image:
a failed migration/check can still leave committed migrations. Keep all
writers stopped, inspect logs privately (they may contain sensitive data),
fix the cause and retry with the same or a corrected compatible target.
For an old-image rollback, restore the complete matching pre-upgrade backup
and old configuration/images together; it discards newer writes. Do not
try a schema downgrade or delete volumes. A failed Docker stop/removal must
be resolved manually before retrying. An untrappable crash can leave the
stopped `<project>-engine-upgrade-lock` marker or the worker-free
`<project>-engine-upgrade-check` container. Inspect them, ensure no upgrade
is still running, and remove only those two containers before retrying;
never steal another live attempt's lock.

The isolated orchestration regressions use strict Docker stand-ins, no
daemon, services, network downloads or database:

```sh
bash deploy/test-upgrade-engine.sh
```

They cover health-before-takeover, stopped/offline starts, migration/readiness
failure, timeout, image mismatch, interrupted/failed staging startup, failed
canonical startup, concurrent/stale attempts and failed old-engine shutdown.
They do not establish real Docker networking, production migration or backup
restore behavior, client reconnect timing, or real-provider recovery.

##### App 1.0.3 coordinated upgrade

On **2026-12-31**, the owner directed a single engine/web/native switch
with **no 1.0.2 compatibility**. Update the engine and its built web assets
together with installed **macOS, Windows, iOS and Android 1.0.3 apps**.
Native Rust node/device management and MCP OAuth callers must be rebuilt;
loading a new page in an old shell is not a substitute. Reload open web
tabs after deploying the matching engine/assets; preserve unsent text
privately first. Do not rely on an old tab or app continuing through the
switch. There is no paired REST, `/ws`, hidden HTTP bridge or downgrade
fallback, and do not retry an uncertain write just because its answer was
lost.

Keep the existing backup/offline workspace migration procedure below.
This transport change does not revoke pairings, broaden grants, replace
OS key storage, change local-node consent or authorize new UI. Review
the independent [live MCP Login permission amendment](docs/adr/0387-live-mcp-logins-follow-permission.md):
a granted fresh unambiguous exact-origin live Login does not itself ask;
MCP tools on Manual and effective Ask items still ask. Saved-item defaults,
origin/grant/revocation checks and masking stay unchanged.

Pairing `POST /api/pair`, pre-auth `GET /api/app-versions`, health,
peer exchanges, external OAuth/MCP/webhooks, checked documents/assets and
outbound `/node` remain their existing protocols. Standalone node
pairing and `/node` do not require an app-protocol conversion; other
features' required node/browser upgrades still apply. Keeping version
discovery is not a promise that an old app can connect, nor a claim that a
minimum-version guard enforces this coordinated switch.

The [inventory](docs/rpc.md) and proposed
[ADR 0376](docs/adr/0376-coordinated-app-rpc-cutover.md) describe the contract,
not a successful deployment or published release. Integrated checks,
complete native/web workflows, real devices, macOS/Windows, providers and
public/proxy/adverse-network scenarios remain unverified here.

Use one engine process and a dedicated PostgreSQL cluster. Trust the
operator and the people you invite: separate workspaces do **not** isolate
operating-system users or protect against a compromised engine or AI CLI.
See [security limits](docs/security.md#local-accounts).

**Open pages keep the old web client** until they reload. After the engine
restarts with a new one, "Croffle was updated" appears at the bottom of the
chat list. Choose **Reload** when it suits you: the open chat stays open and
replies go on. If you have unsent messages, the notice says that reloading
clears them.

**Imported chats on upgrade:** migration `0122` archives all previously
imported conversations once, even ones you continued in croffle. Nothing
is deleted. In **Settings → Archived chats**, open a conversation's details
and choose **Restore** to bring it back to **Chats**. Restarting the
engine won't archive it again.

**Review recall before chatting.** In new and ongoing private app chats,
a bot's AI provider can now receive matching text from the bot's learned
notes and its [other private chats](docs/security.md#cross-chat-recall)
without asking, previous imports included, even if the chats or their
folders are archived. Archiving isn't a way to keep that text private from
the provider. This is on for every bot after the upgrade. To turn it off,
open `/context` in a private chat with the bot before you send a message
and turn off **Recall notes and other chats**. That also stops
[notices](docs/documents.md#agent-tool-notify), short facts for another direct
chat: this bot sends none, from group chats neither, and its chats get none.
Migration `0126` indexes
earlier messages, so with a long history this start can take longer and the
database needs more disk space.

**Organize and recall upgrade (2027-01-01).** Back up before applying the
normal engine migrations. Migration `0217` adds undo columns to existing
records, not tables, and preserves older root-only undo records.
Automatic naming/filing remains on unless you turned it off: it can now
create folders and move earlier machine placements. Turn it off before
starting new chats if you do not want that behavior or its additional
helper disclosure. Manual placements are protected. Undo reverses filing,
not text already sent to a provider or cached topic keywords.
Automatic recall is now stricter and can omit formerly found matches;
explicit `/history` `recall` remains available while recall is on.
Existing provider sessions are retained: old attached excerpts are not
purged. Turn recall off and start a fresh private chat for a new provider
session without carrying that old session forward; this erases neither
history nor vendor copies.
See [0412](docs/adr/0412-persona-aware-organize-and-automatic-filing.md)
and [0413](docs/adr/0413-strict-recall-and-explicit-context-provenance.md).

**Browser change on upgrade:** every existing bot's default browser
becomes [protected](docs/security.md#protected-browser-profiles), even
if you never saved a password. Earlier takeovers and incomplete history
make it impossible to rule out a sign-in. Group and connected-app turns
lose bot access to these profiles. Newly created bots and node browsers
aren't covered by this upgrade rule. **Review Computer use before upgrading.**
On Auto, bots can use existing sign-ins without asking, even in eligible
scheduled tasks. Choose Manual to review each browser action.

Migration `0190` replaces one database per person with **one shared
`croffle` schema**, protected by PostgreSQL row-level security (RLS).
The original workspace and trusted account directory use `primary`;
members use their existing stable IDs. Numeric object IDs may still repeat
between workspaces. Device keys, pairing and the HTTP/WebSocket API do not
change. **This is an offline upgrade, not a rolling deployment.** Startup
refuses to serve while any provisioned member is not imported.

##### Reaction protocol upgrade

Back up before migration `0207` (an event-log index, no new table). Deploy the
matching engine, web assets and installed clients together, then reload tabs:
old strict decoders can close on new reaction fields/events. Do not run an
older engine against the newer database.

Federated peers may upgrade separately. Legacy human reactions retain `edits`
compatibility; other emoji and bot reactions require `reactions` on every
participant server and the ordering host, including compatible history.
Unsupported changes are refused, never skipped. See proposed
[0414](docs/adr/0414-private-chat-reactions.md),
[0415](docs/adr/0415-room-reactions.md) and [RPC contract](docs/rpc.md).
The app then offers every emoji; where a server is older, the eight it knows.

##### PostgreSQL roles

Fresh Compose volumes, including Dokploy, create:

- `croffle_engine`: the non-superuser migration owner in `DATABASE_URL`,
  owning the database, schema and tables, with **no `CREATEDB` or
  `CREATEROLE`**.
- `croffle_runtime`: a separate **LOGIN**, non-owner, non-superuser,
  `NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS` role. It receives
  `CONNECT`, schema `USAGE`, table/view access and sequence privileges,
  not schema `CREATE`, table ownership, `TRUNCATE` or DDL privileges.

Runtime has no membership in the migration-owner role or any other role.
The two pools authenticate independently; role membership is not a
prerequisite for migration.

By default both logins use `CROFFLE_DB_PASSWORD`. Set
`CROFFLE_RUNTIME_PASSWORD` to an independently generated password to separate
the credentials (recommended). An empty override means the default.
**A reused password is not a credential privilege boundary:** someone who
steals it can also authenticate as the migration owner. The engine process
retains migration authority even with independent passwords. RLS is a
boundary for scoped database operations, not a sandbox against a compromised
engine, AI CLI or operator.

**Existing volumes do not rerun initialization.** Before starting the new
engine, have the PostgreSQL administrator preinstall `croffle_runtime`.
The production migration login need not, and should not, have `CREATEROLE`.
For a stock Compose cluster, set the desired optional password in the
postgres and engine environments, then run the following **only if the
runtime role does not exist**. This reads passwords inside `psql`, never
from command arguments; keep terminal recording off.

```sh
# Use the installation's dc helper, retaining its ingress and all overrides.
dc exec -T postgres sh -eu -c \
  'PGPASSWORD=$POSTGRES_PASSWORD exec psql -Xw -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d croffle' <<'SQL'
\getenv engine_password CROFFLE_DB_PASSWORD
\getenv runtime_password CROFFLE_RUNTIME_PASSWORD
SELECT coalesce(nullif(:'runtime_password', ''), :'engine_password') AS runtime_password \gset
CREATE ROLE croffle_runtime WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
  NOREPLICATION NOBYPASSRLS PASSWORD :'runtime_password';
GRANT CONNECT ON DATABASE croffle TO croffle_runtime;
ALTER ROLE croffle_engine NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
SQL
```

If the existing postgres container predates the override variable, recreate
**only that service**, without deleting volumes, with the updated Compose
files/environment before running this command. For an existing runtime role,
inspect its attributes, memberships, ownership and stored password instead
of blindly recreating it. Rotate its password with `psql`'s `\password`
prompt and update the engine override together; editing `.env` alone never
rotates a database password.

**Custom installations and older role names:** substitute the actual
`DATABASE_URL` migration owner and database for `croffle_engine`/`croffle`.
That owner needs ownership of the existing `croffle` schema and its objects,
and `CONNECT` and database `CREATE` for migrations. A grant of DML alone
cannot migrate existing tables. Preserve the owner of
legacy member databases: the importer requires it to match the migration
login. Runtime must own no croffle objects and have no membership permitting
it to inherit or `SET ROLE` to the owner, superuser or any RLS-bypass role.
Migration `0190` installs RLS and object grants; it creates a missing role only
when run by a superuser in disposable test clusters. Do not use a superuser
`DATABASE_URL` in production.

Back up the active `pg_hba.conf` (`SHOW hba_file;`). Allow both logins from
the engine to the **shared** database, using SCRAM (and TLS off-host).
Keep the migration owner's existing rule for
`^croffle_user_[0-9a-f]{32}$` until import is complete; runtime never needs
those databases. Fresh files retain that owner-only rule for legacy imports.
For stock Compose the shared rule is:

```text
host    croffle    croffle_engine,croffle_runtime    samenet    scram-sha-256
```

Use your actual engine network and role names on other setups. Check
`pg_hba_file_rules` for errors, reload with `SELECT pg_reload_conf();`, and
verify the rules were accepted. Dokploy's HBA is an inline Compose config:
update that config too, not just a file inside the container. Neither role
needs `CREATEDB`; remove a legacy grant as above.

##### Offline workspace migration

1. **Stop every old engine and writer first**, including other replicas and
   development engines sharing the data. Keep them stopped through backup,
   dry-run and import. Stop the browser service before taking its profile
   backup. Do not delete volumes or run `down -v`. Keep the old engine image,
   Compose project name, environment and PostgreSQL image/extension versions.
   Already dispatched node actions and external posts cannot be rolled back.
2. **Take an offline, restorable backup.** Save the original database and
   **every provisioned member database**, including suspended accounts, with
   names, owners, ACLs, comments and sequences (for example `pg_dump -Fc
   --create` for each, as the PostgreSQL administrator). Save cluster roles
   and grants separately (`pg_dumpall --globals-only --no-role-passwords`);
   preserve passwords in your secret store, not a public file. A dump of
   `croffle` alone is not a pre-upgrade backup. Verify a restore into a
   throwaway cluster before proceeding.
   Back up `ai-profiles`, browser profiles (also profiles on nodes), and the
   [engine key](#the-engines-secret-key) as one consistent set. Keep the key
   separately protected. Preserve file ownership/modes, member subdirectories,
   externally supplied `CROFFLE_SECRET_KEY` and external reader configuration.
   The importer neither moves files nor replaces keys. Do not copy live
   PostgreSQL data files as a substitute for a proper backup.
3. Provision the roles above, retain access to legacy sources, and install
   the new engine image **without starting the serving engine**. Use the
   exact same Compose project, environment and all unrelated overrides as
   the installation, selecting the new ingress file as described in
   [the ingress upgrade](#upgrade-an-existing-ingress-installation); remove
   only legacy `public`/`https` profiles. Run a one-shot operator container:

   ```sh
   dc run --rm --no-deps --entrypoint croffle-engine engine migrate-workspaces --dry-run
   dc run --rm --no-deps --entrypoint croffle-engine engine migrate-workspaces
   ```

   Outside Compose the equivalent is
   `croffle-engine migrate-workspaces [--dry-run]` with the existing
   `DATABASE_URL` and optional `CROFFLE_RUNTIME_PASSWORD` in its environment.
   On Dokploy, with the application stopped, use the matching image and the
   same database/network and profile/key mounts for a one-shot container;
   do not restart the app just to `docker exec` the command.
4. Inspect the command's verification report. It discovers pending members
   from the **trusted primary directory**, not arbitrary database names.
   Each source must be `croffle_user_<USER_ID>` on the same PostgreSQL server,
   owned by the migration login, allow connections, and carry the exact
   binding comment `croffle:<PRIMARY_USER_ID>:<USER_ID>`. Missing or mismatched
   sources stop the import; restore the correct source rather than create an
   empty replacement. Legacy abandoned setup databases are not live members.
5. Dry-run rolls back destination migrations, data and import markers. Source
   upgrades needed for copying also roll back, in both modes. The real command
   commits destination migrations, all pending members' data and their
   `workspace_imported` markers **together**, after table-count and constraint
   verification. It copies physical tables, including files, hidden/retired
   records and the full event log, not only active views. Workspace-scoped
   keys preserve colliding IDs; shared sequences advance beyond imported
   allocations, including gaps. It does not drop, rename or rewrite the old
   databases. An error rolls back the destination; fix the cause and repeat.
   Successful repeats skip already imported members, even when their source
   databases are offline, and do not overwrite subsequent shared-data edits.
   Locks are an extra guard, not an online-migration facility: acquisition
   waits at most five seconds. Unknown/nontransactional migrations, schema
   mismatches and custom non-unit/cycling sequences are rejected, not
   partially copied. Resolve unsupported customization before retrying.
6. Only after successful import, start the new engine and browser. Check each
   account's existing device, chats/files, nodes, schedules and sign-ins
   before reopening access. All new members now get rows in the shared
   database, not another database. Keep the legacy databases read-only/offline
   and the backups until you accept the upgrade; the importer never deletes
   them. You may later remove the legacy HBA rule as a separate operator task.

**Rollback:** keep all engines stopped. A failed/dry-run import leaves no
committed destination cutover. For a committed upgrade, restore the
pre-upgrade **original and all member databases**, roles/grants, matching
profile volumes and the original engine key/configuration into a separate
cluster or freshly restored volumes; then run the old matching images.
Do not run the old engine against the upgraded shared schema or try to undo
it by dropping `workspace_id`. Legacy databases alone are not sufficient:
the original database changed too. New writes after reopening access are
not in the old sources; rollback discards them unless separately reconciled.
There is no online dual-write, merge-back, tenant export or automatic
downgrade, and no zero-downtime claim.

There are still up to **16 accounts**, including the first, suspended
accounts and legacy reservations; unused invitations reserve no place.
One runtime pool is shared, while workers, event streams and file
locations remain workspace-specific. Budget total connections, disk,
memory and provider costs. After cutover, back up the shared database plus
profiles and engine keys together. An invitation cannot recover an existing
account; correct database permissions and retry an unexpired invitation if
setup failed. Never grant `CREATEDB` to fix member signup.

### Delete legacy invitation rooms

This deletes the [legacy invitation rooms](#legacy-invitation-rooms) of
**every account** with their history, **for good**. Nothing does it by itself.
Chats with friends aren't touched.

1. While the engine is running, count the rooms:

   ```sh
   # Use the installation's dc helper, including its ingress and all overrides.
   dc exec engine croffle-engine delete-invitation-rooms --dry-run
   ```

   This changes nothing. After an update, start the new engine once first, or
   the command refuses. It shows for each account ID how many rooms were
   started here or joined, are open or closed and have posts, with the latest
   date, and the total, but no names or messages.
2. **Back up the database** and check that you can restore the backup. There is
   no other way back.
3. Delete with exactly that total. If the number of rooms has changed, the
   command stops; count again.

   ```sh
   dc exec engine croffle-engine delete-invitation-rooms --confirm <TOTAL>
   ```

It first closes the open rooms and tells the other servers. Those that joined a
room here have to ask for it themselves, so it waits for them for up to 70
seconds. It lists every server that didn't confirm; the room may look open
there for longer. Then it deletes account by account. If it is interrupted,
each account has either all of its rooms or none: count again and repeat.

It can't delete everything. The log keeps the events of the hidden chats in
which bots answered these rooms; those chats are marked deleted. Notes a bot
made, sessions at AI providers, backups and the other people's copies stay too.

### Rejoin long friend and group chats

A friend or group chat with 192 or more messages keeps its older ones apart: in
the column `past` instead of `timeline`, in both `croffle.local_rooms` and
`croffle.people_rooms`. A chat that was that long before the update that brought
`past` is split at its next message. You only need this section to have every chat whole in `timeline`
again, for example for your own tool that reads it.

1. Stop every engine that uses the database, then back it up:

   ```sh
   # Use the installation's dc helper, including its ingress and all overrides.
   dc stop engine
   dc exec -T postgres sh -eu -c 'pg_dump -Fc -U "$POSTGRES_USER" -d croffle' > croffle.dump
   ```

2. Join the messages as the database superuser. It is one transaction: either
   every chat is whole or nothing changed. With the triggers off, nothing is
   sent, announced or counted as new.

```sh
dc exec -T postgres sh -eu -c \
  'PGPASSWORD=$POSTGRES_PASSWORD exec psql -Xw -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d croffle' <<'SQL'
BEGIN;
-- Fail instead of missing the rooms of other accounts.
SET LOCAL row_security = off;
ALTER TABLE croffle.local_rooms DISABLE TRIGGER USER;
ALTER TABLE croffle.people_rooms DISABLE TRIGGER USER;
UPDATE croffle.local_rooms
SET timeline = croffle.room_document(timeline, past), past = '[]', past_count = 0
WHERE past_count > 0;
UPDATE croffle.people_rooms
SET timeline = croffle.room_document(timeline, past), past = '[]', past_count = 0
WHERE past_count > 0;
ALTER TABLE croffle.local_rooms ENABLE TRIGGER USER;
ALTER TABLE croffle.people_rooms ENABLE TRIGGER USER;
COMMIT;
SQL
```

If you start this or a later engine again, it splits each long chat at its next
message. This is no downgrade: an older engine refuses a newer database. To go
back to one, restore the backup from before the update.

### Pairing and operator commands

Operator commands talk to the database directly and need the migration-owner
`DATABASE_URL`. Ordinary commands apply pending migrations first.
`delete-invitation-rooms --dry-run` and `rooms-in-log status` don't: they change
nothing, and after an update they refuse to run until the new engine has started
once. `migrate-workspaces [--dry-run]` owns the offline transactional upgrade above.
With the installation's `DATABASE_URL`, ordinary commands operate on the
**original account**, even after an ownership transfer.
Device and node numbers may repeat in other workspaces. Use the app to
pair and manage devices for those accounts. Secrets are never passed as
arguments. With the Compose stack, run commands in the engine container, where `DATABASE_URL`
is already set; outside it, a missing `DATABASE_URL` stops the command
with a line that says what to set. On a fresh stack, pair your first
device using the origin you actually open: `http://localhost:8080`,
`https://localhost:8443` or your public HTTPS origin:

```sh
# Use the installation's dc helper, including its ingress and all overrides.
dc exec engine croffle-engine pair device '<ENGINE_ORIGIN>'
dc exec engine croffle-engine devices          # active ones only: id, kind, active
dc exec engine croffle-engine revoke <ID>      # deletes it; repeating is fine
dc exec engine croffle-engine rooms-in-log status   # friend and group chats; also on, off
```

`rooms-in-log off` makes the app read friend and group chats from their
original store again if they look wrong in the chat log. No message is lost,
and the engine doesn't turn it back on by itself. While it is off, images and
files in these chats aren't shown and can't be sent. `on` is refused until every
room in the log equals its original. Reload open pages after either.

`pair` prints only the link on standard output and a hint on standard
error; without an origin it uses `http://localhost:8080`, even for an
HTTPS installation, so pass the HTTPS origin explicitly. Common errors
add a `next:` line that says what to do. `croffle-engine
import` no longer exists: AI accounts sign in from the app (see
[AI engines](#ai-engines-codex-and-claude-code)).

- **Before the first device pairs**, `croffle-engine pair device [origin]`
  prints the owner's setup link. Pairing a node first doesn't change
  that. Open the link and submit your username and display name to finish
  pairing. If it expires, run the command again. **Only the latest setup
  link works**, even if you already opened an earlier one.
- **After a device has paired**, the same command pairs another device
  to the original account without asking for names. It does not reset
  the profile or restore ownership after a transfer. If you lost the
  first device key after signup, use this command for a new link and
  revoke the unused device. Never send this link to a new member.

The link `http://localhost:8080/#pair=<PAIRING_TOKEN>` is valid once for 5
minutes and works only on the machine running the stack. To pair a
browser, phone, or node on another machine of a trusted LAN (with
`CROFFLE_BIND_ADDR` set, see above), create the link with that LAN
origin instead of `localhost`, for example `croffle-engine pair device
http://<LAN_IP>:8080`, and open the app at exactly that origin
afterwards. Open the link in a browser: the app removes the token from
the address bar and stores the device key once pairing succeeds. You
can also open the engine address alone in an unpaired browser. This
doesn't sign you in. Choose **Paste a link** to enter a link for that
same address or its 64-character token, then **Pair device**.
On iPhone, Mac, and Windows, paste the whole
link into ["Server address"](#choose-the-server-iphone-and-mac) instead;
there is no separate field for a token. A node link is refused like
an invalid or expired one and stays unused, so you can still give it to
`croffle pair` before it expires; likewise `croffle pair`
refuses a device link without using it. If the browser already holds a key for
that address, the app asks
before replacing it. Before it uses the link, the app checks that it can
read its key store; if it cannot (a locked credential store, unreadable
stored data), it says so and leaves the link unused. If storing the
new key fails after the link was used, the app revokes the new device
again; if that fails too, for example because the network dropped, it
says so, and you then revoke the new device yourself: in Settings →
Devices on another device, where its details show when it was paired, or
with `croffle-engine revoke <ID>`; `croffle-engine devices` lists the
newest entry last. The key survives closing the browser;
"Disconnect" revokes this active device on the engine before forgetting its
key. This requires a connection and ends its outstanding links, including
invitations, as well as older links with no known issuer. Make sure you
have another way in. You can also use `croffle-engine revoke`.
The key is bound to the exact address: open the app under the same
scheme, host, and port you paired with. On `http://localhost` or
`http://127.0.0.1` the browser keeps the key encrypted under a
non-extractable key in IndexedDB; on a LAN
`http://` address browsers offer no Web Crypto, so the key is kept in
clear in `localStorage`. Either way, script running on that address can
read it; see
[docs/security.md](docs/security.md#m4-app-and-device-keys). Bots give
no AI reply until you sign in to an AI (node actions such as `/run` still
work): after pairing, open Settings → AI Accounts, or press "Sign in to AI
in Settings" in the chat
([details below](#ai-engines-codex-and-claude-code)).

On a phone, the bottom icons are **Friends**, **Chats**, **Inbox** and
**Settings**, from left to right. The solid icon marks the current screen.
The bar hides while the on-screen keyboard is open, leaving more room
for search results. Dismiss the keyboard to bring the tabs back without
clearing your search. In **Chats** and **Friends**, tap the keyboard's
**Search** key to do this. Confirming a character while typing leaves
the keyboard open.
On supported devices each tab tap requests light feedback, even if you
tap the current tab again. The app requests the same feedback when you check
or uncheck entries in **New chat** or **Share bots**, change an **Inbox**
filter, or change a chat's model, effort or **Fast** setting.
All four screens use the same background
and consistent text sizes for headings and lists.
On phones, screens and sheets ease into view. Turn on reduced motion
on your device for instant transitions.
Look for **Back** at the top left of conversations and detail pages.
**Settings** opens a list above the bar. Choose a
page for a full-screen view, then tap **Back to settings** to switch pages
or tabs (proposed [ADR 0202](docs/adr/0202-mobile-tabs-and-new-chat.md)).
In **Chats**, tap the floating **New chat** button at the bottom right
above the tab bar. **New bot**, **Organize**, **New folder** and
**Chat list options** sit beside the **Chats** heading, above search.
Opening a conversation, including a shared chat, gives it
the full screen. Go back to the list to switch screens.

On phones and larger screens, select the title of a shared chat or a
private group to open **Chat details**. This separate page shows the
full title and who's in the chat. In a shared chat, each person and bot
has a separate row, with the owner's name below each bot's name.
In a private group, the lead bot is marked **Lead**.
**Back to chat** returns you to the same place in the
conversation with your draft intact.

The chat list holds the chats with all your bots side by side,
like tabs, in an order you set and your devices share (proposed
[ADR 0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md)).

- **New chat** can [start a chat with friends](#shared-rooms) or open an
  empty message to your own bots. For a private chat "To" starts with
  the bot of the chat you have open, or with all bots of an open group chat, its lead
  first (proposed
  [ADR 0101](docs/adr/0101-new-chat-keeps-the-bots-of-the-open-group.md));
  with no chat open, it starts with the bot you used last. **To** opens
  the list of friends and bots with the draft's bots checked. **Add people**
  at the end of the **To** row opens the same list with nothing checked.
  With two or more bots, [Tab](#keyboard-shortcuts) in the message changes
  the one bot under **To** and keeps what you wrote.
  On a phone, both open a sheet at the bottom. Choose **Selected** to see
  just the friends and bots you checked and uncheck any you don't want.
  In the owner-confirmed New chat design, the title and first text line stay
  put on a wide screen while the field grows downward and the send button moves
  down. On a phone the field sits at the bottom, right above the keyboard, and
  grows upward. The
  text field grows to at most 384px on desktop or 352px on mobile; with less
  visible space, including above the keyboard, only the text scrolls earlier.
  After the first send, the existing chat layout and composer behavior stay
  unchanged (proposed
  [ADR 0377](docs/adr/0377-mentions-anywhere-and-multiline-answers.md) and
  [ADR 0442](docs/adr/0442-new-chat-composer-and-the-phone-keyboard.md)).
  If no bot is selected, you start in the recipient list. A message you had not sent
  yet stays, with the bots and model chosen for it. The chat is
  created when you send the first message, and it is always a new one
  with its own history, even if you already have a chat with the same
  bots. In the recipient list, choose **Write message** to return to
  your private draft. To continue instead, choose **Open existing chat**
  above it. This offers the most recently active visible chat with exactly
  those bots and the same lead (the first bot you selected), if any.
  The order of the other bots doesn't matter. Opening it doesn't send
  or copy your draft.
- **New bot** opens a page in the workspace. Enter a **Bot name** and
  choose **Create bot** to start writing to it, or **Cancel** to leave
  without creating anything. You can choose a signed-in account and
  model first; otherwise the bot uses the engine's default AI.
  Choosing an account checks its current models.
  If a model is missing, try **Refresh models**. If you know its exact
  ID, choose **Model → Custom…** and enter it in **Custom model ID**.
  This doesn't grant access to a model your account can't use. You can
  change the account and model later in Settings → Bots. A message you had not
  sent yet stays and is now addressed to the new bot. The list shows a
  chat with the bot once you send the first message. Other paired devices
  stay on the page they show.
- **Moving from OpenClaw, Hermes Agent, OpenManus or OpenMausBot?** In **New bot**,
  open **Import a bot** and choose **Local** under **Source**. No picker
  opens automatically. For automatic detection, update both the engine
  and the desktop app on this computer, then open croffle in the app
  (macOS, Windows or Linux). It lists bots found in standard locations.
  Choose one, click **Load bot** and confirm on this computer to let
  the engine's page read the files for review.
  In a browser, on mobile or in an older app, drop exported files or a
  folder where supported, or choose individual files. No folder is required.
  To search a connected computer with **Files** access, choose its name
  under **Source**. Both standalone and desktop nodes check `.hermes`,
  `.openclaw`, `.openmanus`, `OpenManus` and OpenMausBot's data folders in
  the node user's home as well as ordinary exports. If a bot is missing,
  update the engine and [update and restart the node](#self-hosted-nodes),
  then **Search again**.
  The search sends matching folder paths and the names of OpenMausBot bots
  through the engine, not files.
  A single match is selected automatically. If several
  bots match, choose one by name under **Detected bot**. No path is needed.
  **Load from node** sends files through the engine **before** review.
  **Include chat history** can expose whole logs and databases, even
  chats you won't import.

  **From OpenMausBot** (not the same product as OpenManus)? Update the
  engine, the node and the desktop app first. Each bot is listed by name,
  as `OpenMausBot · <name>`. Its personality, memory, notes and the skills
  that are turned on come along. **Chats don't**, and settings and sign-ins
  are never sent. A data folder moved with `OMB_DATA_DIR`, Podman and Docker
  volumes aren't detected. See
  [what is imported](docs/documents.md#openmausbot).

  **Hermes history?** A `state.db-wal` can remain after Hermes stops.
  Update and restart the engine and named node, or use the updated desktop
  app's detected **Local** bot. Both preview recent chats from `state.db`
  up to 8 GiB, including committed changes in a stable write-ahead log
  up to 512 MiB. Databases up to 64 MiB transfer whole only if both the
  log and rollback journal are absent or empty. Manual selection and
  drop require a standalone, checkpointed
  copy up to 64 MiB. Never delete journal files to make an import work. See
  [Hermes history](docs/documents.md#hermes-history) for limits and recovery.
  A `state.db` backup alone brings over chats, **not** personality, core
  memory or skills. [Add the profile files](docs/documents.md#missing-hermes-profile)
  before creating the bot, or edit its profile if you already created it.

  Choose **Add more** to load other files. Use **Review** beside each
  item to check what you're keeping. Remove secrets and instructions
  you don't trust. Select the notes and conversations you want, confirm
  you trust the selection, then choose **Use selection**. Back on the
  setup page, choose **Create bot** when you're ready.
  Personality (including identity), core memory and each skill body can
  now be up to **64 KiB (65,536 UTF-8 bytes) each**. The skills you select
  are on as soon as you create the bot, so read them first. A skill over
  8 KiB is kept intact but stays off until you shorten it and enable it.

  Each selected conversation starts as a separate
  **archived** private chat. To continue one, go to **Settings →
  Archived chats**, choose **Restore**, then open it in **Chats**.
  To ask about an old project in **New chat**, just mention its name
  in a private message to that bot. croffle looks for matching words in
  the bot's [other private chats](docs/documents.md#recall-notes-and-other-chats),
  imported ones included, and the bot can try other keywords.
  If it misses, try a distinctive phrase from the original.
  Update all clients before importing. The copy includes supported text
  and inline PNG or JPEG images, not linked files or a running agent. See
  [supported files, limits and what the AI sees](docs/documents.md#import-a-bot).
- **Titles** for private bot chats are made in the background from that
  first message. Rename a chat with F2 or from its menu: right-click it, or
  touch and hold it on a phone. Your name always stays.
- **Order, pins, and folders:** drag a chat, shared room or folder to
  reorder the list (on a phone hold it until its menu opens, then move on), or
  choose "Move to folder" in a chat's menu. Your order follows your
  account across devices. It doesn't change anyone else's list or post
  anything in a room. You can drop anywhere across the list,
  even in the indent beside nested chats. A line shows where it will go.
  To swap places with an adjacent chat, drop on its center.
  **Shared rooms** move into and out of folders and subfolders just
  like private chats. To bring a room back to the main list, drop it
  before or after a top-level row. You can also pin, hide and archive one,
  only for yourself. A new name is for everyone in it. Groups with only your
  own bots work like other private chats.
  To move a chat, room or folder, drop it on the top third of a
  folder row to place it before that folder, the middle third to move
  it inside, or the bottom third to place it after the folder and all
  its contents. Dropping in the gap after an expanded folder's
  contents also places the item after the folder at the same level.
  From the keyboard, Alt+Up and Alt+Down reorder, and Ctrl+X and Ctrl+V
  (⌘X and ⌘V) move a chat or folder into or out
  of another folder. "New folder" creates a top-level folder. Folders
  can nest up to eight levels deep and hold chats with different bots.
  A line ends the "Pinned" chats. Drop a private bot chat just above it
  to pin the chat or just below to unpin it. With nothing pinned yet,
  "Pinned" appears while you drag one. Pinning preserves the chat's
  folder: it returns there when you unpin it.
- **Organize** puts folders above chats in the main list and inside
  every folder, even when no chats need filing. "Pinned" stays first.
  At each level, folders keep their relative order. So do shared rooms
  and private chats together after filing.
  Organize never files shared rooms or sends their details to the helper.
  You can reorder the list again afterward.
  The first press only asks; press again to run it, or
  press Escape or elsewhere to cancel. Organize can file loose bot chats
  and re-file earlier machine placements, including into matching folders
  up to eight levels deep. Existing folders require the same project,
  product or specific topic; two loosely related chats can make a new
  top-level folder. Pinned, hidden, archived and channel-only chats stay
  out, as do archived branches and chats you ever placed by hand (including
  creating one inside a folder). Manual Organize may file a connected-app
  chat using its safe saved title and bot/profile data, never its messages
  or message-derived topics; automatic filing excludes it.
  "Undo" restores previous folders and ordering, even after an order-only
  change. Use it before the notice disappears. The latest manual undo
  remains available to API clients for one hour; a changed result can
  conflict rather than overwrite your changes.
- **Archive** removes a private bot chat and its messages from the main list
  and ordinary chat search without deleting them. Use the archive icon on its row or "Archive"
  in its menu. "Undo" in the
  notice, shown for 2.5 seconds, or Settings → Archived chats brings
  it back; until then it cannot be opened.
  Archiving a folder hides its whole branch, including shared rooms,
  until you restore the folder. It doesn't close those rooms or hide
  them from anyone else.
  For API clients, the separate read-only
  [`POST /api/chat/archived`](docs/security.md) lists archived private bot
  chats with bot names, folder paths, dates, message counts and previews.
  It searches titles, bot names and folder paths, including Korean substrings;
  `search_messages:true` opts into message text and matching snippets. It also
  supports filters (including whether an ancestor folder is archived), sorting
  by archive date in either direction, and bounded pages. Chats beneath archived
  folders are included; hidden chats, channel-only chats, deleted chats and
  messages taken back are not. Old unknown archive dates remain unknown; dates are
  recorded for new archive actions after migration `0179`. Settings →
  Archived chats uses this discovery for its details, filters and opt-in
  message search. Searching does not restore a chat or change ordinary search.
  Reminders and scheduled prompts of an archived chat keep running, and the
  chat comes back each time one does. From an archived folder it moves to the
  top level; the folder's other chats stay hidden. To keep the chat archived,
  pause or delete them first under [Schedules](#schedules).
- <a id="hidden-chats"></a>**Hide** (proposed
  [ADR 0360](docs/adr/0360-hidden-chats.md)) is for a private chat that should go
  on without you, such as one of a connected app or between bots. Choose it in the
  menu of the chat's row or heading, or in a group's details. The chat leaves the list and
  the unread counts, and its replies no longer alert you or show in the Inbox.
  Approvals, questions, failures and reminders there still reach you, but not the
  results of scheduled prompts.
  Hiding is no secret: **Settings → Hidden chats** lists these chats,
  search finds them, and you can open and read them. **Show**, or a message you
  write there, brings a chat back. Unlike archived chats they stay hidden when a
  schedule runs. **Hide chats of apps and bots** on that page keeps new chats of
  connected apps and work between your bots out of the list from the start. It is
  off by default, and an app or bot can also ask for it itself.

On wide screens, the list starts with **Search chats** and round buttons
for **New chat** and **New bot**. **Organize**, **New folder** and
**Compact Mode** are in **Chat list options** (the three dots) at its foot.
A chat with one bot goes by its title, followed by the bot's name; without a
title of its own it goes by the bot. A one-to-one chat with a person works the
same, and so do the chat's header, search, Inbox and the browser tab (proposed
[ADR 0356](docs/adr/0356-titles-first-table-copy-and-last-failure.md)).
A closed folder shows its title and up to three small faces of the
bots inside, and is highlighted only while it holds the open chat. An open
one is a card around its contents (proposed
[ADR 0326](docs/adr/0326-folder-heads-and-a-line-under-pinned.md)).
Chats outside folders sit between the folders, in your order.

**Back** and **Forward** are at the top left beside the list, in the Mac
app next to the window's own buttons. They retrace your steps within the
current workspace in this tab (proposed
[ADR 0300](docs/adr/0300-calm-floating-chat-layout.md)). Desktop Settings and
the bot profile are temporary layers, not stops in Back, Forward or Recent
places; opening or closing them keeps the Forward path (proposed
[ADR 0378](docs/adr/0378-scroll-and-navigation-without-surprises.md)).

Focus **Search chats** (⌘K on Mac, Ctrl+K elsewhere) to open a panel
over the chat without changing the list. Before you type, you can
pick up a draft, open an unread chat, or revisit a recent place.
**Search filters** limits matches to unread chats or drafts. The clock
inside the panel, **Recent places**, lets you search recent pages by
title. Use Up and Down to highlight a result, Enter to open it, or Esc
to close the panel. On narrow screens, typing filters the chat list
itself.

**Both searches also look inside messages** from two characters on, and show
them below the chats, newest first (proposed
[ADR 0317](docs/adr/0317-search-message-contents.md)). Choose one to open its
chat there.

- A message must contain every word you type, in any letter case. Parts of
  words count: "회의" finds "주간회의".
- Your messages, bots' replies, imported messages and everyone's messages in
  shared rooms are searched. Archived chats are not, nor are tool steps, the
  captions of images a bot shows, and what a bot had written of a reply that was
  stopped or failed.
- Words with two characters can take longer in a long history. If older
  messages are left, choose **Search older messages**.

By default each chat shows a second line with the start of its latest
message, and on a phone also its time. When a bot worked in steps, that is
its last message, not the first words of the whole reply (proposed
[ADR 0309](docs/adr/0309-previews-show-the-last-message.md)).
For one-line rows without a preview, switch on
**Chat list options → Compact Mode**. Your choice applies at any
width on this browser or device only (proposed
[ADR 0103](docs/adr/0103-compact-mode-for-the-chat-list.md)
and [ADR 0300](docs/adr/0300-calm-floating-chat-layout.md)).
In both views a badge counts
the bots' new replies, and messages from your other devices, that came in
since you opened the page; opening the chat clears it. A reload starts
again at none. The [app icon](#notifications-optional) can also show an
estimate while the app is closed.
An open or closed folder shows the total unread messages in the chats
listed inside it, excluding pinned and archived chats. When there’s nothing
left to read, it shows no number.

New private bot chats are automatically named and filed from their first
message by default. **Settings → General** controls the account-wide
combined choice; paired RPC clients use `AutoOrganizeGet`/`AutoOrganizeSet`
with `{"enabled":true|false}`. Off disables **both** automatic naming and
filing, not manual **Organize**. The one title-helper request may choose an
existing folder or create a new top-level folder with at least one related
eligible chat. It can move those chats even if earlier machine filing put
them in folders. Your manual placements, including root moves, win.
Unusable or stale filing leaves the valid title intact.

Automatic filing does not sort the list or replace the latest manual Undo.
Each automatic filing has its own one-hour undo record. API clients discover
these in `ChatTreeGet.auto_organize_undo_ids` and pass an ID to
`ChatTreeChange` as `{"op":"undo_organize","id":<UNDO_ID>}`.
There is no new automatic-undo screen or notice in this backend change.
Undo is atomic and can conflict after a move, pin, hide or archive; it never
silently moves a chat back after your own placement. See proposed
[ADR 0412](docs/adr/0412-persona-aware-organize-and-automatic-filing.md)
for limits and [ADR 0384](docs/adr/0384-settings-as-a-wide-screen.md)
for the existing setting.

Titles and Organize use the **helper model** in Settings → General →
Helper model. "Automatic" uses Luna when a signed-in ChatGPT account
offers it, otherwise the default model of a connected account. That account
may be another provider than the chat's bot, and what it gets counts against
its quota:

- for a title and automatic filing, the first message, up to 100 existing
  folder paths in 4 KiB, bounded eligible titles from other chats (not their
  messages), and bounded descriptive bot profiles;
- for Organize, up to 150 eligible chats' titles, up to 3 bot profiles per
  chat, and the start of the first and up to 2 latest messages you wrote,
  at most 200 characters each. Profiles include the bot's name and SOUL
  description/personality/instructions as quoted data, not helper
  instructions. The helper also gets topic keywords from across those
  chats, full folder paths and keywords from recent member titles, not
  their messages. Folder data takes up to 8 KiB of the 64 KiB request.
  MEMORY and USER are not sent.

The engine saves up to 6 keywords per eligible chat to reuse until you write
again. It picks them from your messages locally, without another AI request
(proposed [ADR 0155](docs/adr/0155-organize-with-bounded-chat-context.md)
and [ADR 0176](docs/adr/0176-organize-by-chat-and-folder-topics.md)).

Organize never sends bots' replies, tool output, channel messages, messages
that start with `/`, or messages of connected AI apps. It also leaves out
messages that look like they hold a password or key, but not other personal
content. Choose a fixed account under Helper model to control where this
goes; if it is signed out, chats are not named and no other account is
used. Without a working helper, Organize still files chats whose titles
clearly share topic words. It reports a helper error only if neither
filing nor order changed.

On a phone, open **Settings** to disconnect or choose **General** to
change the theme. On wide screens, Inbox, Friends and Settings sit at the
foot of the list. The theme switch and Disconnect appear beside them when
you point there or reach them with Tab, and always on a touch screen.
Paired devices are in Settings →
Devices. Choose
Light, Dark or System, which follows your device and is where you start. Your
choice is remembered on this browser or device,
also after Disconnect. On a desktop you can drag the edge of the chat list
(or use the arrow keys, Home, and End on it) to make it wider or
narrower; the width is remembered the same way, and a double click on the
edge restores its default. On a phone the list and a chat show one at a
time.

Scroll up in a chat to load earlier messages. Once you scroll upward, the app
fetches a page ahead of the top and keeps the visible message in place as it
joins, without replaying the chat's opening animation. Loaded history is
bounded in memory; scrolling down loads newer pages again, and no history pages
are saved on this device (proposed
[ADR 0378](docs/adr/0378-scroll-and-navigation-without-surprises.md)).

Click another chat in the list with a mouse and you can type right away,
at the end of any draft. Opening a chat with the keyboard or a tap leaves
the message box alone. On a narrow screen, those actions put focus on
"Back to chats".

What a bot works on shows in a small floating view over the open chat.
The "Screen" button in the chat's header pins it: on, the view stays;
off, it opens and closes by itself with the bot's work. With nothing
open, a press opens the same view with an "Open" button in place of the
picture. Nothing connects until you press that button, and you can already
move and resize the view; it stays exactly where it is when the picture
appears. "Close screen" or Escape closes it. Press the bot's face and the
words under the picture for everything else, such as the choice between
"Computer", the desktop of a node, and "Browser", the
bot's own browser (see
[Browser for bots](#browser-for-bots)). It starts with the one the AI
used last in a reply that is still running; "Open" connects to it. If
there are several bots in a group chat, you choose there too. "Node to
view" chooses between several nodes that share their screen, before the
preview and also while connected, small or large. "Browser to view" chooses
between "Default browser" and a node that offers one as well. The same menu
has another bot of this chat or another browser while one is live, in the
small view or the large one; the new one starts view-only and is pinned. If
the default browser, or the one you chose, is not available, switching to
"Browser" names another one and waits for "Open" before it connects, unless
the bot is using a browser then.

When a bot in that chat uses a node's screen or its browser, the view
opens by itself, view-only, and follows the bot from one to the other. It
closes 30 seconds after the work ends, and stays when the bot goes on
within that time; shell and file work does not open it. While it is
pinned or large it stays on what it shows. A view you open with
"Open" or switch yourself is pinned; press "Pin screen" in the view's menu to
let it follow the bot and close by itself. While a view is open, "Screen"
makes it large and pins it, and makes a large one small again.

Drag the view anywhere you like: it stays exactly where you let go, also in
the middle or at the very bottom over the message field, and always wholly
inside the window and above an open keyboard. Or focus it and press an
arrow key to move it to that edge. Before a preview, drag any empty part of
it, or focus "Move screen preview". It keeps its place until you close it or
open another chat; a live browser keeps it [for your
return](#a-live-browser-comes-back).

"Stop preview" in the menu ends the connection and goes back to the "Open"
button, in the same place and size. The `×`, "Close screen", closes the view. After
either, it does not open by itself for the rest of that reply. Opening
another chat ends the view too.

<a id="a-live-browser-comes-back"></a>
**A live browser comes back.** If a bot's browser was live when you left the
chat, it opens again when you return: the same browser, size, place and pin,
always view-only. It stays closed if you closed or stopped it, if nobody used
the browser for 10 minutes, if the bot finished more than 30 seconds ago and
the view was small and not pinned, or if the browser is no longer available.
Reloading the page forgets it. A computer's screen does not come back by itself
(proposed
[ADR 0324](docs/adr/0324-the-live-browser-view-comes-back-with-its-chat.md)).

The view first opens at the upper right, close to the edge of the window.
While it covers "Screen" in the chat's header, that button is hidden; "Pin
screen" in the view's menu does the same, and before a preview "Close screen"
closes it. On a phone it first opens below the header, so that **Back**
stays free; drag it up, or press the Up arrow key, to move it over the
header.

On a phone held upright the view is nearly as wide as the screen; on a
wider window it starts smaller. To resize it, drag the side edge of the
picture that faces the middle of the page: toward the middle is wider,
back is narrower. A small bar marks the edge, always on a touch screen
and otherwise when you point at it. With the keyboard, focus the edge,
"Resize screen preview", and press Left or Right to move it, or Home and
End for the narrowest
and widest size. A double click restores the default. The picture keeps
its proportions, and the view never gets wider than the window and is
narrower where the window is short, such as on a phone held sideways, to
leave room for the controls. Your width stays while this chat is open, also
when you switch between "Computer" and "Browser", expand and minimize,
stop the preview, or close the view and open it again; opening another chat
or reloading the page restores the default, except for a live browser that
comes back.

Click or tap the live picture, press "Expand screen", or focus the picture and
press Enter to make it large. In a wide window it then stands **beside the
chat**, which you go on using. Drag the line between them to change its width,
or focus the line and use the arrow keys, Home and End; a double click restores
the default, and this device remembers your width. "Fill the window" covers the
rest of the page. In a narrower window the large view always does. Escape goes
one step back, down to the small view, which is also "Minimize screen" in the
menu.

On a phone the large view fills the screen, with every button at the bottom.
"Chat" makes it small again. The number opens the tabs as cards, and there you
also change between "Browser" and "Computer".

The computer's screen is the first tab of the large view, and the browser's
tabs follow. The bot's face marks the tab it works in. Press another tab to look
at it: the bot stays in its own. Only while you have control does pressing a
tab change the bot's too. While a tab is still empty, the view shows "New tab".
To open a page yourself, take control and enter an address (proposed
[ADR 0367](docs/adr/0367-a-new-browser-view.md)).

The browser's picture fits inside the view, centered horizontally and vertically
like the computer's screen. Resizing the panel does not resize the shared page.
On a phone the page keeps the size it has for the bot. Pinch,
or tap twice while you only watch, to enlarge it for yourself; drag to move it,
with two fingers while you have control. This changes only your picture, not
the bot's viewport (proposed
[ADR 0378](docs/adr/0378-scroll-and-navigation-without-surprises.md)).

The small view is only for watching. To act yourself, make it large first.
"Take over" gives you a computer's mouse and keyboard
until "Exit takeover", while the bot can still act on it too. For a browser
"Take control" first waits for the bot's current step, and "Cancel
takeover" stops waiting; then the window is tinted and the browser is yours
until "Return control",
and the bot's browser actions wait meanwhile. Shift+Esc ends either. Making
the view small, switching, stopping, or closing also ends your control, and
what you see next starts view-only. One device at a time can watch a
computer; several can watch a browser (proposed
[ADR 0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) and
[ADR 0082](docs/adr/0082-one-screen-for-computer-and-browser.md)).

When the AI takes a screenshot of a computer or its browser, you can look at
that same picture in the open chat, whether or not "Screen" is open. It stays
out of the conversation: open the list of tool calls, then the step that took
it. If you approved the step, open the screenshot line in its approval card
instead. Click the picture to enlarge it like any other image in the chat.
There is nothing to turn on or off, and nothing else is captured. Pictures are
unfiltered and may show private content; every paired device showing the chat
receives them, opened or not. The newest 12 stay in the memory of that page
only and go when you leave the chat or reload. croffle does not save them, so
those taken while the chat was closed or the page hidden do not show later
(proposed
[ADR 0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md) and
[ADR 0154](docs/adr/0154-ai-screenshots-inside-their-tool-call.md)).

To keep a screenshot in the conversation, ask the bot to show you one. That one
is stored with the chat and in backups like any other
[image](docs/documents.md#show-a-screenshot), with everything visible on that
screen, and there is no way yet to delete it (proposed
[ADR 0157](docs/adr/0157-show-a-screenshot-the-ai-just-took-in-the-chat.md)).

Nodes themselves are managed in Settings → Connections → Nodes, where you
can also choose [which bots may use each](#which-bots-may-use-a-node); a
badge on Settings means that a node waits for your approval. On a phone,
open **Settings** and tap the pending node count to go straight to **Nodes**.
On wide screens, use the badge beside Settings instead. In the desktop app,
[This computer](#share-this-computer-from-the-desktop-app)
comes first in the list. The app uses names rather than internal node or bot
numbers. Numbers in parentheses distinguish equal names in a list; they
are not the numbers to use in commands.

On a phone the app keeps to the part of the screen the keyboard leaves
visible, so the message field stays above it (proposed
[ADR 0059](docs/adr/0059-phone-chat-in-the-visible-screen.md); on a real
phone only the "New chat" screen of the native iPhone app has been seen
with the keyboard open, and Safari is untried). Enter sends the message and
Shift+Enter adds a line; on an Android keyboard the key reads "Send". On an
iPhone or iPad Enter adds a line and the button sends; with a keyboard attached
to an iPad, ⌘Enter sends too (proposed
[ADR 0442](docs/adr/0442-new-chat-composer-and-the-phone-keyboard.md)).

While a bot replies and nothing is entered, the Send button is a Stop
button. Once you type or attach something it is Send again, and your
message goes out during the reply. Esc stops the reply in either case and
keeps your draft; without a keyboard, clear the draft to get the Stop
button back (proposed
[ADR 0141](docs/adr/0141-stop-in-place-of-send-and-with-escape.md)).

A bot can also give no reply when none is needed, such as to a closing "ok",
or when you ask it to stay quiet unless there is news. The chat then shows no
message and you get no alert; what it did, approvals and failures still show
([ADR 0395](docs/adr/0395-turns-that-end-without-a-reply.md), proposed).

In a private group of your own bots, just write: the lead answers at once. When
another participant suits part of your message better, or you ask for
several views or speak to everyone, the lead can bring others in; they
answer right after it, without a mention in the chat. To judge that, the
lead's AI also gets a short part of each participant's SOUL (proposed
[ADR 0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md); not
tried with a real AI CLI). Every bot in a group answers with its own
default model from Settings → Bots; a model, effort, or Fast mode
for one chat can be chosen only in a direct chat.

To choose yourself, put one or more mentions anywhere in the message, or use
`@all` for every participant; everyone you name answers at the same time,
and "Stop all replies" stops them together (proposed
[ADR 0377](docs/adr/0377-mentions-anywhere-and-multiline-answers.md),
amending [0064](docs/adr/0064-several-group-members-answering-at-once.md)).
Type `@` at the caret, even right after Korean text, to list the participants
and "Everyone (@all)". Pick with the arrow keys and Enter, a click, or a tap
(Escape closes the list), or use "Mention a participant". Confirming Korean
input does not pick a bot or send. The pick keeps the surrounding text and
separates the mention from following text. Matching mentions are highlighted
wherever they occur.

Names are exact and case-sensitive; the longest name wins. Participants
with the same name are numbered, such as "Helper (1)"; `@#<bot ID>` identifies
one exactly. A mention ends at whitespace, the end of the message, or common
punctuation such as a comma or exclamation mark. A period ends it only before
whitespace or the end, so `@Atlas.example` doesn't ask Atlas. A message whose
leading `@` names no one cannot be sent; an unknown inline `@` stays text.
Every addressed bot gets the whole message, not just what follows its name.

A command such as `/run` still goes to one participant: the one in its leading
mentions, or else the lead. Mentions in command arguments don't change who
runs it, and a slash in ordinary prose doesn't become a command. A bot you
mention alone can bring in others like the lead. Either may also ask other
participants by starting its reply with their mentions and a question;
mentions later in a bot's reply bring in nobody. Those brought in answer once
and bring in no one further (proposed
[ADR 0054](docs/adr/0054-one-visible-question-between-group-members.md)).

**Mention another bot in a one-to-one chat.** It is a reference, not a call.
For example, “Compare this with @Atlas, please” references Atlas. The chat's
own bot always answers, with your model choice intact.
It gets your original words and the identity of matching referenced bots,
including a name selected by number; no other bot gets this chat or a turn.
Unknown mentions and `@all` stay ordinary text. This also holds for messages
from a [connected app](#what-chatting-allows). `@Atlas /run ls`, where Atlas
is another bot, is prose, not a command for Atlas or the chat's bot.

**Mention another of your chats.** Type `#` and pick one by its title. In a
one-to-one chat with a bot, the bot reads the latest message of that chat and
can look up more of it, which also goes to that bot's AI provider. In a group
or with friends, only the title goes along, for everyone there to see. In a
message it is a link that opens the chat for you. Hidden and archived chats are
not offered. `@` and `#` also work where you write an answer to a bot's
question, except that a group's questions take `@` only. Start a heading with
`# ` as before.

**Ask another of your bots in a private group.** Mention any bot of your
account anywhere in the message, for example “What do you think, @Atlas?”
(proposed [ADR 0288](docs/adr/0288-mention-any-of-your-bots-in-any-chat.md),
amended by 0377; not tried with a real AI CLI):

- **Pick it.** The group's bots come first; your other bots follow under their
  own heading. You can name several; they answer at the same time.
- **It answers once.** A bot outside the group answers as a guest, without
  joining. The lead answers only when named too, or when no bot is named.
- **It can read this chat.** Recent messages go to that bot's AI provider, and
  it can look up older ones and the chat's notes. It doesn't get another bot's
  MEMORY or tool results.
- **It works as itself,** with its own default model, tools and approval
  settings. A command after leading mentions, as in `@Atlas /run ls`, is its
  own too; name only one bot then. A guest can't make reminders here.

To start a private group, choose **New chat → Add people**, select two
or more of **My bots**, then choose **Write message**. The first bot
leads. To change a private draft's recipients, choose **To**, check or
uncheck bots, then choose **Write message** even if you want just one bot.
Ordinary messages, in chats with bots and
[between people](#questions-and-private-requests), show basic
Markdown: bold `**`, italic `*`, strikethrough `~~`, inline code `` ` ``,
quotes `>`, lists, headings, and fenced code, with line breaks kept; web,
e-mail, phone and [app links](#links-in-the-app) become links, HTML is not interpreted, and images written in Markdown are not
loaded. The copy button in the top right corner of a code block copies its
code exactly as written, also over plain HTTP; while a reply is still being
written, it appears once the block is complete. Wide or tall tables scroll
inside their own box, also on phones, without widening the page. The box is at
most 24rem or half the viewport's height, whichever is smaller. At its top and
bottom, vertical scrolling can continue through the surrounding chat or
document. A table has the same copy button, outside the scrolling cells; it copies the whole
table with its bold text and links for editors, and as tab-separated
cells for spreadsheets and Slack, which turns them into a table of its own without
the bold text and links (proposed
[ADR 0356](docs/adr/0356-titles-first-table-copy-and-last-failure.md); not tried
with the real Slack). A fenced code block marked
`mermaid` shows as a diagram, such as a
flowchart or a sequence, once it is complete: click it to enlarge it, or choose
**Show code** for its source. One that has an error or is too large stays
code. Commands,
approvals, and tool output stay literal. To format a draft, select text,
open the formatting tools with "Format" in its [menu](#right-click-menus), or
by tapping "Formatting" on a touch screen, and pick Bold, Italic, Strikethrough,
Inline code, or Quote (hover or focus one for its name and shortcut);
Escape or a click outside closes them. The
[shortcuts](#keyboard-shortcuts) work without opening them.
While you write, the message field already shows that Markdown in place:
bullets, numbers, checkboxes for `- [ ]`, quotes, headings, links, code, and
emphasis, with the other marks in gray. Shift+Enter in a list or quote starts
the next item, and in an empty one ends it; Tab and Shift+Tab move an item
under the one before it and back out. A draft over 8,000 characters and a
command such as `/run` show as written (proposed
[ADR 0354](docs/adr/0354-markdown-while-you-write.md)).
The message is sent exactly as typed.

**Do something with a message.** Point at it, or focus it with the keyboard,
and a small bar below it offers "Reply", "Copy", and under "More" what else
there is. Right-click it, or touch and hold it, for all of that in one menu.
"Copy" keeps the source Markdown, with hidden characters spelled out. "Copy
link" copies a link to that message, described after the address table below.

**Reply to a message** (proposed
[ADR 0362](docs/adr/0362-reply-to-a-message.md)) with "Reply", or on a touch
screen by swiping it to the left. The message field shows what you answer; X
lets go of it. Your message then carries the quote, and pressing that goes to
the original, however old. The bot is told which message you mean and gets the
start of it, so that text goes to its AI vendor again. In a group a reply still
goes to the bots you mention, or to the lead.

**When a bot waits for other bots,** one quiet line under the message that asked
for the work names the bots whose replies it awaits. If long results were
shortened for the reporting bot, each has its own full-reply action under the
message quoting it. Reading and closing it never sends it again or asks a bot
to do more work.
A muted divider marks when shortened context is actually applied, not just
prepared; older messages remain readable. These owner-confirmed designs need
an upgraded engine ([ADR 0385](docs/adr/0385-bot-waits-full-replies-and-compaction-divider.md),
proposed).

**Edit a message** you sent to a bot (proposed
[ADR 0365](docs/adr/0365-edit-and-take-back-messages.md)) with "Edit". What came
after it is dimmed, and goes when you send the new text; the bot answers again.
**Go back to before a message** with "Go back to here", under "More" or in its
menu. After you confirm, it and everything after it go, and its text is back in
the message field. "Undo" brings them back until something new is said. A reply
that still runs is stopped first. Only the conversation goes back: files the bot
changed and messages it sent stay as they are, and what you took back is hidden,
[not deleted](docs/security.md#forked-chats-and-messages-taken-back).

**Fork a chat** (proposed [ADR 0364](docs/adr/0364-fork-a-chat.md)) to try
another direction. "Fork from here" on a message copies the chat up to it, and
"Fork this chat", in the menu under the chat's name, all of it. The new chat
stands below the original in the list. The copied part is dimmed, and the line
after it leads back. The bot goes on from the copied messages; of a long chat it
gets the latest part and can look up the rest. Chats of connected apps and
friends' rooms have neither.

**When a message was sent** stands small under the last one in a row (proposed
[ADR 0363](docs/adr/0363-when-messages-were-sent.md)). Point at it for the date
and seconds; on a touch screen they are at the top of the message's menu.
Messages from before croffle kept times show none. A message that did not go
out says so there, with "Send again"; its bar and menu let you edit or discard
it.

To send images or files, press "Attach files", or paste or drop them
anywhere in the chat: up to 6 in one message, with or without text. They are
uploaded only when you send. Images can have 8 MiB together. PNG and JPEG
images of up to 4 MiB go as they are; larger ones and other formats your
browser can open, such as WebP and, on Apple devices, HEIC, become JPEG on
your device first. More on [files](#files-in-a-message) below. A bot can show
images in the chat too, also several at
once and image files from a node; ask it to. It can also
[make a picture](docs/ai-engines.md#image-generation), through a connected Codex
account. Click any image, before or after sending, to enlarge it over
the dimmed app, at its own size or smaller to fit. Pinch, use the wheel or
trackpad, or press "Zoom in" and "Zoom out" to zoom, and drag to move a zoomed
image. When the message you are writing, a sent message, or a bot's gallery
has several, the arrow buttons or the Left, Right, Home, and End keys show the
others of that message. Click or tap once, on the image or beside it, press
the X, or press Escape to close it. Images are stored
in the engine's database with the message, every paired device can see them,
and images you send go to the AI vendor of each bot that answers, and to OpenAI
when a bot uses them to make a picture.
Continuing an imported chat doesn't resend its old images. croffle does not check
what is in them and does not remove a photo's metadata, such as where it was
taken, and there is no way yet to delete one. This works in the
app only, not in Discord or Slack, and has not been tried with a real AI CLI
(proposed
[ADR 0113](docs/adr/0113-images-in-chat-in-both-directions.md)).

#### Files in a message

Besides images you can attach text and code, CSV, Excel (`.xlsx`) and PDF
files (proposed [ADR 0318](docs/adr/0318-files-in-chat.md)). Text and CSV
files must be UTF-8 and at most 1 MiB, Excel and PDF files at most 10 MiB.
Save other documents as PDF.

- **Bots get only text.** For Excel and PDF files your device reads it before
  sending. Layout, charts, formulas and scanned pages are not in it. Of a very
  long file only the start goes along, and the message says so. Bots read long
  files in parts, so ask about the part you need.
- **Anything in a file goes to the AI vendor** of each bot that answers, and
  is not checked for passwords or keys. Remove them first.
- **Files stay.** They are stored in the engine's database, and there is no
  way yet to delete one. Every paired device can download the original from the
  message, but only in a browser: the desktop and phone apps can't save files.
- **Behind your own proxy,** allow request bodies of 20 MiB and up to
  3 minutes for `/api/chat/files`. The Caddy setup of this repository already
  does.

Files work in chats with your bots and with friends in the app, not in Discord
or Slack. In a chat with friends every server needs a version that supports
them. They have not been tried with a real AI CLI, a real phone, Safari or
Firefox.

#### Questions from a bot

In chats you start in the app, bots are told to ask on a card instead of in
a message, even for one quick question (proposed
[ADR 0178](docs/adr/0178-question-cards-and-remembered-preferences.md)). Choose or type
your answer, press "Send answer", and the bot goes on where it was. On a card
with one simple choice, a tap on an option sends it at once. You can also ask
for a card: "Ask me before you choose the colors."

- **Nothing is chosen for you.** A recommendation or a value already filled in
  counts only when you send it. By default a question waits even after the
  reply ends or the engine restarts. A late answer lets the bot pick up the
  work in a new reply. If the bot sets a time limit, the card closes at that
  limit or the end of the reply, whichever comes first.
- **Other ways to answer,** where the card offers them: "Something else" takes
  your own words, "Let … decide" lets the bot choose, and "Skip" only means
  that you do not say. "Don't answer" closes the whole card without an answer.
- **Several lines.** Text answers and "Something else" grow as you write.
  In every free-input question card in the app, including Inbox, Enter and
  Shift+Enter add newlines on physical and phone keyboards; neither sends.
  Only the send arrow ("Send answer") sends your answer, and confirming Korean
  input never sends. OS notification quick replies keep their existing
  behavior. Text answers normally allow 500 characters, long text 4000,
  and "Something else" 500; the bot may set a different text limit
  (proposed [ADR 0377](docs/adr/0377-mentions-anywhere-and-multiline-answers.md)).
- **Or just write.** Sending a message in that chat closes its waiting cards
  without an answer, as "Don't answer" does, also from another device (proposed
  [ADR 0271](docs/adr/0271-a-message-closes-a-waiting-question.md)). What you
  had filled in on the card is not sent. The bot gets your message as usual,
  during its reply or after it.
- **Any device.** The card is on all your paired devices, and the chat list
  marks the chat. The first answer counts, and the card closes everywhere. In a
  group chat the answer goes only to the bot that asked.
- **Stop** cancels the question of the reply you stop.
- **It is not an approval.** Your answer never allows an action.
  [Approvals](docs/security.md#approval-mode) stay separate.
- **Never enter a password, API key, token, recovery code or card security code
  in such a card,** also if the bot asks for it. croffle refuses what looks
  like one but cannot recognize them all. Use a
  [secure form](#vault-and-secure-forms) for website credentials. A
  [one-time code](#one-time-codes-in-chat) is the only exception.
- **Files** can be text, CSV, or Excel (`.xlsx`, up to 2 MiB), with at most 16
  KiB of text in them. An Excel file is turned into CSV on your device: hidden
  sheets are left out, but **hidden rows and columns are sent**. Open "Text the
  bot gets" to see exactly what goes out. Old `.xls` files and files with a
  password do not work.
- **Photos.** A bot can ask for photos (proposed
  [ADR 0435](docs/adr/0435-images-in-question-cards-and-photo-answers.md)).
  Press "Add photo" to choose or take them, or drop or paste them on a
  computer: up to 6 on a card, 8 MB together. Larger ones are made smaller on
  your device. They leave it only when you press "Send answer". If one cannot
  be uploaded, remove it or press "Send again", which goes on from there.
  The photos stay in the chat and in backups, and go to the bot's AI provider.
- **Pictures on the card.** The bot can put pictures it sent below a question
  and beside the options. Press one to see it large; "Choose this one" there
  picks its option without sending your answer.
- **After you answer**, the chat keeps a summary that can include what you
  typed, but not file contents. In a direct chat or a private group, the bot may also
  remember a lasting preference for later direct chats with it, without asking
  you to confirm. It is told not to save sensitive or one-time answers.
  The bot's settings list them under "Remembered answers", where you can forget
  one or all of them. The chat summaries stay.

How often a bot asks is set under Settings → Bots → the bot →
"How often it asks back": "Rarely", "Normally" (the default), or "Often". Each
choice says when the bot then asks.
Cards also come from schedules, other bots' work and connected apps, but there
the bot is told to ask only when it cannot go on without the answer. A question
from an answer on Discord or Slack, a webhook or a friend waits under "Channel
approvals"; the person there never sees it (proposed
[ADR 0336](docs/adr/0336-every-turn-has-the-same-abilities.md)).
You can [turn on notifications](#notifications-optional) for waiting questions
and answer simple ones there on a Mac or in an HTTP tab.
None of this has been tried with a real AI CLI. All fields and limits:
[docs/documents.md](docs/documents.md#agent-tool-ask).

#### Long messages between bots

A bot can hand work to your other bots and report back later. Briefs stay
whole within the 16 KiB limit for the exact approval, including its framing
and all briefs; replies stay in their existing events. Read pages hold at
most 12 KiB of JSON-escaped text. If a preview is cut, the bot can follow `/bots read`
to recover its sent brief or completed result, or its own received brief,
without asking for the work again. It does not gain another chat's history.
[Paired wait snapshots](docs/documents.md#bot-wait-data-for-paired-apps) expose
queued, running, completed and failed work as app data, with a flag for cut
report previews. [Reply pages](docs/documents.md#reported-reply-pages-for-paired-apps)
recover completed reported replies without another model run, only for the
exact source chat while its source and report turns remain visible.
Waits attach to the sending turn, replies to the report turn with each
target's name. Chat UI is handled separately, not built in this branch
(proposed [ADR 0379](docs/adr/0379-reread-bot-messages-and-wait-data.md)).

#### Vault and secure forms

**Use a paired device and prefer HTTPS.** Vault and secure forms also work
over HTTP on the engine computer or a **trusted local network**. On
insecure HTTP pages the app warns at credential entry but doesn't block
you. Anyone on the network path can read or change the traffic, including
your device key, passwords and provider credentials. Dashlane service
device keys include the master password.

Public client addresses still require HTTPS, even with `CROFFLE_ALLOW_PUBLIC=1`.
The engine uses the client address it sees through [ingress](docs/security.md#vault-and-secure-forms).
A proxy or tunnel can make outside traffic look local. Never expose the
HTTP port to the internet. This allowance is only for connecting to
croffle. Site logins still require the exact origin of the page.

**Websites over HTTP work the same way**, such as a router or NAS on your
network. Save the full address, e.g. `http://nas.example:5000`: a login for
`https://` is never used by itself on `http://`, or the reverse. **HTTP isn't
encrypted**, so anyone on that network can read the password or change the
page ([limits](docs/security.md#sign-in-over-http)). Use a password you use
nowhere else.

**To sign in once, you don't need a Vault item.** In a direct chat or a
private group, ask the bot to sign in to the site in its
[default browser](#browser-for-bots). With Computer use on Auto it can find
the fields, fill and submit them and go on with the password or code by
itself (proposed [ADR 0269](docs/adr/0269-one-call-sign-in-and-no-automation-flag.md)).
A step that isn't allowed in advance asks you on a form, without saving.
One approval can [cover the next steps](#next-sign-in-steps) too.
Never put secrets in chat or an ordinary question card.

**Emails and names aren't treated as secrets** (proposed
[ADR 0292](docs/adr/0292-the-bot-enters-emails-and-names-itself.md)). The bot
types an email, name, address or URL itself, without a form, even if it's in
Vault. With Computer use on Auto it can read the **Email**, **Text** and
**URL** fields of an item it may use automatically on that site. These values
go to your AI provider and can appear in the chat. Passwords, codes and all
other kinds of field stay hidden from it. **Don't save a secret in a Text
field**: use **Password** or **Concealed text**. To keep a bot from reading an
item, choose **Ask each time**. This also applies to items you saved before.

Every workspace has a Vault, but only the **original workspace** has the
default browser needed for secure forms. A node's browser can't replace it.

Of all sign-in secrets, only a [one-time code](#one-time-codes-in-chat) may
go in chat or on a question card.

**Where do the values go?** The bot can request one of these:

- **Fill and sign in.** Fills the sign-in fields on the page and presses the
  form's button or Enter. Until croffle reports back, the browser's own form
  handling can only send a POST to the same site. **Scripts on the
  page aren't limited**: they can read and send the values anywhere.
- **Fill on the page** (`filled`). This works with visible, editable text
  fields in the main page or a [sign-in frame](#sign-in-frames),
  including JavaScript sign-ins that ask for
  one field at a time. **Scripts on the page can read and send the values
  immediately**, even masked passwords. Filling doesn't click or submit.
  The site may advance on its own, or the bot can choose Next or Sign in
  separately. Each new step needs a new request.
- **Submit to the site** (`submitted`). For a supported form the browser
  can instead send one POST to the same origin without putting
  the values in the page. It doesn't follow redirects or show the reply.

**When does it ask?** If the bot doesn't name a saved item, the form
checks saved items and connected 1Password and Dashlane accounts for
the exact origin, even without a prior search. With Computer use
on Auto, one eligible match across all sources can fill, submit or sign in
without a prompt. A live login needs bot access and compatible site fields.
A saved item needs automatic approval and matching input names. Sending a password
to anything but a password field **always needs your decision**, even
for a named saved item. Nothing is saved automatically. Trust the entire
origin, not just its login page.

With Manual, an incomplete lookup, no match, multiple matches, no
permission for automatic use or a request to choose, the form asks you:

1. A new form opens automatically once while you're viewing that chat.
   Opening it doesn't send anything. Check the bot, exact origin
   and which fields receive each value. For a direct fill, review the
   field type, position and name if shown. A text field can show a
   password in plain sight. The bot supplies the title and labels and
   can be misled by a page.
   Choose **Cancel request** if unsure. Closing the form clears your
   entries but leaves the request pending. Choose **Open form** to reopen
   it before the request expires after five minutes.
2. Choose a matching account and approve. This doesn't save it. It covers
   this step only, unless the form says that it also covers the
   [next steps of this sign-in](#next-sign-in-steps). If the bot named a
   saved item, you can only use that item or cancel.
3. Otherwise enter your values and check whether you're filling the
   page or submitting to the site. A request without saving has **no
   save control**. If offered, **Save to Vault** is off unless selected.
   After a fill or submission this creates a built-in item for that bot
   and origin, set to ask each time. Fields marked as one-time codes
   aren't saved. Don't save a code under another label.

**Enter goes on** (proposed
[ADR 0321](docs/adr/0321-enter-and-visible-usernames-in-the-secure-form.md)):
to the next field, and from the last one it does what the main button does.
It also answers **Use this account**, searches, and submits a login you
chose. It never checks a box: confirm a login of another site with a click or
Space. Usernames and emails show while you type, unless the page hides them.
Everything else is masked.

The tool returns an outcome, not your entries. Neither outcome proves
sign-in. Even a failed request may have reached the site. Don't repeat
the request to check.

**“Sign in as alex@example.com?”** If the bot isn't sure which login to use
but knows an email or username of yours, it proposes that on the form. The
form opens right away and croffle starts looking in 1Password and Dashlane,
even before you answer. Check the address and the site: **the bot suggested
the address and can be wrong or misled**.

- **Use this account** looks for that login. If the lookup is complete and
  finds just one, a 1Password login for this exact site with that username,
  the form uses it. Otherwise, and always for Dashlane, you confirm or
  choose from what was found. If the step only asks for a username or
  email, the form uses the address as shown, without waiting.
  When the bot signs in in one go, this fills the fields and submits them.
- **Use another account** opens a search by name or email.
- **Enter manually** lets you type the values yourself.

Nothing is filled before you answer, even with Computer use on Auto, unless
you already [trust that login](#trusted-sites) for this site or approved it
at an [earlier step](#next-sign-in-steps). If the form
says some logins may be missing, search by title or enter the values.
croffle remembers the login names it found for up to a day and refreshes them
as you use them, but never keeps passwords or codes for this. If you just
changed a login, search again. While it says that logins are still loading,
you can already choose one it shows. A large account can take a few minutes
the first time, also after you closed the form.
Dashlane logins are found by title or connection name, not by login email.
You can also ask for an account, for example: “Sign in with
alex@example.com.”

<a id="next-sign-in-steps"></a>
**Asked once per sign-in.** With Computer use on Auto, approving a login for
an email or password step can also cover the next steps on that exact site,
such as the password and the one-time code (proposed
[ADR 0270](docs/adr/0270-one-approval-per-sign-in-and-cached-login-names.md)).
The form says so before you approve. This lasts **10 minutes** from your
answer, in this chat with this bot, and fills each of username, password and
code at most once. During that time **the bot can fill the remaining ones
without asking**, also after another message from you. Nothing is saved, and
it isn't a [trusted site](#trusted-sites). The form still opens if croffle
can't find exactly your login or the login has no code.

- **To be asked at each step**, choose **Enter manually** and type the
  values, or set Computer use to Manual.
- **To end it early**, lock Vault. That can't recall values already sent.

Update the engine and the web client together: an older app asks at each
step. This hasn't been tried with a real 1Password account or site.

**Login missing or saved for a different site?** Before sign-in, ask
the bot, for example: “Open the secure form and let me choose my Google
login, even if the website doesn't match.” This asks for the picker even
on Auto with one matching account or a trusted site. The destination
stays the actual page. Don't change a saved website just to make
it match.

On your paired device, select **Choose from other sites**, type part of a
name or email and search. An empty search lists up to 256 logins. If an email
finds nothing, try the title. If a node reads your vault, **update it along
with the engine**: searches find nothing through an older one. You
can choose a 1Password or Dashlane login with a different or missing
website, or a compatible Vault item saved for another origin. The
bot must already have access. Check the account and exact
destination before confirming separately. **A lookalike site could steal
your password.** A POST sends it to that site; a direct fill also exposes
it to scripts immediately. Cancel if unsure. **Fill once**, **Fill and sign
in** or **Submit once** authorizes this step and, if the form says so, the
[next steps of this sign-in](#next-sign-in-steps). It doesn't add a website
to the login or save a copy, and later sign-ins ask again. A request locked
to one item can't use this option.

<a id="trusted-sites"></a>
**Don't want to choose again?** After selecting the login and confirming
the destination, check **Trust this site for this login**, then **Fill
and trust**, **Sign in and trust** or **Submit and trust**. It's off by
default and available for 1Password and Dashlane logins and saved items
with automatic approval, not items set to ask each time.

With Computer use on Auto, this bot can then use that login on that
exact origin without asking in your private direct chats, and for people
it answers in Discord or Slack with app tools on. **This
covers later steps too, including passwords and codes**, even if you
only filled a username now. Trust the whole origin, not just this page.
The form still asks if:

- another login matches, you trust more than one login for this bot and
  site, or the lookup is incomplete;
- the login or connection changed, or the bot lost access;
- the page's fields don't qualify for automatic use, including a password
  going to a non-password field;
- you ask to choose, the bot proposes a different account, or Computer use
  is on Manual.

To review or remove trust, open **Settings → Vault → Trusted sites** and
choose **Revoke**. This works even while Vault is locked or the provider
is offline. Changing the login or connection, or rotating the Vault key,
makes an entry outdated. It stays listed and keeps the form asking, even
after you trust the new version, so revoke the old one. Revoking stops
future automatic use, but can't recall values already sent or sign out
of the site.

**No matching secure form fields?** This is about the current page, not
whether you have a saved login. A snapshot can wait briefly for fields
to appear or become usable. The bot can check the sign-in tab or popup
and take a fresh snapshot without reloading. A site passkey prompt isn't
supported. An unrelated frame doesn't prevent filling fields on the main page.

<a id="sign-in-frames"></a>
**Sign-in inside a frame.** Some pages show the sign-in of another address in
a frame, as `www.icloud.com` does with `idmsa.apple.com`. If the page itself
has no sign-in fields and exactly one visible frame does, croffle fills
that one (proposed
[ADR 0284](docs/adr/0284-secure-fill-in-sign-in-frames.md)). The form then says
`Sign in to idmsa.apple.com on www.icloud.com`. **Check the first name: that
site gets your password.**

- **A login saved for another host isn't found by itself,** such as one for
  `apple.com`. Pick it with **Choose from other sites** on the form, once, or
  [trust it](#trusted-sites) for that site.
- **Two sign-in frames** on one page aren't filled, nor are HTTP frames on an
  HTTPS page or the reverse, and some fields that a site closes off from the
  outside. Take control there.
- This needs a new engine and browser service image. The image pinned in the
  Dokploy template doesn't have it yet. Real Apple pages weren't tested.

**In Discord or Slack** there is no form. With **Computer use** on Auto the
bot can sign in there only if it may use exactly one login without asking.
Otherwise it is refused; ask in your private chat with the bot
([more](docs/channels.md#what-stays-different)).

**Does a step need you?** For a CAPTCHA, a passkey or an approval on your
phone the bot can show a question card with **Open browser**. It opens the bot's default browser, not a node's: choose
**Take control** there, do the step, choose **Return control**, then answer
the card. The card itself gives nobody control.

Without such a card, if the step still has no matching fields, open
**Screen** in the chat, choose **Browser** and **Default browser**, then
**Preview** if needed.
Expand the live picture and choose **Take control**. Check the site,
sign in there, never in chat, then choose **Return control**.

<a id="one-time-codes-in-chat"></a>
**Got a one-time code?** In a direct chat or a private group you can send it to the
bot in a message, or enter it on a question card if the bot asks (proposed
[ADR 0272](docs/adr/0272-masked-secrets-and-one-time-codes-in-chat.md)). The
bot chooses the way to verify on the page and types the code in. A saved login
with a code can supply it without you.

- **Check the site.** Give a code only for a sign-in you started, and only
  for the site that sent it. A malicious page can make the bot ask for one.
- **It isn't secret in chat.** The code stays in the chat history and its
  backups, reaches your paired devices and goes to your AI provider. Use it
  before it expires. A [secure form](#vault-and-secure-forms) keeps it out of
  the chat, but the bot can still read it on the page.
- **Codes only.** Never send passwords, API keys, tokens, recovery codes, card
  security codes or croffle pairing codes. croffle can still refuse a code
  with letters in it. Enter that one on a secure form or take control.

<a id="after-a-fill"></a>
**What does the bot see after a fill?** The page, so that it can go on. Only
what went into a password field shows as `••••••` in its text. It can read
everything else you filled in: usernames, codes, and **a password or API key
in an ordinary text field**. **Screenshots aren't masked**, so a page that
shows a password as text shows it to the bot and your AI provider. A site can
also change a password so that it isn't recognized, and a restart of the
browser service ends the masking. See the
[limits](docs/security.md#after-a-direct-fill).

**Paired viewers see the page unmasked.** The site can keep the values. The
bot can stay signed in **even if you saved nothing**. Only sign in to
accounts you trust the bot to use.

**What happens to the browser?** Sending a secure form (even if it
fails) or taking control protects that bot's **whole default browser**,
not just one tab or site. Everyone and everything that can
[start a turn](docs/security.md#everyone-you-let-in-acts-as-you) can use it
through the bot. **Computer use → Auto**
lets the bot use existing sign-ins without asking. It can read private
pages, send messages or make purchases, even after a Vault grant expires.
Choose **Manual** for a card per action, including reads. Neither setting
alone authorizes a secure fill or submission.
Protection stays after sign-out, restart or unlock. On [upgrade](#upgrade-and-operation)
it applies to **all existing bots' default browsers**. It doesn't cover
node browsers.

**To stop access**, choose Settings → Vault → **Lock now**. This stops
secure forms, including one-time requests, and access to protected
browsers across your devices, even after restart. You can still see entry
details and delete entries, but not edit them. Lock doesn't recall work
already sent or sign you out. Use the site's own controls to revoke
sessions. Choose **Unlock** to resume; request a new form if needed.

**To save a credential**, open Settings → Vault → **Add item**.
For 1Password or Dashlane, [connect once instead](#external-providers).
Leave **Item type** on **Login** for a username and password. For other
credentials, choose API key, SSH key, File, Secure note, One-time password
or **Custom**. The type sets the starting fields for this item. Use
nonsecret names, field IDs and labels: eligible item metadata can reach the AI.
So can the values of **Email**, **Text** and **URL** fields if you allow
automatic use.
For a built-in one-time password enter the Base32 setup secret, not
today's code (six digits, SHA-1, 30 seconds). Files are for storage only.
You can't read back or export saved values. Keep a separate recovery copy.

1. Set the exact website origin, e.g. `https://login.example.com` without
   a path or trailing slash. For storage only, leave it empty and grant
   no bots access. Without a website, bots can use an item only for
   [desktop typing](#typing-into-desktop-apps).
2. Choose bots and approval on the item. **All** also covers bots you create
   later; for sensitive accounts choose individual bots. Expiry is optional.
   **One hour** or **Until midnight**
   (local time) limits access for **all** authorized bots. Expiry doesn't
   delete the item. Where available, keep **Ask each time** to review
   each use. Automatic use requires field IDs equal to the site's
   unambiguous input **names** (not element IDs) and Settings → Bots →
   the bot → Access → Computer use on Auto. The engine and browser service can run with your
   PC off. A reader on your PC cannot.
3. Review **Vault activity** for recent outcomes. A completed fill also
   counts as submitted here. **Read** means the bot read emails, texts or
   URLs of an item. Vault use notices are off by default for the workspace.
   When enabled, a private Inbox notice records a read or a request sent to
   the browser, not proof of sign-in. Sent values still raise no
   [alert](#notifications-optional); actual reads follow Important activity.
4. To edit, leave unchanged values blank. Re-enter all values when
   changing the origin or source,
   or the affected value when changing a field's ID, kind or label.
   Expiry, removing a grant and deleting an item don't end site sessions.
   Sign out or revoke access at the site too.

**To change a saved password**, edit the built-in item, enter or generate
a replacement, confirm it and choose **Save changes**. This updates
**only Vault**, not the website. Change the password at the site separately
and keep a recovery copy before saving. For an external item, change the
password at its source or [edit the original in 1Password](#external-providers).

**Rotate key** re-encrypts this workspace's Vault, not your passwords
at the sites or the engine's other data. Confirm the rotation, then
check the key version. Have the operator [back up the data and engine
key](docs/security.md#vault-key-rotation-and-recovery) first.

**Used item templates?** The upgrade removes reusable templates. Saved
items keep their fields, values and provider references. You don't need
to recreate them.

**Upgrading from Vault passkey approval?** The upgrade removes the
registration from croffle. There's no second factor for Vault actions.
Any paired device in your workspace can unlock Vault, rotate the key,
change grants and approve submissions. Review paired devices and revoke
any you don't trust before upgrading. The lock state doesn't change.

##### Typing into desktop apps

A bot can type a saved Vault value into an app on a
[node's screen](#allow-the-screen-on-a-mac) with Computer Use, for example a
password into a native sign-in window (proposed
[ADR 0266](docs/adr/0266-typing-vault-values-on-a-nodes-desktop.md); not
tried with a real Cua Driver, Mac or Windows computer). The bot names the
item and field but isn't given the value.

**Treat an item with desktop typing on as readable by its bots.** croffle
doesn't check which app receives the value and doesn't hide the screen
afterwards. A bot, or a page misleading it, can type a password into a
visible field and read it from a screenshot. Your AI provider then has it
too. Use an account with limited access, not your main password.

1. In **Settings → Vault**, add or open an item. For a native app you can
   leave the website empty.
2. Select only the bots that need it and set **Approval** to **Allow
   automatic use**. If you want an expiry, set it before you choose
   automatic use.
3. Turn on **Allow desktop typing** below Approval. It's off by default,
   also for items you already have. Changing the website, source, bots or
   expiry, or going back to **Ask each time**, turns it off again.
4. Check that the bot has Settings → Bots → the bot → Access →
   **Computer use** on **Auto**, and that it may use a node with screen
   access.
5. Ask the bot to use the item. This works in every turn, so people it answers in
   Discord or Slack can ask for it too.

**Items already linked to 1Password** have no Approval choice. Choose
**Edit** on the item: the checkbox is there if at least one bot has access
to the connection. You can also rename or delete the link, but not change
its fields, website, bots or expiry. Bot access and automatic use come from
the connection. **A bot you add to the connection later can type the item
too**, without another question. With the connection on **All**, so can every
bot you create later.

There's no question before each use; on Manual, desktop typing is refused.
The bot clicks the field first, and typing doesn't press Enter or Tab.
Each call types one field of up to 2048 bytes on a single line, so a key
with several lines doesn't work. Files can't be typed. Live 1Password and
Dashlane logins can't be typed either, only saved items.

A result of `typed` doesn't prove that the right field got the value or
that you're signed in. Check the app before trying again. **Vault
activity** shows these uses as Desktop. **Lock now** stops new typing but
can't take back typed values or sign you out of an app. It also doesn't
stop other Computer Use on the node. See the
[security limits](docs/security.md#typing-on-a-nodes-desktop).

##### External providers

By default, non-isolated Compose and Dokploy let **each local account**
connect installed 1Password (`op`) and Dashlane (`dcli`) independently.
Only the programs are shared, not credentials, items or bot access.
Trust the engine operator, host and CLI with the account you connect.
Members can browse their own connections, but secure forms still need
the [original workspace's default browser](#vault-and-secure-forms).

1. On your paired device, unlock **Settings → Vault**. Under **Vault
   providers**, choose **Add provider**.
2. Give the connection a name. Under **Provider and location**, choose
   **1Password · Engine** or **Dashlane · Engine**. Enter your own service
   account token or service device keys as described below.
3. Under **Bot access**, select only bots you trust to see account
   metadata and use matching logins on Auto, or leave all unchecked.
   **All** [includes bots you create later](#all-bots-in-vault).
   Choose **Add provider**, then
   **Test connection**. Repeat for each account you want to connect.

<a id="all-bots-in-vault"></a>**All bots.** With **All**, every bot you create
later can see the connection's account metadata and use its matching logins at
once, without another question. For 1Password that includes its linked
items, for Dashlane the whole account. **For sensitive accounts, choose
individual bots.** Checking every bot one by one isn't **All**: new bots then
stay without access. Before going back to an older croffle version, change
**All** to individual bots on every connection and item, or
[Vault can't load there](docs/security.md#all-bots-in-vault)
(proposed [ADR 0334](docs/adr/0334-all-bots-for-the-vault.md)).

**Missing an Engine option?** Check the [CLI installer](#ai-engines-codex-and-claude-code)
and [reader configuration](docs/security.md#external-vault-providers).
Leave `CROFFLE_VAULT_PROVIDERS` **unset**, not blank, for automatic readers.
Setting it replaces all defaults. Only the original workspace can use
explicit engine readers (even `op` and `dcli`) or the automatic Bitwarden
Secrets Manager (`bws`) reader. Bitwarden Password Manager (`bw`) needs
explicit configuration, an authenticated profile and an exact allowlist.
A separately configured standalone node is available only to the
workspace that paired it, subject to that node's grants.

**Dashlane.** The [reader](docs/security.md#browsing-dashlane) needs
Linux (`amd64` or `arm64`) with seccomp. On `amd64` the CPU needs AVX2: without
it, the installer logs `Illegal instruction` and `dcli` stays unavailable. In a
VM, choose the CPU type `host` or another with AVX2. You can use the app on any
supported device. Use a dedicated account with only the logins you're
willing to share with that host. **Service device keys contain
the account's master password.** Even testing the connection can expose
all its logins to that host. Dashlane doesn't support SSO or an OTP at
every account login for non-interactive devices. Don't weaken your
personal account to make this work.

1. On a trusted computer, use the [official Dashlane CLI](https://cli.dashlane.com/install)
   to run `dcli devices register "croffle"` and complete the
   [registration challenge](https://cli.dashlane.com/personal/devices).
   The CLI prints the keys once. Don't run the printed export command.
2. In **Add provider**, choose **Dashlane**. Paste only the value
   beginning with `dls_` into **Service device keys**, not the command,
   quotes or a master password. Keep it out of chat, logs and `.env`.

For a site match, save the full website with `https://` or `http://` in
Dashlane, not just a domain. Dashlane logins can't be saved as links.

**1Password.** Limit the [service account](https://www.1password.dev/service-accounts/get-started/)
to the vaults you want to share. Use read-only access unless you want
paired devices to edit originals. Paste its token into **Service account
token**, not chat or `.env`. The [reader host](docs/security.md#browsing-1password)
can see an entire selected item while finding its fields.

**Live lookup for both providers.** In Settings → Vault, choose **View
items** on one connection. Filter by title and open an item to see field
labels and kinds. There's nothing to link. **Test connection** doesn't
prove access to a particular field or permission to edit. An exact reader
allowlist permits testing but blocks browsing, live choices and edits.

For a 1Password Login, the list and secure form picker show the item's
username only when croffle can identify it unambiguously, never a summary
or the connection name. Large lists can omit usernames or editing controls
to fit without dropping login choices. Bots with **Bot access** and their
AI providers can see usernames, titles and field labels in direct
chats, private groups and answers to people in Discord or Slack, even for items you've
never used. Keep secrets out of these fields.
No password or other field value is shown.

Before asking you to sign in, the bot can search for logins whose website
matches the exact origin. It sees names, not passwords or field
references. If a reader is unavailable, some accounts may be missing.
An incomplete lookup prevents [automatic selection](#vault-and-secure-forms).

**Editing a 1Password item changes the original for everyone who uses it.**
Only a paired user can do this, not a bot. The service account needs
`read_items` and `write_items` on that vault. Changing these permissions
requires a new service account.

1. **Check the item in 1Password first.** If it has a passkey or you're
   unsure, edit it in 1Password instead. [JSON editing can erase a
   passkey](docs/security.md#editing-1password-items) that croffle can't
   detect, even if you only change the title.
2. In **View items**, open the item and choose **Edit** where available.
   Enter only replacements: title, primary website, username,
   password or other supported fields. Leave an input blank to keep
   its current value. Other websites stay on the item. Check the new
   website carefully: it can change where bots can sign in automatically.
3. Confirm **I verified this item has no passkey** each time you save.
   A new password here doesn't change it at the website. If you can't
   tell whether the save succeeded, check 1Password before trying again.

**Upgrading with a custom reader named `dcli`?** That name now belongs
to Dashlane. Move to a different custom kind and reconnect before
upgrading. [Check the upgrade steps](docs/security.md#browsing-dashlane).

**Before upgrading, review the bots on every 1Password connection.**
In addition to live lookup, each gets automatic permission for **every
previously linked item with a website origin**, even those set to
**Ask each time** or shared with fewer bots. Changing the connection's
bots changes access immediately. Expiry still applies. Unattended
submission still needs an explicit request for the current saved item,
its exact origin, matching form fields and **Computer use → Auto**.
Choose **Manual** to require review.

**Other providers.** Choose the provider as the item's **Source** and
enter one [reference](docs/security.md#external-vault-providers) per
field, not the value. Both the provider and item must allow the bot.
An item can be on **All** only if its provider is.

A node reader must be online and allow the bot too. croffle encrypts
connection credentials and saved references. It doesn't import or sync
provider entries. Only login names for secure forms and the sites of those
logins stay in the engine's memory, for up to a day of use. **It lists
1Password ahead** when you save a connection or unlock Vault, when a node with
the reader connects and at each start, so 1Password's own log can show reads
without a sign-in. A personal or Families account allows
[1,000 requests a day](https://www.1password.dev/service-accounts/rate-limits):
a list takes one plus one per vault, each username one. If lookups fail, the
engine's log names a reason such as `timeout` or `output too large`. It resolves saved references at use time
with no offline fallback. **Last check OK** reflects a recent success,
not a background check or a guarantee that a credential is still valid.

**To rotate provider credentials**, add a provider with the new credentials
and grant access to the intended bots. Before deleting the old connection,
move its saved items or delete them. In the web app you can't move or
recreate old 1Password links, only rename them, [allow desktop
typing](#typing-into-desktop-apps) or delete them.
Revoke the old credentials at the source.
For Dashlane, register a new device and remove the old one in Dashlane.
If the keys leaked, also change the master password and rotate exposed
secrets. Removing a connection doesn't revoke a device or end sessions.

See [security limits](docs/security.md#vault-and-secure-forms) and
[the bot's instructions](docs/documents.md#agent-tool-secrets). Live
provider access and real site sign-ins are unverified.

#### Secrets in commands and MCP

Proposed [ADR 0380](docs/adr/0380-saved-secrets-in-commands-and-mcp.md), with the
live-MCP-Login approval rule superseded by accepted
[ADR 0387](docs/adr/0387-live-mcp-logins-follow-permission.md).
Ask the bot to use a saved field, not to reveal, paste or encode a credential.
It sends a public-revision placeholder; the engine resolves it at execution.
[Syntax and transforms](docs/documents.md#secrets-in-tool-arguments) include
base64, URL encoding, `Bearer`, `user:pass` and Basic authentication.

**Command grants currently use the paired API, not a new Settings control.**
Use a trusted client implementing authenticated binary `/rpc` and
`RpcValue`, preferably over HTTPS/WSS. Vault still requires HTTPS or an
ingress-admitted local client. Do not send a Bearer HTTP request to a
retired route. Never run this setup through a bot or put real values in
chat, terminal history, scripts or logs.

1. Invoke `VaultGet` for the current `epoch` and saved metadata.
2. Invoke `VaultChange` with `op:"save_item"`, that epoch and a complete item.
   This example uses fabricated IDs and a value placeholder; enter the real
   value privately in the trusted client, never send the example as a key:

   ```json
   {
     "op": "save_item",
     "epoch": 1,
     "item": {
       "id": "",
       "name": "CLI key",
       "origin": "",
       "fields": [{"id": "key", "label": "Key", "kind": "api_key"}],
       "bots": [3],
       "approval": "ask",
       "desktop": false,
       "commands": true,
       "expires_at": null,
       "provider": null
     },
     "values": {"key": "<ENTER_PRIVATELY_IN_PAIRED_CLIENT>"}
   }
   ```

3. To enable an **existing originless item**, send its complete current
   metadata with `commands:true`, its current public revision in `id`, the
   current epoch, and `values:{}` to preserve unchanged encrypted fields.
   Do not strip a website origin to repurpose an item. Editing fields,
   origin or provider has the existing replacement rules. Each save changes
   its public revision: use the newly returned metadata.
4. Grant only trusted bots. `bots:null` includes future bots; `[3]` grants
   only that bot. Keep `approval:"ask"` for review, or deliberately choose
   `"auto"` for unattended use. Linked-provider effective grants still apply.
   Website and desktop typing permissions do not imply command permission.

The bot finds command items with `/secrets {"op":"command_items"}` and uses
JSON argv, such as `/run@2 ["client","<vault:ITEM:key>"]` with the real current
public revision instead of `ITEM`. `/job start` puts the array in its
`command` string. Upgrade the node; older nodes fail closed, never switching
to ordinary shell. Windows private commands require native `.exe` programs.

For MCP, a saved item instead needs the server's **exact HTTPS origin** and
its usual bot grants; the command opt-in is not needed. Only servers called
directly by the engine qualify, not node relays, app accounts, HTTP or stdio.
A live `<login:PROVIDER:password>` can use a fresh unambiguous exact-site
1Password or Dashlane Login when the connection grants the bot access,
without a prompt unless MCP tools is Manual. Live connections currently have
no ask-each-time setting. Commands/MCP tools on Manual or any effective saved
item on Ask requires one approval, with templates only and bound to the exact
target. Saved-item approval defaults are unchanged. Login discovery and value
resolution happen at execution, after approval only when one is required;
origin, freshness, grants and revocation checks still apply.

**Trust the recipient, not just the masking.** Known raw, joined and
transformed echoes are masked before output is saved or given to the model.
The node receives raw masks even for encoded arguments. Node links, process
lists, debuggers, crash dumps and destination logs can expose values.
A program or MCP server can send them onward; partial or re-encoded echoes
are outside exact masking. Use narrow credentials and read the
[security limits](docs/security.md#secrets-in-commands-and-mcp).
New grant controls await design; real providers, nodes, MCP and AI are
unverified.

#### Settings

Settings opens on **General** in a wide screen, not a modal. Close returns to
the chat you were in. On a phone you see the grouped page list first;
"Back to settings" returns to it. Use "Search settings" (Ctrl+F or ⌘F)
to jump to a setting by name. The owner confirmed this design; unspecified
details remain proposed in [ADR 0384](docs/adr/0384-settings-as-a-wide-screen.md).

- **General** has Appearance, chat organization, Privacy and Helper model.
  Appearance has the theme and the **Language** of this browser or app:
  System, English or 한국어. Automatic topic folders for new chats start on;
  they leave chats you moved yourself alone. This is separate from Organize.
- **Notifications** has device opt-in, a test notification, permission help
  and alert choices.
  Security-key-read alerts start off, never include the key value, and do not
  affect access records or other alerts when disabled.
- **Shortcuts** lists the [keyboard shortcuts](#keyboard-shortcuts) and changes
  them, with a visible Reset beside changed bindings and a changed-only filter.
- **Skill management** lists skills for one bot, chosen bots and all bots.
- **AI Accounts** is where you sign in to your AI providers.
- **Integrations** has MCP servers, Apps, and App provider on one page.
- **[Vault](#vault-and-secure-forms)** has items, providers,
  lock controls and recent activity. Edits take effect when you save them.
- **[Schedules](#schedules)** lists everything your bots do at a set time.
- **Bot settings** lists your bots, with a search. Choose one to open its
  settings; "All bots" leads back to the list.
- **Connections** includes Nodes, Devices, Channels and Server where available.
- **Administration** has [Members](#local-accounts) and
  [Federation](#hosting-a-shared-room) for the owner and admins only.
- **Chats** has Archived chats and [Hidden chats](#hidden-chats). Archived chats
  offers kind, bot and date filters, with details and Restore. Search matches
  titles, bots and folders unless you turn on message search; then a short
  snippet shows the newest matching message. Press a
  chat to read it, and choose **Restore chat** there to write in it again.
  Closed shared chats offer read-only history only.

Choose a bot under **Bots** to open its four tabs:

- **General:** "Model order", "How often it asks back", "Remembered
  answers", and "Automatic learning".
- **Access:** when the bot asks before it acts ("Approval mode"), and
  "Manage Croffle".
- **Channels:** what the bot may do on a Discord or Slack connection
  ([details](docs/channels.md#per-bot-tool-permissions)).
- **Apps:** "Connected accounts", "Connected apps", and "App inbox".

**Delete a bot:** In Settings → Bots → the bot → **General**, choose
**Delete bot** and confirm the name shown. There is **no undo**. This
removes every private chat containing that bot, including archived chats
and entire private groups, even if another bot led them. Other bots,
unrelated chats, your USER profile and skills shared with all bots stay. Sharing
ends and affected
chats with friends close, keeping their history. This is
[not data erasure](docs/security.md#deleting-a-bot).

Stop or finish pending work and resolve approvals first. For each channel
still assigned to the bot, even a disabled one,
[change the answering bot](docs/channels.md#change-the-answering-bot)
or remove the connection. Deletion cancels affected schedules and open
handoffs and revokes connected app access.

MCP servers are short rows with their address, bots, and status. Choose one
to open its bots, its sign-in and ["Edit"](#edit-an-mcp-server) in a window
over the list; "More actions" (⋯) at the top removes it. "Close" or Back
returns to the list. On a phone,
or in any window narrower than 48rem (usually 768 pixels), it opens in a
sheet from the bottom, which a swipe down closes too. App accounts work the
same way there, with their label and "Disconnect"; in a wider window they
open in the list itself.

The Nodes list shows each computer's state and which bots use it, and so does
Devices below the devices. Choose "Add node" at the end of the list to connect
another computer. Choose a node, or "Review" while it waits for approval, to
open its page: its name, what bots may do, which bots, its computer, and the
buttons that withdraw its permissions or revoke it, which ask for a second
press. Changes there count only once you press "Save" or "Approve node". In the
desktop app, edit permissions and bots of its own node under
[This computer](#share-this-computer-from-the-desktop-app).

When a newer version of a node is available, **Update** shows in the list and on
its page; see [Background service](#background-service) for what it does and
needs. If a bot is using the node, the first press says so, and the second one
stops what runs. A node you started by hand shows a command to copy instead. Only
owners and admins see this.

Outside those pages and Vault, a switch, a choice, or a new order is stored
at once, a text field when you press Enter or leave it, and a failed save
says so with a button to retry. Removing an account or revoking a device
still asks first.

#### Schedules

Settings → **Schedules** shows what your bots do at a set time, from all
chats, soonest first. Choose a bot at the top to see only its schedules. "Chat
details" of a group lists the schedules of that chat, and "Schedules" in a
bot's profile opens the page for that bot.

To make one, choose **New schedule**: write what the bot should do, choose when,
and whether it runs in an existing chat or in a new chat each time. The bot is
above the text. Times are in your time zone unless you press it and choose
another. For anything else, such as every 30 minutes, the last day of the month
or a reminder, ask the bot in a chat. It then shows up here too.

Choose a schedule to see all of it and its last 20 runs. Each run opens the
chat at its first message.

- **Run now** runs it once more. Its next time stays the same.
- **Pause** keeps it without running it. "Resume" goes on with the next time
  from then on; what it missed is skipped.
- **Edit** changes the text, the time and where it runs. The bot and the chat it
  belongs to stay. Saving is your approval of the new version, given by the
  device you use: the schedule ends when you revoke that device.
- **Delete** is under "More actions" (⋯) and cannot be undone. The chats of
  earlier runs stay.

A one-time schedule leaves the list once it has run. A chat can have 64
schedules.

A schedule made in Discord or Slack is listed too, with the name of the
connection, but its conversation doesn't open in the app. **Its results are not
posted to Discord or Slack by themselves**; ask the bot to
[post them](docs/channels.md#bots-that-write-first) as part of the prompt. Every device you paired can
see and change all schedules. This is proposed
([ADR 0330](docs/adr/0330-a-page-to-manage-schedules.md)) and has not been tried
with a real AI CLI.

#### Right-click menus

Right-click anywhere, or press Shift+F10 or the context-menu key, for a menu
that fits the place (proposed
[ADR 0355](docs/adr/0355-a-menu-on-every-right-click-and-shortcuts-to-change.md)):
a chat, a folder, a bot, a message, selected text, a link, a picture, a file, a
code block or table, or a text field. An empty place has none
([ADR 0428](docs/adr/0428-chat-list-by-touch-and-a-menu-for-each-place.md), proposed). On a touch screen, touch and hold a chat, a folder, a message, a
link or a picture.

- "Paste" needs the browser's permission to read the clipboard. Without it, as
  over plain HTTP and in most app windows, a note names the keys to press.
- Passwords and other secret fields offer no "Copy" or "Cut".
- In a browser, Shift+right-click shows the browser's own menu, for example
  for its spell check. The apps never show theirs.
- While you control a bot's computer or browser, the right click goes there.
- The app window cannot save pictures; use a browser for that.

#### Usage

Settings → **Usage** shows how many tokens your bots used today, in the last 7
or 30 days, or since the engine began to record it: new input, writes to and reads
from the provider's cache, output, and the number of runs, with bars by day and
tables by bot, model and kind. Everything croffle runs counts, also chat titles,
reviews, and the summaries the AI makes when a chat gets long. A deleted bot keeps
its name here. The page updates while it is open.

**The cost is an estimate**, at the providers' list prices on the date shown. It is
not what you are charged: a subscription has no price per token, and fees such as
those for web searches and generated images are not included. A model without a
known price is named and left out. "Unknown" means that the AI CLI reported no
number, not that it used nothing.

This is proposed ([ADR 0357](docs/adr/0357-a-usage-page.md)), and the numbers have
not been compared with a real account.

#### Keyboard shortcuts

**Settings → Shortcuts** lists them and changes them for this browser or app:
press the keys you want, clear them, or use the visible **Reset** beside a
changed binding. Search or show only changed bindings, or reset all at once.
The usual keys are:

| Action | Mac | Other systems |
|---|---|---|
| [Quick chat](#desktop-quick-chat), global | ⌥⇧Space (Mac app only) | Ctrl+Alt+Space (Windows app only) |
| New chat | ⌘N or ⇧⌘O | Ctrl+N or Ctrl+Shift+O |
| Next or previous bot, in the message of a new chat | Tab or ⇧Tab | Tab or Shift+Tab |
| Move a list item in or out, in a message | Tab or ⇧Tab | Tab or Shift+Tab |
| Search chats and messages | ⌘K | Ctrl+K |
| Open or close Inbox | ⇧⌘A | Ctrl+Shift+A |
| Open Settings | ⌘, | Ctrl+, |
| Search settings, inside Settings | ⌘F or Ctrl+F | Ctrl+F or ⌘F |
| Show the shortcuts | ⌘/ | Ctrl+/ |
| Make the desktop app larger, smaller, or 100% again | ⌘+, ⌘-, or ⌘0 | Ctrl++, Ctrl+-, or Ctrl+0 |
| Previous or next chat in the list | ⌥↑ or ⌥↓ | Alt+↑ or Alt+↓ |
| Next unread chat | ⌥⇧↓ | Alt+Shift+↓ |
| First to ninth chat in the list | ⌃1 to ⌃9 | Alt+1 to Alt+9 |
| Pin or unpin the open chat | ⇧⌘L | Ctrl+Shift+L |
| Archive the open chat | ⇧⌘H | Ctrl+Shift+H |
| Compact chat list on or off | ⇧⌘S | Ctrl+Shift+S |
| Stop the reply, or all replies in a group chat | ⌘. or Esc | Ctrl+. or Esc |
| Choose a model | ⇧⌘M | Ctrl+Shift+M |
| Show or hide the screen | ⇧⌘D | Ctrl+Shift+D |
| Copy the last reply | ⇧⌘C | Ctrl+Shift+C |
| Bold | ⌘B | Ctrl+B |
| Italic | ⌘I | Ctrl+I |
| Strikethrough | ⇧⌘X | Ctrl+Shift+X |
| Inline code | ⇧⌘E | Ctrl+Shift+E |
| Quote | ⇧⌘9 | Ctrl+Shift+9 |

These always stay the same: Esc stops the reply, Tab or Shift+Tab chooses the
next or previous bot in the message of a new chat, and Backspace (Delete, ⌫)
goes to the message field. The keys that zoom the desktop app do not change
either.

You need not remember them: hover or focus "Settings", "New chat", or a
formatting tool to see its shortcut. The empty "Search chats" and
"Search settings" fields show theirs inside, on wide screens "Search chats"
only while you point at it, and neither on a touch screen.

The following rules are for shortcuts in the open page, not the desktop
app's global Quick chat shortcut.

- All but the formatting ones and the search in Settings also work while you
  type a message or search chats, and a draft is kept. They do nothing while a
  dialog, a menu, or Settings is open, or while you type in another field, or
  when their action is not possible.
- The five formatting shortcuts work only in the message field.
- Alt+↑ or Alt+↓ (⌥ on a Mac) moves a chat in the list instead while its row has
  the keyboard focus. After you click a chat, the message field has it.
- A combination does one thing. If another action has it, Settings says which
  and moves it only if you choose "Replace". It refuses keys that write or
  edit text and those your browser or system keeps, and warns about keys that
  your browser also uses.
- The changes stay on this device. An older app forgets them when you close it.
- On a phone the page is there only once you used a keyboard.
- The page starts with the keys of the message field, such as Enter and
  Shift + Enter. Those cannot be changed.
- Tab changes the bot only in a new private chat to a single bot, and only
  if you have others. In a list it moves the item instead, in every chat. To
  leave the message field by keyboard there, press Esc and then Tab (proposed
  [ADR 0298](docs/adr/0298-tab-changes-the-bot-of-a-new-chat.md) and
  [ADR 0354](docs/adr/0354-markdown-while-you-write.md)).
- Esc stops the reply in the open chat from the message field, from the
  messages, or with nothing focused. If suggestions, a menu, or a dialog is
  open, it closes that first. With no reply to stop, Esc in the message field
  lets go of the message you are answering.
- Backspace goes to the message field of the open chat when you are not in
  a field. It deletes nothing by that press, and never goes back a page.
- While an input method is composing text, such as Korean or Japanese,
  no shortcut acts; finish the text first.
- While you control a bot's computer or browser, the keys go there. Press
  Shift+Esc to end control first.
- The zoom keys work everywhere in the Mac, Windows and Linux apps, also in
  Settings, dialogs and fields, between 50 and 200%. The app keeps the size
  after a restart and for every server; its server setup screen and quick chat
  stay at 100%. In the [live view](#browser-for-bots) of a
  browser you control they zoom that page instead. In a web browser, the
  browser zooms. Needs a current app and engine (proposed
  [ADR 0392](docs/adr/0392-zoom-the-desktop-app.md)); not tried on a real Mac
  or Windows.
- In a browser, ⌘N or Ctrl+N may open a new browser window instead; use
  ⇧⌘O or Ctrl+Shift+O there.
- Your browser or system may keep other combinations for itself too; choose
  others in Settings, or use the button.

#### Page addresses

The browser tab shows the current page or chat title followed by
“— Croffle”. Chat titles may also appear in your browser history.

The address bar names the chat or Settings page you are on, so you can
copy it, bookmark it, reload it, or open it in a new window and land on
the same page. The browser's Back and Forward buttons move between the
pages you opened. Desktop Settings temporarily replaces the address; its links
stay copyable. The desktop bot profile and Inbox's hidden-channel approval or
question dialog (at every width) keep the address unchanged. None adds a history
stop. Closing the profile returns to the layer beneath it; closing an Inbox
dialog returns to Inbox. Back or Forward dismisses all temporary layers and
moves between the pages beneath them.
Each address starts with your engine's own, for example
`http://localhost:8080`:

| Address | Opens |
|---|---|
| `/` | croffle, which picks the page to show. |
| `/chats/16` | That chat; the number stays the same when you rename or move it. |
| `/chats/16/messages/2048` | That chat, at one message. |
| `/chats/16/screen/3` | That chat with the screen of node number 3, view-only. |
| `/chats/16/browser/default` | That chat with its bot's default browser, view-only; a node's number in place of `default` means the browser on that node. |
| `/chats/16/browser/default/bots/9` | The same in a group chat, for bot number 9 instead of the lead. |
| `/chats/new` | A new, empty chat. |
| `/chats/new-bot` | New bot setup, without any draft details or import. |
| `/chats/inbox` | Your [Inbox](#inbox). |
| `/chats/people` | Friends and your local profile. |
| `/chats/people/join` | Join a room with a legacy invitation. |
| `/settings/federation` | Settings → Administration → Federation (owner and admins only). |
| `/settings/members` | Settings → Administration → Members (owner and admins only). |
| `/settings/links` | Settings → Connections → Issued links: the pairing and invitation links that still work. |
| `/chats/shared/<ROOM_ID>` | A shared conversation you belong to, not an invitation. |
| `/chats/new?bots=7,3` | A new chat with bots 7 and 3 chosen, 1 to 64 of them, each once; the first is the lead. |
| `/chats` | The chat list, on a phone. |
| `/settings/general` | General, the first Settings page. |
| `/settings/usage` | [Usage](#usage) of the AI by day, bot, model and kind. |
| `/settings/vault` | [Vault](#vault-and-secure-forms) for this workspace. |
| `/settings/schedules` | [Schedules](#schedules) of all bots; `/settings/schedules/bots/2` shows only those of bot number 2. |
| `/settings/schedules/7` | Schedule number 7; `/settings/schedules/7/edit` opens its form and `/settings/schedules/new` an empty one. |
| `/settings/skills` | Skill management for one bot, chosen bots and all bots; `/settings/skills/7` opens skill number 7 and `/settings/skills/new` an empty form. |
| `/settings/notifications` | Device notification settings. |
| `/settings/notifications/items/reply-finished` | Reply notification choices; use `security-key-read` for security-key-read alerts. |
| `/settings/bot-settings/2` | Bot number 2 under Bots, on its General tab. |
| `/settings/bot-settings/2/approvals` | One part of that page, on its tab: `model-order`, `asking`, `answers` (every remembered answer), or `learning` (General), `approvals` or `permissions` (Access), `channels` (Channels), `connected-apps` or `app-inbox` (Apps). |
| `/settings/general/items/reports` | Search opens and marks the setting without putting your search text in the address. Other General items are `theme`, `language`, `auto-topic` and `helper-model`. The older `reply-finished` link still opens its setting under Notifications. |
| `/settings/integrations/items/mcp` | MCP servers under Integrations. Use `integrations` for Apps or `app-provider` for App provider in place of `mcp`. |
| `/settings/nodes/3` | The page of node number 3; `/settings/devices/3` opens it over Devices. |
| `/settings/nodes/3/scopes` | Opens the access form under "This computer" for the desktop app's own node. For other nodes, opens the page of the node. Opening the link neither approves nor starts the node. |
| `/settings/channels/<ID>/access` | One channel connection, on its Access tab. |
| `/settings/mcp/new` | The empty form for adding an MCP server. |
| `/settings` | The list of Settings pages, on a phone. |

Earlier links to individual pages and settings still open the corresponding
section, including `/settings/general/items/reply-finished` and `/settings/mcp`.

On wide screens, Settings is a wide, non-modal screen that replaces the chat
workspace; closing returns to that same chat without removing Forward entries.
Its address is temporarily replaced and remains copyable; direct links still
open Settings. On a phone, Settings is a separate tab: its list, like Friends,
Chats and Inbox, has no in-app back swipe. Settings details still return to
the list. A Settings link names only the setting or page, not the chat you
came from (proposed
[ADR 0378](docs/adr/0378-scroll-and-navigation-without-surprises.md) and
owner-confirmed [ADR 0384](docs/adr/0384-settings-as-a-wide-screen.md) design).

When you open one channel, node, device, AI account, MCP server, or
connected Integrations account in Settings, the address names it and the
tab or panel you are on. Copy it from the address bar rather than typing
it: many of these IDs are long. If the entry has been removed, you see
the page's list instead. A question such as "Remove?" is never part of an
address, and opening one does not save, remove, or sign in to anything.

An address with `screen` or `browser` opens the same view as "Open":
pinned, and you only watch until you make it large and press "Take over" or
"Take control" yourself. The address names a view only while it is pinned:
unpin or stop it and the address is the chat's again. A view that opens by
itself with the bot's work does not change the address unless you pin it. After a
reload or Back you see what the browser shows now, not the page it was on
before: the address never names a site or tab, and cannot send a browser
anywhere. The address of a new private bot chat names only the bots
chosen under "To"; nothing is sent or created until the first message.
For a conversation with friends, **Message** or
[**Start new chat**](#chat-and-share-bots-with-friends) opens the room itself.

Only the address of a new chat may have a part after a `?`: the numbers of
its bots, as in `/chats/new?bots=7,3`, and never the text you are writing.
croffle removes anything else added after a `?`, on every page. If the list
of bots is not valid or is given twice, it is removed too, and you get the
plain `/chats/new`.

An address gives no access by itself. Open a private chat link with the
same account at the same engine address. Another account may have a
different chat with that number. The address never holds a message, a
draft, or anything you typed in a form, so text you have not sent or
saved stays in the window where you
typed it. A link to an archived chat does not open it: restore the chat
first in Settings → Archived chats.

**Link to a message.** Right-click a message, yours or a bot's, and
choose "Copy link". On a touch screen, touch and hold the message
instead (not checked on a real phone).
With the keyboard, focus the message and press Shift+F10 or the
context-menu key. When a reply is split into several messages, each one
has its own link.

Opening the link shows the chat at that message and marks it for a
moment. An older message is loaded from the chat's history first. If it
cannot be loaded you can retry, and if it is not found croffle says so.
"Jump to latest" returns to the end of the chat and leaves a phone's keyboard
open.

If the chat is archived or inside an archived folder, the notice tells
you which to restore. Choose **Archived chats**, restore the chat or
folder, then open the link again. If croffle can't identify the chat,
it shows **Message unavailable** without guessing why. The link never
restores anything or opens a different chat instead.

Like every address here, the link works only in a browser paired with the
same account at the same address: one copied from `http://localhost:8080`
opens only on that computer. It holds the chat's and the message's
numbers, not the text.

Over plain HTTP on a LAN address, browsers may refuse to copy. croffle
then shows the link selected, so you can copy it yourself.

Validate the Compose file without starting it:
`docker compose --env-file .env.example -f deploy/compose.yaml config --quiet`.
`docker compose config` and `docker inspect` print the secrets from `.env`;
do not share their output.

### Native app shell (largely unverified)

`native/` (`croffle-native`) is a Tauri v2 window for one engine at a time
that keeps the device key itself, never in web storage: on a Mac in a
[private file](#credentials-and-settings-on-this-computer), elsewhere in the
OS credential store. On iPhone, Mac, and [Windows](#windows-x64) you scan or paste the engine's pairing link
into the app; see [Choose the server](#choose-the-server-iphone-and-mac). The runs below
are of builds from before that. A release build ran on Linux under Xvfb, where
it paired and stayed paired across a restart with a throwaway Secret
Service. On one real Mac an early ad-hoc signed arm64 bundle showed an empty
page; a later build loaded the engine's page over the LAN, and a separate
diagnostic build showed the pairing screen. Pairing and
dragging the window by hand are not verified there. On one real iPhone a
build signed with an Apple Development certificate was installed, and a
user's screenshot shows its "New chat" screen with the iOS keyboard open;
pairing and the Keychain are not verified there. Real Windows and Android
use is unverified.

**Before building for macOS, iOS or Windows**, including with Cargo
directly, put Node.js 24 on `PATH` and run `pnpm install --frozen-lockfile`
from the repository root with dev dependencies. The build bundles the QR
scanner for server setup automatically. No separate web build is needed
for that screen.

`cargo build --workspace --release` compiles it into
`target/release/croffle-native`; to run it on a desktop against an engine
that serves the app:

```sh
CROFFLE_ENGINE_ORIGIN=http://127.0.0.1:8080 cargo run -p croffle-native
```

`CROFFLE_ENGINE_ORIGIN` is a bare `http(s)://host[:port]`; plain `http` only
for `localhost` and loopback, private, link-local, or unique-local
addresses. An invalid value stops the shell.

| Platform | Value at build time | Value at run time |
|---|---|---|
| Linux | The engine to open; without one `http://127.0.0.1:8080`. | The engine for this start. |
| [Android](#android) | Required: the HTTPS engine to open. | None. |
| macOS, Windows | Only fills in the address field on first use. | The engine for this start; the saved server stays saved. |
| iOS | Only fills in the address field on first use. | None. |

The shell is a device of its own. On iPhone, Mac, and Windows, pair it by pasting
the whole device link into ["Server address"](#choose-the-server-iphone-and-mac);
on Android and Linux, choose **Paste a link** and enter the link or its
token. For first owner setup or a member invitation, choose your
username and display name there to finish pairing. A node link is refused
and stays unused. Every address is paired separately.
On Linux it needs a running, unlocked Secret Service keyring (for example
GNOME Keyring or KWallet).
On Android the device key is encrypted using Android Keystore. If the store
cannot be read, the link stays unused. There is no plaintext or web storage
fallback.

In a wide Mac app window, the Back and Forward arrows stand beside the
close, minimize, and zoom buttons, above the chat list. Drag that strip or
an empty part of the row above the chat to move the window, or double-click
it to zoom. macOS handles resizing from the edges and full screen. This
layout has not been tried in a real Mac window.

**Build the desktop app.** For [Windows x64](#windows-x64) see below. On a Mac
use Node 24, Rust from rustup, the Tauri CLI 2, and Apple's developer tools
with a macOS 14 SDK:

```sh
cd native
cargo tauri build --bundles app --config tauri.node.conf.json
```

`tauri.node.conf.json` builds `croffle` from the `croffle-node` package
and bundles it with its licence notices. The app's private copy is named
`croffle-node` to avoid a conflict with the app itself. The app starts
that copy with `croffle managed`, not a program from your `PATH`. On a Mac the
same option includes Cua Driver for
[Computer Use](#ai-control-and-vision-with-cua-driver), with its licence
notices. The first build downloads the pinned release from GitHub and keeps it
in Cargo's target directory. To build without that download, set
`CROFFLE_CUA_DRIVER_ARCHIVE` to your own copy of the official archive.
Every build checks the SHA-256 and stops if it differs.
The driver keeps Cua's own signature: don't sign it again,
or croffle refuses it on a Mac. Without
that option, or with `cargo build` alone, the app has no node inside and cannot
[share the computer](#share-this-computer-from-the-desktop-app). Cargo may
download crates. The build stops if the notices cannot be made, for example
with Homebrew's Rust. Without a signing identity the Mac app and its node are
signed ad hoc only. Nothing is notarized or published, so macOS and Windows may warn about
the app or block it. An earlier Mac build, whose node had Files only, predates
the current
[node settings and defaults](#share-this-computer-from-the-desktop-app). The
current version has not been verified on real macOS or Windows.

**Sign every Mac build before installing it over an earlier one.** An ad hoc
signature fits only that exact build. After an update macOS then refuses
Screen Recording, Accessibility and the other permissions although System
Settings still shows them on. With an Apple Development certificate in the
Mac's login keychain, run from `native/`:

```sh
bash macos/install-local.sh ../target/release/bundle/macos/Croffle.app
```

It signs the build, quits a running Croffle and installs into
`/Applications`. `macos/sign-local.sh` only signs.
This also works over SSH while you are logged in at that Mac: signing then
runs in Terminal there, and macOS may ask to let `codesign` use the key.
Always sign with the same Apple team. When you switch from an ad hoc build,
remove Croffle from both lists in System Settings → Privacy & Security once
and allow it again. On one real Mac both permissions then stayed on
across an update. This is for your own Macs, not for distribution.

To run the desktop app from a checkout with a node beside it:

```sh
cargo build -p croffle-node -p croffle-native
cp target/debug/croffle target/debug/croffle-node
CROFFLE_ENGINE_ORIGIN=http://127.0.0.1:8080 target/debug/croffle-native
```

This has no Cua Driver inside. For Computer Use on a Mac see
[Builds without Cua Driver](#mac-app-without-cua-driver), on Windows set
`CROFFLE_CUA_DRIVER` to your own.

**Menu bar and tray (Mac and Windows).** The app has an icon in the Mac's menu
bar or in the Windows notification area. Closing the window hides the app and
ends any screen or browser view open in it; notifications go on. The first
time, a separate Croffle window explains where to find the app. "Open
Croffle" in the icon's menu brings the window back, "Quit Croffle" ends the
app. If the system gives it no icon, closing
the window quits. Between the two is the state of the
[node on this computer](#share-this-computer-from-the-desktop-app), such as
"Node: Running"; choosing it opens Settings → Connections → Nodes. Proposed
([ADR 0138](docs/adr/0138-desktop-menu-and-linked-node.md)); the current
version has not been verified on real macOS or Windows.

iOS (macOS with Xcode, Node.js 24 and Tauri CLI 2.13.1):

```sh
cd native
cargo tauri ios init
cargo tauri ios build
```

On iOS and Android, `cargo tauri` prepares the app icons before `build`
and `dev`. If building directly in Xcode or Android Studio, run
`node scripts/stage-mobile-icons.mjs ios` or
`node scripts/stage-mobile-icons.mjs android` from `native/` after project
setup and whenever `native/icons/mobile.png` changes.

To suggest an address on first use, set `CROFFLE_ENGINE_ORIGIN` for the
macOS build. `cargo tauri ios build` does not pass it from the shell on to
the Rust build, so give it to Cargo after `--`:
`cargo tauri ios build -- --config 'env.CROFFLE_ENGINE_ORIGIN="http://<ENGINE_HOST>:8080"'`.

The iOS app's bundle identifier is `app.croffle.client`, set in
`native/tauri.ios.conf.json`. The [Mac push build](#notifications-optional)
and [Android app](#android) use the same identifier. Android sets its
application ID in `native/tauri.android.conf.json`. Other desktop builds
keep `dev.croffle.client` from `native/tauri.conf.json`.

On iOS the window takes the size of the device's screen; the shell sets
an initial and a minimum window size only on desktop.

Also on iOS, the shell drops the bar with arrows and a check mark above
the keyboard: tap an empty area or swipe up or down to close the keyboard.
It closes as soon as you start to scroll a chat or list, but not while you
scroll a long draft or its suggestions. The
area around the page, the status bar, and the keyboard follow the app's
light or dark theme. The page as a whole neither bounces nor, unless you
zoom in, scrolls, while lists in it do. A long press on a
chat or folder opens its menu, and a finger that moves on drags it instead; the
menu button of the chat list opens its menu on a tap or a long press. The iPhone app asks
for selection feedback on each bottom tab tap. Other haptics mark a
message you send, a chat or folder picked up, a menu opened by touch,
and the first pairing; the one for picking up is the firmest. The
Swift code for this is in `native/ios/` and needs iOS 15 or later. In the
iOS 26.5 simulator the bar was gone, a tap on an empty area and a swipe
down closed the keyboard, and the keyboard followed the theme both ways.
Closing it on a swipe up, or right when a chat scrolls, is newer and has not
been tried there or on an iPhone.
The simulator plays no haptics. On a real iPhone, an earlier, fainter
haptic for picking up a row could not be felt. Neither the firmer one nor
tab feedback has been tried on an iPhone yet. The screenshot above is of
an earlier build.

The Tauri CLI merges `native/Info.plist` into both the macOS and the iOS
app, and `native/Info.ios.plist`, which holds the iOS window (scene) setup
and allows motion above 60 Hz on iPhones that can show it, into the iOS app
as well. `native/Info.plist` allows plain HTTP to
IP addresses, `.local` names, and unqualified
names (`NSAllowsLocalNetworking`; since macOS 14 and iOS 17 the system
blocks plain HTTP to IP addresses without it) and gives the reason shown
when the system asks for the local network permission (iOS, and macOS 15
or later). If you refused that permission, allow Croffle under System
Settings → Privacy & Security → Local Network. Plain HTTP to other hosts
stays blocked. A program started with `cargo run` is not a bundle and does
not carry these settings. The file also names the app's languages, English
and Korean, for the system's menus and dialogs. The Korean reasons for
permissions are in `native/ko.lproj/`; on iPhone only
[`setup-push.rb`](native/ios/setup-push.rb) adds them. Anyone on that LAN
can read and change plain HTTP traffic. The generated `native/gen/` and
`native/.tauri/` stay untracked. See
[docs/security.md](docs/security.md#m4-app-and-device-keys).

#### Android

The app opens **one HTTPS engine fixed at build time**. Use a bare origin
the phone can reach with a trusted certificate. There is no server picker:
choose **Paste a link** and enter a device link from that engine. Changing
the engine requires a new build. Pairing does not require Firebase.

On Friends, Chats, Inbox and the Settings list, Android's system Back
backgrounds the app rather than returning to a chat behind the tab. Details and
overlays keep their existing Back behavior (proposed
[ADR 0378](docs/adr/0378-scroll-and-navigation-without-surprises.md)).
Not verified on a real Android device.

Use Android 7.0 (API 24) or later with an up-to-date Android System
WebView that supports document-start scripts. If prompted, update the
WebView before pairing. Set up the
[Tauri Android prerequisites](https://v2.tauri.app/start/prerequisites/#android)
including the SDK (API 37), NDK and Rust targets, Tauri CLI 2 (template 2.13.1),
and Node.js. From the repository root:

```sh
cd native
cargo tauri android init
node android/setup.mjs
export CROFFLE_ENGINE_ORIGIN=https://engine.example.com
cargo tauri android build
```

Run the setup script after each init, or rerun it on an existing project
to include camera support for pairing and the adaptive launcher and
notification icons. Edit sources in
`native/android/`, not the generated project in `native/gen/android/`.

**For push**, use a device with Google Play services. Register the Android
app `app.croffle.client` in Firebase. Put its client configuration at
`native/android/google-services.json` (ignored; never commit it). Do not
put service account credentials in the app or engine. The separate
[gateway needs FCM HTTP v1](docs/security.md#android-push) for that same
Firebase project. For regular Compose, set `CROFFLE_GATEWAY_URL` in the
engine's `.env` and restart the stack. For Dokploy or
[development](#development-with-pnpm-dev), use the gateway selected by
the template or `pnpm dev`. Rebuild from `native/` with the same gateway:

```sh
CROFFLE_ENGINE_ORIGIN=https://engine.example.com \
  CROFFLE_GATEWAY_URL=https://notify.example.com cargo tauri android build
```

Install a signed build and turn on [“Notify this device”](#notifications-optional).
Only enabling asks for notification permission on Android 13 or later.
If alerts don't arrive, check app and channel permissions, the Firebase
project and both gateway settings, then reopen Croffle to sync. Delivery
can be delayed or blocked by Android, especially after a force stop.
See [verification steps](docs/quality.md#android-pairing-and-push);
real Android pairing and delivery have not been verified.

<a id="sign-an-android-release"></a>
**For a release on Google Play**, sign the bundle with an upload key. Create
it once with the JDK's `keytool`, outside the repository, and back up the
file and its password:

```sh
keytool -genkeypair -v -keystore <KEYSTORE_PATH> -alias upload \
  -keyalg RSA -keysize 4096 -validity 10000
```

Then create `native/android/keystore.properties` (ignored; never commit it):

```properties
storeFile=<KEYSTORE_PATH>
storePassword=<STORE_PASSWORD>
keyAlias=upload
keyPassword=<KEY_PASSWORD>
```

A relative `storeFile` starts at `native/android/`; `~` does not work. By
default `keytool` uses one password for both the store and the key. Without
this file release builds stay unsigned; debug builds never need it. From
`native/`, run `node android/setup.mjs` again, set the same environment
variables as above, and build:

```sh
cargo tauri android build --aab
```

The bundle is
`native/gen/android/app/build/outputs/bundle/universalRelease/app-universal-release.aab`.
Upload it in the Play Console, for example to internal testing. New apps use
[Play App Signing](https://support.google.com/googleplay/android-developer/answer/9842756):
Google keeps the key that signs what phones install, and can reset a lost
upload key. Push needs
[no signing fingerprint in Firebase](https://firebase.google.com/docs/android/troubleshooting-faq).
The engine address is still fixed at build time, so **one Play build serves
one engine**.

#### Desktop quick chat

The owner approved quick chat for the Mac and Windows apps on 2026-12-31;
details are drafted in proposed
[ADR 0386](docs/adr/0386-quick-chat-from-a-desktop-shortcut.md).

With the paired app running, press **Option+Shift+Space** on Mac or
**Ctrl+Alt+Space** on Windows, even in another app. Choose bots and send a
question; follow-ups stay in the same small window. Changing recipients starts
a new chat. Only the conversation scrolls, not the message field. Pressing the
shortcut again focuses the existing window.

Change or clear **Quick chat** in **Settings → Shortcuts**. If the OS refuses
the keys, the app shows a message; a saved shortcut alone does not mean it works.
This global shortcut is not offered in a browser, on phones or on Linux.

**Open in app** brings the main window to the same chat, or selects the bots
of a new draft. It does not send again or transfer unsent text. With unsent
text the quick window hides and keeps it until reopened with the shortcut;
otherwise it closes. Closing the quick window or ending the app does not
save that text.

Quick chat is text-first: use **Open in app** for tool calls, approvals and
interactive questions. A turn awaiting an answer can look unfinished in the
quick window. Its message field has no attachment controls.

The approved design is not real-device verification. macOS/Windows compilation,
global shortcuts, conflicts, focus, window controls, input methods, display
scaling and two-window handoff have not been verified here on those systems.
See the [security contract](docs/security.md#desktop-quick-chat).

#### Links in the app

A link opens outside the app's window: on Mac, Windows and Linux in your
default browser, and on iPhone in a Safari view over the app. E-mail and phone
links open their app. For any other app, such as `slack://…`, Croffle shows
the address and asks first, every time. Choose **Open** only if you trust
where the link came from. Some schemes, such as `file:` or `smb:`, never open
and stay text in chats. On Android, links to other apps do not open yet. A
copied link to a chat or message opens in the app itself.

Update the app if links do nothing: older versions open none. This has not
been tried on a real device yet. What is refused and why is under
[Links out of the app](docs/security.md#links-out-of-the-app).

#### Native app updates

**Install a supporting build once.** Updating the engine changes the web
page, not an installed app. Older builds cannot offer these updates.
Browsers and Linux are unchanged.

- **iPhone and Android:** When you open an engine, the app checks whether
  it is older than the minimum for that phone. It checks again on return
  to the foreground if at least five minutes have passed since the check.
  You can decline. An older engine, a timeout or a bad response won't
  block the app. It tries to offer an update at most once in 24 hours
  across engines while running; restarting the process resets the limit.
- **iPhone:** Accept to open Croffle's App Store page.
- **Android:** Google Play asks before an Immediate update and resumes an
  interrupted update when you return. If Immediate is unavailable, you
  can open the Google Play listing instead.
- **Mac (direct distribution only):** For a first install, when a Mac
  release is available on [GitHub Releases](https://github.com/samsam-oo/croffle/releases),
  open its `.dmg`, drag Croffle to Applications and launch it from there.
  The `.app.tar.gz` is for the updater. Choose **Check for Updates…** in
  Croffle's menu in the menu bar. There is no automatic check. Choose
  **Install and Restart** to let Tauri verify and replace the app in
  place, or **Cancel**. Finish work on the bundled node first: restarting
  interrupts it.
- **[Windows x64](#windows-x64):** An NSIS install built for signed updates
  checks once at startup and on **Check for Updates…** in the tray.
  An offline or up-to-date startup is quiet. You can decline before
  downloading the installer. Finish work on the linked node before accepting:
  after verification the app stops it and starts the installer. MSI,
  unpackaged apps and builds without an update feed and key need a manual
  upgrade.

**Preparing a phone release.** Bump the app version, keeping it the same
on both platforms:

- **iPhone:** Set `version` in `native/tauri.ios.conf.json`. The iOS build
  ignores the version in `native/Cargo.toml`. Give every App Store Connect
  upload of the same version a higher `bundle.iOS.bundleVersion` in that
  file; it defaults to `version`. Bump before `cargo tauri ios init` and
  [`setup-push.rb`](native/ios/setup-push.rb), which copies the version
  into the notification extension. After a later bump regenerate the
  project or make sure the extension's version matches the app's.
  The script also adds the privacy manifest that Apple requires, so run it
  with `production` for every App Store build. Before uploading, check the
  IPA from `native/`; this must print a line:

  ```sh
  unzip -l gen/apple/build/arm64/*.ipa | grep 'Payload/[^/]*\.app/PrivacyInfo.xcprivacy'
  ```

  `native/Info.ios.plist` answers App Store Connect's encryption question:
  no document is needed. Before you offer the app in France, or add
  encryption that isn't a published standard, check
  [Apple's rules](https://developer.apple.com/help/app-store-connect/reference/export-compliance-documentation-for-encryption)
  again.

- **Android:** Set `version` in `native/tauri.android.conf.json`. The
  Android build ignores the version in `native/Cargo.toml`. After every Play
  upload raise `bundle.android.versionCode` in that file by one, whether or
  not `version` changes: Play accepts each number once, and never a lower one
  for an update. Build a [signed bundle](#sign-an-android-release) for the
  upload.

The check compares the installed Tauri package version as a semantic
version, not the store build number or the engine version.

- For iOS pass the numeric Apple ID from App Store Connect to the Rust
  build, not the bundle ID. From `native/`, replace `<NUMERIC_ID>` in
  `cargo tauri ios build -- --config 'env.CROFFLE_APP_STORE_ID="<NUMERIC_ID>"'`.
  Without a valid ID there's no iPhone update offer.
- For [Android](#android) rerun `node android/setup.mjs` from `native/`.
  Play In-App Updates needs an account that owns the app and an eligible
  release with the same application ID and signing key and a higher
  `versionCode`. No Firebase setup is needed for updates.

Make the update available to affected users **before** raising that
platform's minimum in `MOBILE_MINIMUMS` in
[engine/src/http.rs](engine/src/http.rs) for an engine release. Leave
the other platform unchanged. Public, uncached `GET /api/app-versions`
currently returns `{"ios":"0.0.0","android":"0.0.0"}`.

**Preparing a direct Mac release.** Use Tauri CLI 2.13.1. Generate a
Tauri signing key pair once with `cargo tauri signer generate -w <KEY_PATH>`
outside the repository. Before the desktop build above, set the feed and
public key in the build environment. For GitHub Releases:

```sh
export CROFFLE_UPDATER_ENDPOINT=https://github.com/samsam-oo/croffle/releases/latest/download/latest.json
export CROFFLE_UPDATER_PUBKEY="$(cat '<KEY_PATH>.pub')"
```

For a public fork replace `samsam-oo/croffle` here and below. Without
both settings updates are off. Keep the same bundle ID, feed and key
across upgrades; use separate feeds and keys for different app variants.

Bump `native/Cargo.toml` for each release. Finish Developer ID signing
(including [embedding push](#notifications-optional) if used), notarization
and stapling **before** packaging. Use the same final app for both files.
From `native/`, make the first-install disk image separately, using a
Developer ID Application identity and a Keychain profile for `notarytool`:

```sh
app=../target/release/bundle/macos/Croffle.app
(
  set -e
  stage=$(mktemp -d)
  trap 'rm -r "$stage"' EXIT
  ditto "$app" "$stage/Croffle.app"
  hdiutil create -srcfolder "$stage" -volname Croffle -format UDZO croffle.dmg
  codesign --timestamp --sign '<SIGNING_IDENTITY>' croffle.dmg
  xcrun notarytool submit croffle.dmg --keychain-profile '<PROFILE>' --wait
)
```

Only after Apple accepts the image:

```sh
xcrun stapler staple croffle.dmg
```

For the updater step only, supply `TAURI_SIGNING_PRIVATE_KEY_PATH` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` securely. With Node installed, run:

```sh
bash macos/package-update.sh "$app" samsam-oo/croffle
```

The script checks the app signature and stapled ticket and writes
`Croffle.app.tar.gz`, `Croffle.app.tar.gz.sig` and `latest.json` beside
the app. A universal app gives both `darwin-aarch64` and `darwin-x86_64`
the same archive; a single-architecture app covers only that architecture.
The feed includes the app version, signature contents and a fixed URL like
`https://github.com/samsam-oo/croffle/releases/download/v1.2.3/Croffle.app.tar.gz`.

Nothing is published by these steps. For a release, attach the DMG and
all three updater files to the matching `vX.Y.Z` tag before making it
the latest stable release. Every release marked latest needs those assets:
GitHub won't fall back to a previous feed.

**Other HTTPS hosts.** Omit the repository argument to produce only the
archive and signature. Serve a static Tauri JSON feed with `version` set
to the signed app version and, under `platforms`, each supported platform's
archive `url` and the **contents** of its `.sig` as `signature`. Use one
HTTPS origin without redirects. For either setup, serve HTTP 200, up to
128 KiB for the feed and 512 MiB per archive. See the
[security notes](docs/security.md#native-app-updates) and
[device checks](docs/quality.md#native-app-updates). Store delivery,
GitHub downloads and signed Mac replacement are unverified.

#### Windows x64

Use 64-bit Windows with the Microsoft Edge WebView2 Evergreen Runtime.
You need a reachable engine serving the web app. Neither installer sets
up an engine. Install either the [MSI or NSIS installer](#windows-installers),
then open **Croffle** from Start.

1. Copy a [pairing link](#choose-the-server-iphone-and-mac) from your
   engine. Choose **Paste link** or use Ctrl+V in **Server address**.
   The button accepts only a complete pairing link. Check the server
   before choosing **Connect**. Pasting alone does not connect.
2. The app keeps a separate key per server in Windows Credential Manager.
   On later launches it opens the saved server. To change it or recover
   from a [connection error](#choose-the-server-iphone-and-mac), use the
   server setup screen again.
3. If setup itself fails to load, choose **Try again**. If WebView2
   cannot start, use the separate recovery dialog to open
   [Microsoft's WebView2 page](https://developer.microsoft.com/microsoft-edge/webview2/).
   Install or repair the Evergreen Runtime, then restart croffle. You
   can also quit. The app does not install a runtime or restart on its own
   from this dialog.

The standard title bar keeps Windows controls and Snap. Setup follows
Windows, or the theme of the server you just left. In the app, **Settings → General → Appearance → System** follows
Windows changes as they happen. Each server starts on System unless
you already chose Light or Dark. The sidebar switch goes through Light,
Dark and System.

**Closing the window leaves Croffle running.** Use the tray icon to open
it or choose **Quit Croffle**. Turn on [live notifications and the unread
count](#notifications-optional) separately. For the bundled
[linked node](#share-this-computer-from-the-desktop-app), choose **Set up
node…** or **Review node…** to open Nodes in Settings. **Start node…**
still asks you to review the configured node locally. **Stop node** is
immediate, even offline.

**Start at login…** in the tray is off by default. Confirm only if you
want Croffle to start when you sign in to Windows. **A node left on can
start with it**, without asking again. **Turn off Start at login** removes
the startup entry, not the node's saved choice. To leave the node off
choose **Stop node**, not just **Quit Croffle**.

**Computer Use comes with the app.** Bots can see and control the screen
once Screen is allowed for the node. You don't install a driver or set
`CROFFLE_CUA_DRIVER` (proposed
[ADR 0280](docs/adr/0280-cua-driver-inside-the-desktop-app.md); not tried on
Windows). Windows doesn't ask first, and neither does croffle unless the
bot's "Computer use" is on Manual.

##### Windows installers

**Get an installer.** In GitHub Actions select
[windows-app](.github/workflows/windows-app.yml) → **Run workflow** on a
trusted branch. No server address or secret is needed. Download and extract
`croffle-app-windows-x64` from that run within 14 days. Compare the installer's
PowerShell `Get-FileHash` result with `SHA256SUMS` to check the download.
The hashes come from the same run: they do not authenticate the publisher.
Both workflow installers are unsigned; Windows may warn or block them.
The workflow does not publish a release. Its [install and pairing
check](docs/quality.md#windows-desktop) uses test servers, not a live
engine. Interactive use, signing and update delivery remain unverified.

**Or build locally.** Install Visual Studio Build Tools with **Desktop
development with C++** (MSVC x64 and Windows SDK), CMake, Node 24 and
Rust via rustup (MSVC host). From the repository root in PowerShell 7.3
or later, for unsigned installers:

```powershell
pnpm install --frozen-lockfile
cargo install tauri-cli --version 2.13.1 --locked
cargo test --locked -p croffle-native
cd native
pwsh -NoProfile -File windows/package.ps1
```

Find the installers under `target\x86_64-pc-windows-msvc\release\bundle`
at the repository root, in `msi` and `nsis`. `package.ps1` also downloads the
pinned Cua Driver from GitHub, checks its SHA-256 and signature and includes
it. `CROFFLE_CUA_DRIVER_ARCHIVE` works as on a Mac. Running
`cargo tauri build --config tauri.node.conf.json` yourself on Windows leaves
the driver out, and Arm builds have none.

For a development run without installing, from the repository root:

```powershell
cargo build -p croffle-node -p croffle-native
Copy-Item target/debug/croffle.exe target/debug/croffle-node.exe
.\target\debug\croffle-native.exe
```

Quit from the tray before starting another copy or trying a run-time
override.

##### Signing Windows installers and updates

Use a trusted Windows build machine, not the unsigned workflow. Put
the Windows SDK's x64 `signtool.exe` on `PATH`. Use a trusted code
signing certificate with its private key in `Cert:\CurrentUser\My`.
From `native/`, set a new stable version and the certificate's 40-hex
SHA-1 thumbprint. The thumbprint selects the certificate, not the
signature algorithm.

For [automatic update checks](#native-app-updates) on NSIS installs,
generate a dedicated Tauri signing key pair once outside the repository
as for Mac. Set the following **public** values before packaging, keeping
the feed and key stable across releases. Replace `OWNER/REPO` with your
public repository or use a dedicated HTTPS host ending in `/windows.json`.
Omit both settings for manual upgrades only.

```powershell
$env:CROFFLE_UPDATER_ENDPOINT = 'https://github.com/OWNER/REPO/releases/latest/download/windows.json'
$env:CROFFLE_UPDATER_PUBKEY = Get-Content -Raw '<KEY_PATH>.pub'
```

```powershell
$thumbprint = '<CERTIFICATE_THUMBPRINT>'
pwsh -NoProfile -File windows/package.ps1 -Version 1.2.3 -Thumbprint $thumbprint
```

This signs the app, bundled node and both installers with SHA-256
Authenticode and a DigiCert timestamp. The included `cua-driver.exe` keeps
the signature of Cua AI. To check an installer separately,
use the expected thumbprint from a trusted source:

```powershell
pwsh -NoProfile -File windows/sign.ps1 -VerifyOnly -Thumbprint $thumbprint -Path '<INSTALLER_PATH>'
```

**NSIS updater package only:** Keep the two public settings above.
Supply `TAURI_SIGNING_PRIVATE_KEY_PATH` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` securely for this step only,
never to the build or in source or logs. Use the final signed installer:

```powershell
$installer = '..\target\x86_64-pc-windows-msvc\release\bundle\nsis\Croffle_1.2.3_x64-setup.exe'
pwsh -NoProfile -File windows/package-update.ps1 -Thumbprint $thumbprint -Installer $installer
```

This checks Authenticode and writes the Tauri `.exe.sig` and
`windows.json` beside the installer. The feed includes the signature for
`windows-x86_64-nsis`. Nothing is uploaded. For a release, attach the
installer and feed to the matching `v1.2.3` release before marking it
latest. Keep the files for every supported platform on each latest
release. On a custom HTTPS host serve both files from the same directory
without redirects. Serve HTTP 200 and keep the feed within 128 KiB and
the installer within 512 MiB. See [trust boundaries](docs/security.md#native-app-updates)
and [update checks](docs/quality.md#native-app-updates).

<a id="choose-the-server-iphone-and-mac"></a>

#### Choose the server (iPhone, Mac, and Windows)

The first time you open the iPhone, Mac, or Windows app, scan or paste a pairing link. It chooses
your server and pairs the app; there is no separate step for a token. One build
works for any engine. Proposed
([ADR 0114](docs/adr/0114-choose-the-server-in-the-iphone-and-mac-app.md),
[ADR 0152](docs/adr/0152-pair-with-the-server-address.md),
[ADR 0179](docs/adr/0179-windows-app.md))
and not yet verified on real hardware.

1. For a [member invitation](#local-accounts), use the link you received.
   For an extra device, choose **Settings → Connections → Devices →
   Pair another device** on a signed-in device.
   Only for the original account, you can also create a pairing link on
   the engine's host for the address this device uses (`dc` as
   [above](#pairing-and-operator-commands)):

   ```sh
   dc exec engine croffle-engine pair device https://engine.example.com
   ```

   On a trusted LAN without HTTPS, use `http://<LAN_IP>:8080` instead.
2. For an extra device, choose **Scan QR code** and scan the code in
   [your profile](#local-accounts). Or paste the whole link, such as
   `https://engine.example.com/#pair=<PAIRING_TOKEN>`, into **Server address**.
   Don't open it in a browser if you mean to pair the app. It works once,
   within 5 minutes.
3. Check the address and choose **Connect**. The app checks that a croffle engine with its web app
   answers there and opens it. For first owner setup or a member invitation,
   choose your username and display name there to finish pairing. Don't
   paste the link again.

Treat the pairing link like a password until it is used, and paste only one
from your own engine. Once paired, the app remembers the address without the
token. If this app is already paired with that server, it asks before it
replaces the pairing.

**Already paired with a server?** Then its address alone is enough, for example
`https://engine.example.com`. Without `http://` or `https://` the app uses
HTTPS; a pairing link always needs one of them. Plain HTTP works only for `localhost`
and private or link-local IP addresses, and you have to type `http://`. If the
app is not paired there, it stays on this screen and asks for the full pairing
link. The same screen returns when the link is refused or the device was
disconnected or revoked. If the connection drops while the engine's
page is checking the link, choose **Try again** there or **Cancel**.

**Other apps and versions.** Browsers, Linux, and older Windows builds use the
engine's page. Choose **Paste a link** to show **Pairing link or token**.
An iPhone or Mac app without link support also uses that page: enter the
address alone in the app, then paste the link on the page.
With an older engine, a new app can still show that page
after a failed pairing; update the engine.

On later launches the app opens the saved server directly, without repeating
the connection check ([ADR 0124](docs/adr/0124-open-the-saved-server-directly.md),
proposed). On Mac and Windows a run-time `CROFFLE_ENGINE_ORIGIN` still checks
that address instead. If the page does not start within 12 seconds, the address
screen returns. Try again to check the connection, or correct the address.

**Change it later** in Settings → Connections → Server → "Change server…"
or in the warning bar at the top of the app after 10 seconds offline.
Paste the new server's pairing link, or enter
its address alone if the app is paired there. The app stays paired with the
earlier server, so you can go back without pairing again. A
[node running in the app](#share-this-computer-from-the-desktop-app) stops
first and does not start again by itself. If you no longer need it, revoke
this device there under Settings → Connections → Devices. The same engine
under another address counts as another server and is paired anew. The
server changes for this app only, and the AI cannot change it. "Back to …" on
the address screen returns to the saved server.

In the iPhone and Mac apps, a change ends the
[notifications](#notifications-optional) of the earlier server once
the app is paired with the new one. Turn them on again for the new server, also when you
go back.

| What you see | What to do |
|---|---|
| "That pairing link isn’t complete. Copy all of it." | Paste the whole link, including `http://` or `https://`. The token alone is not enough. |
| "Enter an address like https://engine.example.com." | Enter only scheme, host, and port, or paste the pairing link with nothing added. |
| "This device isn’t paired yet. Paste the full pairing link." | Create a pairing link for exactly this address and paste it. |
| "Pairing didn’t finish. The link may be used or expired." | Get a fresh [link for the right account](#local-accounts). A link works once, within 5 minutes, and one for a node does not work here. |
| "Use https://. Plain http:// needs localhost or a private IP." | Use `https://` for a domain name or a public IP address. |
| "No answer. …" | Check that the engine and its database run and that this device is on the same network. On iOS and macOS 15 or later, allow Croffle to use the local network when asked, or later in the system's privacy settings, and try again. HTTPS needs a certificate the device trusts. An HTTP proxy is not used. |
| "This address answered, but not as a Croffle server." | Check the port. The engine must also serve the web app (`CROFFLE_WEB_ROOT`). |
| "Croffle didn’t load. …" | The server may be unreachable or its web app did not start in time. Try again to check the connection. If the engine is older than this app, update it. |

After an update from a build with a fixed address, confirm the suggested
address or enter the old address. On Windows and iPhone an existing pairing
for that exact origin still applies: choose "Connect". A Mac has to be
[paired again](#credentials-and-settings-on-this-computer): replace the address
with a new pairing link.

#### Credentials and settings on this computer

Proposed
([ADR 0150](docs/adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md));
not yet verified on a real Mac or Windows computer.

**Mac: no Keychain.** The app keeps its device key, the key of the
[node on this computer](#share-this-computer-from-the-desktop-app), and its
notification registration in files that only your account can open, in
`~/Library/Application Support/dev.croffle.client/credentials`. It never opens
the Keychain and never asks for access to it.

> **The files are not encrypted.** Every program that runs under your account
> can read them and then act as this device. That includes a bot that may use
> Shell on this Mac. Backups such as Time Machine contain them too. If someone
> may have a copy, revoke the device.

**After updating a Mac app that still used the Keychain**, set it up again
once; nothing is taken over:

1. [Pair the app](#choose-the-server-iphone-and-mac) with a new pairing link.
2. If you use them, set up the node again and turn on the notifications again.
3. In Settings → Connections → Devices, revoke the Mac's earlier entry; its
   details show when it was paired. Its old key works until then. Revoking also
   removes its node and ends its notifications.

The app leaves its old Keychain entries where they are. Once the earlier device
is revoked, its keys in them no longer work.

If the app cannot use its files, for example because their permissions were
changed, it says so and does not store the key anywhere else.

**Settings that stay in the apps.** The theme, Compact Mode, the width of the
chat list, the language and changed shortcuts are kept when you close the app,
for each server separately. This needs a current app and a current engine. An
older iPhone or Linux app starts in the system's theme each time, and after its
update you choose once more. An app from before the language setting starts in
the system's language each time, and one from before the shortcuts with the
usual ones, except on Android. "Disconnect" keeps them.
On a computer the app also keeps how far you [zoomed](#keyboard-shortcuts) it,
once for all servers.
Nothing else of the page is stored, and no chat.

### Inbox

Choose **Inbox** on the bottom bar or the bell beside Friends on wide
screens to see what needs you, even with
[notifications](#notifications-optional) off. Each row shows who wrote, in
which chat, and how many messages are unread; for a one-to-one chat with a title,
the title comes first. **Unread only**, beside the
**Inbox** title, works with any of these views:

- **All** includes activity you've read. Optional Vault use notices cover
  [secure forms](#vault-and-secure-forms), including automatic use, desktop
  typing and actual reads. They are off by default for the workspace.
  Settings → Vault → Vault activity always keeps the bot, site and outcome.
- **Needs attention** shows everything still waiting, including bot
  questions, approvals and failures.
- **Replies** includes scheduled results, direct messages and mentions.
- **Requests** includes approvals, friend requests and [shared bot
  offers and private requests](#questions-and-private-requests).

On a phone, **Inbox** opens at once, like the other tabs. A chat's
notifications are in the menu under its title.

On a wide screen, Inbox slides over the chat list from the left. Choose an item to
open its chat beside it and write there right away; Inbox stays, so you can go
on to the next one. The arrow beside the title, the bell or the search shortcut
bring the chat list back as you left it. A reload and the browser's Back and
Forward keep what you see.

On a phone, open a conversation from Inbox and tap **Back** to return
to the same view with **Unread only** as you left it. If you're showing
only unread activity, what you just read may no longer appear.

Only **All** with **Unread only** off shows [Dream ideas](docs/documents.md#ideas).
Look below **Needs attention** and above recent activity. Ideas send no
alerts, add no badges and don't count as unread or pending.

Above **Pinned**, the chat list previews at most one decision a bot is
waiting for: an approval or an answer to a question.
Open the preview to review it. The newest unread request comes
first. If you've read them all, you'll see the newest still waiting.

The bell counts pending items, even if you've read them. When nothing
is pending, it counts unread Inbox items instead. A group of replies
counts once. The badge disappears at zero and shows **99+** for 99 or more.

Open an item to go to the conversation or review
the request. Right in Inbox you can answer a simple question or a friend
request and approve or deny an action. **Approve** and **Deny** show only
below the complete action, exactly as in its chat; a long one scrolls.
Changes to croffle itself, very long actions, ones that seem to hold a
password or key, and requests from Discord or Slack have to be opened. While
an item's chat is open beside Inbox, answer it there. **Mark all
read** applies to the whole Inbox, even when filtered. It doesn't answer
a question, grant permission or clear a failure. Choose **Mark resolved**
when you've handled a failure; that doesn't retry the work.

This needs a current engine. With an older one, rows show only a title, and
approvals have to be opened.

Inbox groups replies by conversation and shows the latest with a count.
Ordinary activity covers the last seven days. Pending items stay at the
top until handled or no longer actionable. Your devices share this list
and its read marks, including activity that arrived while you were away.
The Chats list and app icon count unread messages separately.

### Notifications (optional)

**Notifications start off on each device.** To get alerts, turn on
**Settings → Notifications → Notify this device** and allow
notifications if asked. Opening croffle or Settings does not ask, and
the AI cannot turn them on for you.

- **Important activity** starts on when you first opt in: questions,
  approvals, failures that need attention, mentions,
  friend requests and shared bot requests or offers. A value that a bot
  sent from [Vault or a secure form](#vault-and-secure-forms) never alerts.
  With workspace security notices on, its notice appears only in Inbox;
  actual reads can alert under Important activity.
- **Every new message from someone else in a friend or group chat** alerts,
  whatever you choose here, unless you mute that chat. Muting also silences
  mentions there.
- Turn on **Replies** for ordinary replies of bots, also in a private chat
  with a friend's bot, or **Scheduled replies** for scheduled results.
  Devices already opted in keep getting both on upgrade.
- For one chat, **Default** follows these rules, **Always** includes
  all eligible activity and **Muted** silences it. Neither turns on
  notifications or removes anything from Inbox.

**Workspace security notices** are a separate default-off, account-wide choice,
shown as the security-key-read alert in **Settings → Notifications**. Active
devices can also use `GET` or `POST /api/notifications/security` with
`{"enabled":bool}`. OFF hides only Vault use rows and their unread bell count,
never audit activity or requests, approvals
and failures. ON covers uses made while enabled, without alerting a backlog.
Turning it back on restores earlier opted-in rows within the usual retention,
with their read marks, but not their alerts. Neither this choice nor a
device's delivery policy grants a bot access to any value. See
[ADR 0382](docs/adr/0382-security-notifications.md).

While you're looking at a chat, its activity still appears in Inbox,
already read, without a banner or push on that device. Questions and
requests can still need attention. While Inbox itself has focus, it
updates quietly without marking everything read. Even **Always** respects
these rules. An alert already on its way can still arrive.

**Your phone stays quiet while you use a computer** that has notifications
on. Alerts you haven't confirmed there by clicking, scrolling or typing in
the chat or Inbox reach the phone once the computer has had no input for the
time under **Notify phone after**, 3 minutes by default and the same for all
your devices. In a browser only input in croffle counts; in the Mac and
Windows apps, input anywhere does.

**Bot reply and question alerts automatically include previews**, even
on devices where you hid them before upgrading. Names and message text
can appear on the **lock screen** and stay in notification history.
There is no separate preview
switch in croffle. To keep text off the lock screen, use your system's
notification settings or turn off **Notify this device** on that device.

A finished reply shows “Chat title · Bot”, or only the bot's name in a
one-to-one chat without a title. The engine's own words are in the
**Language** of the app on that device, English until the app has reported it.
“Scheduled” marks a scheduled reply, not the text of the prompt.
“Answer needed” shows a [question waiting for you](#questions-from-a-bot), or
that a bot wants to know which connected account to use.
“Approval needed” means that a bot waits for your
[approval](docs/security.md#approval-mode).
On a Mac and in an HTTP tab this label has its own line above the name;
elsewhere it follows the name, as in “Bot · Answer needed”.
The preview is the start of the bot's last message or of the first question,
in plain text without Markdown formatting, up to 120 Unicode characters. No
AI summarizes it. An image-only reply can show a caption or “Image”, not the
image.
No alerts for reminders themselves, stopped replies,
bot-to-bot work, or channel conversations, unless an approval waits there.

**An approval alert does not say what the bot wants to do.** Open it to see
the request and decide in croffle; you can neither approve nor deny it from
the alert (proposed
[ADR 0140](docs/adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)).
A request made from Discord or Slack opens “Channel approvals” in the app, not
the channel's messages. Update and rebuild the Mac and iPhone apps for this;
an older one calls the approvals of a chat “Answer needed” and does not lead
you to those from a channel.

**Click or tap an alert to open its chat.** Alerts for friends, shared
rooms and failures use a generic message and lead to Inbox instead.
Rebuild native apps for the Inbox destination. You still need the same
pairing and access to the engine. Older alerts can show generic text.
An alert without a destination can only bring you back to croffle.

On iPhone, Mac and Android the apps' own words around an alert (its buttons,
Android's notification categories) and their update questions follow the
language of the system, Korean or else English, not the **Language** setting.
After changing the system's language, restart the Mac app for new buttons.
The server setup screen and the desktop apps' own menus and dialogs also
follow the system's language, from the next time you open the app.

| Where you use croffle | What to expect |
|---|---|
| Mac app | A local macOS alert while the app is running and connected. With the Apple push setup below, you can also get alerts after quitting. |
| [Windows app](#windows-x64) | A local Windows notification while running and connected, including in the tray. No push after quitting or catch-up on reconnect. |
| iPhone app | Apple push. The gateway is required. While the app is open, a notice inside it, except for the chat you are looking at. |
| [Android app](#android) | Firebase Cloud Messaging (FCM) through the gateway. While the app is open, as on iPhone. |
| Browser over `https://` | Web Push, even with the tab closed if the browser and system support it. No croffle gateway needed. |
| Browser over `http://`, **including localhost** | Only a notice inside an open, connected tab. No system permission or alert, and no catch-up notices when you reconnect. |

**App icon badges.** With notifications on and badges allowed by the
system, the iPhone, Android, Mac and Windows apps use the total unread messages in
Chats, including group chats and shared rooms. Reading a chat reduces the
total. Turning off notifications, disconnecting or changing servers clears
it. On Android 8 or later the count needs a silent “Unread messages”
notification. Tapping it opens the app, not a chat. Dismissing it drops
the estimate until another reply arrives or the page updates the count.
Your launcher may show only a dot or no badge at all. Earlier Android
versions still receive alerts but have no unread badge.

On Windows the taskbar shows the live count up to 99+, not a background
estimate. Windows controls whether it appears. If alerts or the count
are missing, use the installed app with its Start shortcut, check
**Settings → System → Notifications** and taskbar badge settings in
Windows, and check **Notify this device** in croffle on this server.

On iPhone, Android and Mac while the app sleeps or is closed, only
authenticated reply alerts that reach the device can add to the estimate,
not questions or approvals.
When the page resumes, its own total replaces the estimate. A fresh page
starts at zero. These message counts do not sync between devices.

On iPhone and Mac, check **Badges** in system notification settings,
especially if you enabled alerts before upgrading. A Mac with local
alerts alone can show the live count. For a background estimate on
either platform you need the signed notification extension and encrypted
previews described below. Generic pushes do not count.

**Reply or answer from the alert** (proposed
[ADR 0139](docs/adr/0139-notification-quick-actions.md)):

| Alert | A reply | A simple question | Any other question |
|---|---|---|---|
| Mac app | Type a reply in the alert | Type the answer, or Yes / No; choices open the chat | Opens the chat |
| Notice in an open HTTP tab or phone app | Type a reply in the notice | Type the answer, Yes / No, or pick a choice | Opens the chat |
| Browser over `https://` | “Open chat” and “Dismiss”, if the browser supports buttons | Same | Same |
| Push on iPhone or Android, Windows app | Open the chat | Same | Same |

- **Simple** means a card with one question that the alert can show in full,
  with the card's title in front: a text, a yes or no, or a choice of 2 to 5
  options. Cards with several questions, explanations, a recommendation or
  a filled-in value, pictures or files are answered in the chat.
- **A reply is an ordinary message; an answer goes only to that question.**
  If the question is already closed, your answer is not sent as a message.
  Neither is ever an [approval](docs/security.md#approval-mode).
  Commands that start with `/` must be sent in the chat.
- **If sending fails,** croffle says so and does not try again by itself.
  On a Mac this shows **in the Croffle window, not as a new alert**, and the
  window does not come to the front. Check the chat before sending again.
- On a Mac, what you send while the app is disconnected waits until it is
  connected again; quitting the app discards it.
- Generic alerts have no reply field. macOS and your browser decide how an
  alert looks and where its buttons are. This needs no permission beyond
  notifications. Update the engine and the Mac app, and open the app once;
  older versions only open the chat.

**Check that alerts arrive** with **Send** next to **Test notification** in
**Settings → Notifications → This device** (proposed
[ADR 0393](docs/adr/0393-send-a-real-test-notification.md)). It goes only to
the device you press it on, whatever its alert choices, and opens Inbox. In
the iPhone and Android apps, go to the home screen right after you press it:
the engine waits 8 seconds so that you see the real push. If you stay, the app
shows the test itself. The result shows when you come back. The Mac and Windows
apps and an HTTP tab show the test themselves; it does not check Apple push
for a closed Mac app. If nothing was sent, the page says why. “Sent” means
that the push service took it, not that your device showed it. You can send
one push every 30 seconds.

**If you said no**, allow notifications for Croffle in Settings →
Notifications on iPhone, Settings → Apps → Croffle → Notifications on
Android, or System Settings → Notifications on Mac. In a
browser, allow notifications in the site's permissions and check that the
system allows alerts from the browser. Return to croffle and choose “Try
again”. If the browser lacks push support, granting permission alone won't
add it. Other native apps do not offer notifications.

**Browser setup.** Use the engine's HTTPS address with a certificate the
browser trusts. [Dokploy ingress](docs/security.md#dokploy-ingress) uses
Traefik directly, without Caddy or a proxy key. In the regular Compose
stack, a [public domain](#public-domain-with-https) has a certificate every
browser trusts. With the [local HTTPS override for `localhost`](#local-https), the
browser must trust Caddy's local CA. A replacement TLS proxy in that stack
must forward the scheme and client address with the engine's proxy key, as in
[the Caddy configuration](deploy/caddy/engine-proxy.caddyfile).

Pair at the HTTPS address even if already paired over HTTP. Allow site storage, service
workers and push. The engine creates its Web Push signing identity from its
[secret key](#the-engines-secret-key); no extra key or account is needed.
It must be able to reach the [supported push services](docs/security.md#web-push)
over HTTPS. A tab receiving chat updates does not silence Web Push.

**For Safari**, set a public operator contact in Dokploy's **Environment**
or the regular Compose stack's `.env`, then redeploy. For example:

```sh
CROFFLE_WEB_PUSH_SUBJECT=mailto:operator@example.com
```

A public HTTPS contact URL also works. The push service receives this
address; don't put a secret in it. Other browsers can use Web Push without
it. On iPhone or iPad, add the HTTPS site to the Home Screen and open it
there before turning notifications on.

**Mac local alerts.** Use the bundled `.app` (macOS 12 or later,
Swift 6 or later to build). An ad hoc signed bundle supports local previews
and clicks; an unbundled `cargo run` does not. If the signed app lacks
the push entitlement, or either the app or the engine has no gateway,
turning on notifications enables only local alerts. A local-only choice
stays that way even after push is set up. To also
get alerts after quitting, finish the Apple push setup below, then turn
“Notify this device” off and back on.

**Apple push setup.** The engine and app must use the same HTTPS
notification gateway. If both name different gateways, registration is
refused. Dokploy and the [development engine](#development-with-pnpm-dev)
default to `https://gw.croffle.app` when `CROFFLE_GATEWAY_URL` is unset.
An explicit empty value disables gateway sends. The gateway is a separate service, **not in
this repository**. It must have the publisher's Apple credentials for the
team and topic `app.croffle.client`, support `reply_finished` and
`answer_needed`, and use the [current token contract](docs/adr/0121-send-tokens-that-carry-the-phones-address.md).
It needs no user login.

**Upgrade the gateway first.** Its send route must also accept and forward
the optional [encrypted envelope](docs/adr/0130-notification-previews-and-opening-the-chat.md#decision)
to APNs with `mutable-content: 1`. An older gateway may reject those sends
altogether. Then update the engine, including its web client, and the apps.
Open each updated app to sync its registration. No preview key is configured
at the gateway.

If push is already set up, rebuild and install the signed app and extension
as below and reopen the app against the updated web client to sync the key.
Private IPs require no special build flag, gateway change or deployment
configuration.

**Prefer HTTPS for the engine.** With notifications enabled, signed iPhone
and Mac push builds share the preview key automatically over HTTPS, trusted
loopback (including `localhost`) and HTTP on any private IP address, on any
port. Use a private IPv4 address (RFC 1918) or a bracketed IPv6 unique-local
address, not a LAN name or link-local address. **Anyone on the HTTP path
can read the key and your chat or replace the page.** Encrypted push cannot
protect previews if the key leaks.

For regular Compose, put this in the engine's `.env` and restart the stack:

```sh
CROFFLE_GATEWAY_URL=https://notify.example.com
```

Use the real gateway origin, without a path. It is fixed into each push
build, unlike the engine address. Changing the gateway requires a new build.
For either platform use a paid Apple Developer team. For previews, sign
**two targets** with the same team and matching profiles, on iPhone also with
the same App ID prefix:

- `app.croffle.client` (host app): enable Push Notifications.
- `app.croffle.client.NotificationService` (Notification Service Extension):
  no push entitlement of its own. It decrypts the preview on the device.

The two share the preview key differently on each platform:

- **iPhone:** enable Keychain Sharing for both. Both profiles must allow the
  access group `$(AppIdentifierPrefix)app.croffle.client.notifications`.
- **Mac:** the script below signs both with the App Group
  `<TEAM_ID>.app.croffle.client.notifications`. You need not register it with
  Apple, and the profiles need neither App Groups nor Keychain Sharing. The app
  does not use the Keychain; signing takes your identity from the one of the
  Mac you build on.

Keep profiles and signing credentials outside the repository. Run these commands
from `native/` on a Mac with Xcode, replacing the example values:

- **iPhone:** install the `xcodeproj` gem for the Ruby you use. After each
  `cargo tauri ios init`, add the extension and entitlements before building.
  Use `development` for sandbox or `production` to match the app profile.

  ```sh
  export APPLE_DEVELOPMENT_TEAM='<TEAM_ID>'
  ruby ios/setup-push.rb development
  cargo tauri ios build -- \
    --config 'env.CROFFLE_GATEWAY_URL="https://notify.example.com"'
  ```

- **Mac:** build with the push configuration, then embed and sign the
  sandboxed extension and sign the app **before** notarization. The script
  takes the team, prefix and APNs environment from the supplied profiles.

  ```sh
  CROFFLE_GATEWAY_URL=https://notify.example.com \
    cargo tauri build --bundles app --config tauri.apns.conf.json \
    --config tauri.node.conf.json
  bash macos/embed-push.sh '<PATH_TO_CROFFLE.APP>' \
    '<APP.provisionprofile>' '<EXTENSION.provisionprofile>' '<SIGNING_IDENTITY>'
  ```

  Both `--config` options are needed: the second adds the
  [bundled node](#native-app-shell-largely-unverified). The script signs that
  node too, without the app's entitlements.

**If you see only generic Apple alerts**, check the system's lock-screen
settings, the engine address, gateway version, embedded extension and the
shared group: the Keychain group on iPhone, the App Group on a Mac. Without the
key, or if the extension is missing or can't decrypt in time, Apple can still
show the generic alert. Unlock an iPhone once after restarting it so the
extension can read its key.

If upgrading from the older gateway tokens, update gateway, engine and app
together. Open the updated app on each opted-in device to register again.
Gateway registrations expire after 90 days; opening the app after 30 days
renews them. A switch of [servers](#choose-the-server-iphone-and-mac) ends
the earlier server's notifications. `CROFFLE_OLLO_URL` is no longer used.

Delivery can be late or missing. The isolated Compose stack cannot send
either kind of push. Web Push encrypts previews for the browser; the engine
encrypts native push previews and chat destinations for the app, end to end
through the gateway and APNs or FCM. Push services learn when alerts are sent.
The gateway sees the kind of alert and the device's push token, but
does not keep the token in its database. See [privacy and limits](docs/security.md#notifications)
and proposed ADRs [0127](docs/adr/0127-notifications-on-mac-iphone-and-web.md),
[0130](docs/adr/0130-notification-previews-and-opening-the-chat.md),
[0131](docs/adr/0131-automatic-notification-previews.md) and
[0139](docs/adr/0139-notification-quick-actions.md).
Signing, extension behavior, taps and actions on real devices, and delivery through
a deployed gateway, APNs, FCM or browser push service are unverified.

### AI engines: Codex and Claude Code

Before starting the engine, Compose runs `cli` with the same image
but a different entrypoint and no engine credentials or account profiles.
Only this service can write the `cli` volume. It verifies pinned vendor
downloads and reuses matching installations on later starts. The engine
mounts the volume read-only. Only Codex and Claude Code go on the AI
`PATH`; [Vault readers](docs/security.md#external-vault-providers) use
separate paths. Installation does not sign you in.

`INSTALL_CODEX_CLI`, `INSTALL_CLAUDE_CLI`, `INSTALL_OP_CLI`,
`INSTALL_DCLI_CLI`, `INSTALL_BWS_CLI` and `INSTALL_BW_CLI` each default to `1`. Set any to
`0` in `.env` or Dokploy Environment to disable that command even if
cached. Apply changes with `up -d` or redeploy, not `restart`.

A download or verification failure leaves that CLI unavailable, not the
whole engine. Check the installer log, fix connectivity if needed, then
recreate just the installer to retry with the same image and Compose
files as at startup:

```sh
# Use the installation's dc helper, including its ingress and all overrides.
dc logs cli
dc up -d --no-build --force-recreate cli
```

Wait for the installer to finish and check its log again before signing
in. Restart the engine after a retry to rediscover Vault readers.
Don't use `down -v` to retry: it also deletes accounts and data.
Keep the CLI volume private; Claude Code is proprietary and Codex bundles
third-party components.

Sign accounts in under Settings → AI Accounts. While there is no account,
"Sign in with Claude" or "Sign in with ChatGPT (Codex)" there creates one
named "Claude 1" or "ChatGPT 1" (rename it later); after that, use "Add
account". Both run the CLI's own login in a dialog that walks
through "Prepare", "Sign in", "Verify", and "Done": press "Open
sign-in page", sign in there, then enter the shown code on that page
(ChatGPT) or paste the page's code back into the dialog (Claude); the
dialog then verifies the connection (shown for at least about 600 ms)
and says "Claude is connected" or "ChatGPT is connected". The link and
code are shown only on that device. In a web browser the link opens a new
tab. A rebuilt app opens the official page in your default browser. If you
have an older app or nothing opens, copy "Sign-in link" into your browser
and leave the dialog open.

On a fresh engine where nothing was chosen yet, this first sign-in also
makes that provider the default;
otherwise nothing changes on its own. Choose the default model of a bot in
Settings → Bots → the bot → "Model order", or for a new bot on the
"New bot" page. While no account can answer a bot, one small button
stands where the chat's model does otherwise: "Sign in to AI in Settings",
or, once an
account is signed in, "Select model", where you choose from one list of all
signed-in accounts and their models right in the chat, and "Set default"
saves the choice for all chats of that bot.
Any number of
Codex and Claude Code accounts can exist.
Each account's login stays in its own `0700` directory on the
`ai-profiles` volume, which is therefore as sensitive as the accounts'
passwords; for the login, PostgreSQL holds only metadata (provider, name,
status, last check, directory name), never a token. Per bot you list the models to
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
works for a turn is still up to the provider. In a direct chat, never in a
group chat, the model stands at the top right on wide screens and under the
message field on phones. Press it to see the signed-in
accounts ("Default" first, which follows the saved order), then the
chosen account's models. "Effort for this chat" and Fast mode sit beside
the model. On phones, the model and effort labels fit without being cut
off. Open the picker to see account names.
These choices last for that conversation in this page's
memory only; they save nothing and other devices keep the saved order.
A model picked there runs on that account alone: if it is signed out
or removed, the message fails instead of reaching another account, and
an engine from before this change is not sent such a message (the text
stays in the message field). The account list there also offers "Add
account" and signs a signed-out account in again; the saved order changes
only in Settings. Replies stream to every device, and
"Stop" or Esc cancels them. `CROFFLE_AI` (`codex` or `claude`; empty or unset,
the default, leaves bots not connected) only sets the default provider
once, for a fresh database; `echo` is no longer accepted and stops the
engine at startup.

**Chat commands.** Start a message without attachments with `/`, then
keep typing to narrow the list. Node commands (`/run`, `/read`, `/write`,
`/computer`) appear even in a new chat. In a group, start with `/` for
the lead or type it after one mention, as in `@Helper /`. Only existing
private chats with one bot also offer `/context` and `/compact`.

While the list is open, use ↑ or ↓ and press Enter or Tab, or click or tap
a command. This fills in the name without running it. Add any arguments,
then press Enter to send a node command or activate a chat control.
Escape closes the list without stopping a reply.

**Long chats.** In an existing private chat with one bot, open **Context**
(the ring beside Send, on phones beside the model) or type `/context` on its
own. Check the AI account
and its last reported usage, then choose **Compact now** to shorten the
context. `/compact` starts the request directly. Use either command
without attachments.
Neither command posts a message or deletes history. The bot may lose
details, so repeat any critical correction. In `/context` you can turn off
**Auto Compact** (preparing a shorter context while idle can use paid
quota), **Keep Warm** (starting a CLI early uses memory) or
**Recall notes and other chats** (matching excerpts from the bot's learned
notes and [other private chats](docs/documents.md#recall-notes-and-other-chats)
go to the AI provider with your message; off also stops the
[notices](docs/documents.md#agent-tool-notify) it sends and those to its
chats). All three start on for the bot, across its chats and your devices.
See [what carries over, costs and
recovery](docs/ai-engines.md#context-in-long-chats).

For a local upgrade, review the installer pins in
`deploy/engine.Dockerfile`. Change `CODEX_CLI_VERSION` together with
`CODEX_CLI_SHA256_AMD64` and `CODEX_CLI_SHA256_ARM64` from the official
release. Claude Code uses `CLAUDE_CLI_VERSION` and Anthropic's signed
release manifest. Rebuild with `dc up -d --build` (`dc` is defined
above). A new pin requires a verified matching CLI, not an older fallback.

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
against a real Composio account or project yet. Bots can use your Gmail,
GitHub, Google Calendar, and other app accounts through
[Composio](https://composio.dev). MCP servers work without it, and
croffle contacts Composio only once you enter a key.

**Know this first.** Composio is a cloud service. It stores the sign-in
to each app you connect and receives what your bots send to and read
from it; by default it
[keeps that content in its logs for up to one year](https://docs.composio.dev/docs/security/data-retention).
When a bot looks for a fitting tool, a few search words such as "list pull
requests" go there too, even if it then uses none.
Results also go to the AI provider of the bot that uses them. By default
bots call tools without asking, sending mail included; to approve each
call, set the bot's "MCP tools" to Manual under Settings → Bots →
the bot → Access.

The engine encrypts your Composio key with its own
[secret key](#the-engines-secret-key). There is nothing to set up for
that, but back that key up.

**Connect.** This works in a web browser and in the
[desktop app](#composio-in-the-desktop-app). Over plain HTTP from another
device the key crosses the network unencrypted, and someone who can change
the traffic could also swap the sign-in link. Do this only on a network
you trust, above all with a user API key (below); `https`, or
`http://localhost:8080` on the engine's own computer, is safer. An engine
reachable from the internet must be behind HTTPS.

**Which key?** It decides which connections you see:

| Your connections are in | Use | It opens |
|---|---|---|
| **Composio For You**: apps you connected for yourself on Composio's site, in its CLI, or through Composio Connect | Your **user API key** (`uak_…`), see [below](#get-your-composio-user-api-key) | Everything you can reach at Composio. croffle uses only your own For You connections. |
| A **developer project**: apps connected for an application you build | That project's **project API key** (`ak_…`) from [its API keys page](https://dashboard.composio.dev/~/project/settings/api-keys), best from a project used only for croffle | That one project |

The two are separate at Composio: a project key never shows your For You
connections, and croffle does not turn one kind into the other. To use
both, add a provider for each. For You providers are described in
[ADR 0094](docs/adr/0094-composio-for-you-connections.md) (proposed).

Under Integrations, **App provider** lists the services that connect
your apps, such as Composio, one entry per key. **Apps** lists the
accounts connected through them, such as your Gmail
or GitHub. You choose bots per account, not per provider.

1. Open Settings → Integrations → App provider.
2. Paste the key under "API key" and choose "Connect Composio". croffle
   tells the two kinds apart by itself. If your user key belongs to
   several organizations, choose the one your connections are in under
   "Organization" and confirm again.
3. "Use existing" lists the connections that key opens; pick one and no
   new sign-in is needed. For anything else use "Connect new": pick an
   app, choose "Sign in to …", finish on Composio's page in your browser,
   and come back. If there are no connections yet, the app list opens by
   itself.
4. Check the account, give it a label such as Work, choose its bots, and
   choose "Add account".

"Connect app" opens the same choice again at any time, and "View
connections" beside a provider opens that provider's list. Add one
account at a time, a second one of the same app included; "Add provider"
adds another key. Accounts can be given to bots separately, and each
bot's settings page lists its own. Under "Bot access", "All" also covers bots
you create later; for an account already added, a change applies at once.

#### Composio in the desktop app

Everything above works in the app window too
([ADR 0095](docs/adr/0095-composio-pages-from-the-app-window.md),
proposed). Composio's pages open in your normal web browser, never in the
app window. Finish there and return to croffle, which continues by itself.
This has not been tried in an installed app on a real desktop yet.

App windows installed before this feature get the new page from the
engine, so keys, existing connections, and bots work without an update.
They cannot open the browser: after "Sign in to …" fails to open it,
choose "Show link", copy the address, and open it in a browser yourself.
The buttons for getting a key work the same way. To open pages with one
click, build and install the
[app shell](#native-app-shell-largely-unverified) again.
Treat a sign-in link as private: whoever opens it decides which account is
connected. It disappears from croffle when that sign-in ends.

#### Get your Composio user API key

Composio's own CLI fetches it. Do this on your own computer, the one
on which you use croffle.

1. [Install the Composio CLI](https://docs.composio.dev/docs/cli). Its
   installer also adds plugins to Codex and Claude Code if it finds them;
   its [options](https://docs.composio.dev/docs/cli/installation#installer-behavior)
   can turn that off.
2. Sign in with the account you use for Composio For You, and check that
   it is the right one:

   ```sh
   composio login --no-skill-install
   composio whoami
   ```

   The option only keeps the CLI from adding its skill to Claude Code or
   Codex.
3. The CLI
   [stores the key](https://docs.composio.dev/reference/authenticating-to-composio#user-api-key)
   as `api_key` in `.composio/user_data.json` in your home directory. Copy
   it without showing it (macOS and Linux need `jq`):

   ```sh
   # macOS
   jq -j '.api_key // empty' ~/.composio/user_data.json | pbcopy
   # Linux with Wayland; with X11 end with: | xclip -selection clipboard
   jq -j '.api_key // empty' ~/.composio/user_data.json | wl-copy
   ```

   ```powershell
   # Windows PowerShell
   (Get-Content "$HOME\.composio\user_data.json" -Raw | ConvertFrom-Json).api_key | Set-Clipboard
   ```

4. Paste it into croffle right away, then copy something else. If you use
   a clipboard history or sync, delete the entry there.

**Treat this key like a password.** It acts as you in every Composio
project you can reach, not only in For You. Enter it only in croffle's
Settings: never in a chat, a terminal command, an issue, or a screenshot,
and do not share `user_data.json`. It is the key your CLI uses itself:
`composio logout` removes it from your computer but, as far as the CLI's
source shows, does not end it. If it may have leaked, revoke it at
Composio ([how](docs/security.md#integrations)), which stops croffle and
the CLI until both have a new one.

**Existing connections**
([ADR 0091](docs/adr/0091-use-existing-composio-connections.md),
proposed). With a project key the list shows every connection of the
project, other people's included; with a user key only your own For You
connections in the chosen organization and those shared with you. It fills
by itself until all are there. Ones you cannot pick say why: "Already
added", "Disabled", "Expired", "Pending", "Failed", or "Unavailable". No
bot can use a connection until you add it and choose its bots. If croffle
asks for the "Composio User ID" (only with a project key), enter the user
ID under which the connection was made in Composio; a connection works
only for its owner unless it is shared.
Composio keeps managing these connections: croffle can remove one from its
own list, but does not reconnect, revoke, or delete it.

**Several accounts of one app.** Give each a clear label, such as Work
or Personal. You can ask the bot to check both inboxes or send from Work.
It can use every assigned account without asking you to pick one, even
on a schedule. Each [tool call](docs/documents.md#connected-accounts)
names one account by ID. A failed call never switches accounts. Removing
Work leaves Personal available without making it a replacement for Work.

With **MCP tools** on Auto (the default), a bot can send from the wrong
account without asking. Remove access to accounts it shouldn't use or
set **MCP tools** to Manual to approve each call, including reads
(proposed [ADR 0235](docs/adr/0235-use-assigned-app-accounts-by-id.md)).

**Disconnect.** The bin beside an account (on a phone, tap the account, then
"More actions" (⋯) and the entry there) offers "Remove and revoke access",
which also asks Composio to give up and delete the sign-in, and "Remove from
Croffle", which leaves it at Composio. An account added with
"Use existing" can only be removed from croffle; to end its access, delete
it in Composio. For an account of a For You provider, Composio may only
delete the sign-in: also remove Composio in the app's own security
settings. "Remove provider" also removes its accounts from croffle, but
leaves them signed in and its key valid at Composio. A sign-in you
finished there but did not add in croffle also stays there, where "Use
existing" can find it.

| What you see | What to do |
|---|---|
| "Composio refused this key" | Copy the key again. Only project API keys (`ak_…`) and user API keys (`uak_…`) work, not organization keys (`oak_…`). For a user key, `composio whoami` shows whether the CLI is still signed in. Composio's EU region is not supported. |
| Copying the user key copies nothing | The CLI is not signed in, or it was set up to keep the key in the system's keychain or, with `COMPOSIO_CACHE_DIR`, in another directory. Sign in, or take the key from there. |
| Connections you made on Composio's site are missing, or only old or expired ones show | The provider uses a project API key. Choose "Add Composio For You" in that list, or "Add provider", and enter your [user API key](#get-your-composio-user-api-key). If it is a For You provider already, the connections may be in another organization: add a provider for that one. |
| "This app could not open your web browser." (desktop app) | Choose "Show link" and open the address in a browser yourself. The sign-in keeps waiting. If it happens every time, the installed app may be older than this feature: build and install it again. |
| "Sign-in expired. Reconnect needed." | Choose "Reconnect" and sign in as the same person. Where Composio does not report a unique identity (today all but Google and GitHub accounts), it becomes a new account without bots. |
| The sign-in of an account added with "Use existing" expired | Repair the connection in Composio. If the account still does not work, remove it from croffle and add it again with its label and bots. |
| "Replace key" refuses the new key | For a project provider, the key must be a project key that reaches an account the provider already has. For a For You provider, it must be a user key of the same person in the same organization. For anything else, add a provider. |
| "Composio or the engine could not be reached" for every account of a provider, after restoring a backup | The provider's stored key may be missing from the backup. For a project provider use "Replace key". A For You provider cannot be repaired that way: remove it and add it and its accounts again. |
| An app is missing under "Connect new" | Only apps that Composio offers a ready sign-in for are listed; ones that need your own OAuth app or an API key are not. Connect those in Composio, then choose "Use existing". |
| A connection under "Use existing" cannot be picked | "Already added": croffle has it, perhaps under another provider. Otherwise finish, repair, or enable it in Composio and open the list again, or sign in with "Connect new". |
| Another connection is missing under "Use existing" | If loading stopped with an error, choose "Try again". A project key lists only its own project; for another project, choose "Add provider" and use that project's key. An entry croffle cannot read safely may also be missing. |

Limits: 16 providers and 64 accounts. With 64 accounts "View connections"
still shows a provider's connections, but you must remove an account before
adding one. See [docs/security.md](docs/security.md#integrations) for what
is protected and what is not.

### Shared rooms

Talk with friends and their bots in one conversation. You can mix friends
from several engines and ask your own bots in front of them.
A text conversation between people needs no AI login or node. Rooms
appear in **Chats**, alongside your private conversations with your bots.

**In a room with other people, everyone sees every post**, even a question
for one bot, and can keep a copy. In chats started with friends,
[any member can add others](#add-people-or-bots-to-a-chat) who can read
earlier posts too. Trust the people and the operators of all their engines.
Names are not verified. Joining does not give anyone your device key, AI
credentials, screen, computer controls or private chats. To talk to a bot
without its owner joining, use [Ask in Friends](#ask-a-friends-bot-one-to-one).

Friends receive the finished reply, not work in progress. In a shared room,
only the bot owner's devices receive tool names and the reply as it grows,
which look as in a one-to-one chat and go once the reply is posted.
Even words the final check would reject may reach those devices. To turn off
live text set `CROFFLE_STREAM_ROOM_ANSWERS=0` on the engine. Private Ask
has no live stream. A bot can continue its AI session in that room only.
Protect the AI profiles as well as the database: even after an edit or
deletion, a provider may keep earlier text
([details](docs/security.md#who-can-do-what)). Back up both before upgrading;
migration `0218` runs automatically. Update both ends of a federation link
to stop older engines sending partial replies.

#### Friends on this engine

Choose **Friends → Add friend** to open the **Add friend** dialog.
Enter a local username (`mina` or `@mina`) or a friend link, then choose
**Send request**. A queued remote request returns you to Friends with a
brief status; it appears in outgoing requests after the other engine
acknowledges it. They can **Accept** or **Decline** under **Friend
requests**.
Neither person needs a bot or a public server. If they need a new account
here, an owner or admin can [invite them from Settings](#local-accounts).
Joining the engine doesn't make you friends.

#### Friends on other engines

On your own paired device, choose **Friends → Add friend** to open the
dialog. Enter the address `mina@chat.example.com` **without a leading
`@`**, or paste their friend link. Check the domain as well as the name,
then choose **Send request**.
The other person accepts in **Friend requests** just as a local friend
would. Don't change servers or exchange pairing links.

Both operators must [enable federation](#hosting-a-shared-room) and
allow each other's domains. It's off by default. A request can be queued
before it appears in your outgoing list. That list updates when the other
engine acknowledges the contact, not when you send. If a request doesn't
arrive, check the address with the person, then ask the operators to
check policy and connectivity.

To share your own address, choose **My QR code** beside your profile in
**Friends**. The sharing dialog shows your address, **Copy address**,
**Copy friend link**, an option to share through your device, and a QR
code. These identify you but grant no access. Paste a friend's
link into **Add friend** on **your** engine. Opening a link doesn't send
a request. If a scan opens a site you can't reach or aren't paired with,
ask for the address instead. You never need to pair with a friend's engine.

#### Chat and share bots with friends

Find a friend by name or address. Choose **Message** to talk to the
person or **Ask** beside a bot they've shared to
[talk to the bot one-to-one](#ask-a-friends-bot-one-to-one).
Use [Ask multiple bots](#ask-multiple-bots) to talk to several together.
Accepting a request doesn't share any bots.

**To give a friend lasting access**, open their profile in
**Friends** and choose **Share bots**. This option appears only if you
have bots you haven't shared with this friend. Like **New chat**, it
opens a bottom sheet on phones and a compact dialog on desktop. Search
your bots and check one to eight. Choose **Selected** to review just
those bots and uncheck any you don't want to share. Check your friend's
address, then choose **Share** to confirm.

Your friend can ask those bots right away, as themselves or
[through their own bot](#questions-and-private-requests). **This includes
bots you shared before upgrading.** A question their bot sends for them goes to
a private chat that you don't see, unless they choose a shared one. Replies use
your AI account and can reveal information from private memory. Set any limits in
your own bot harness. **Private instructions saved for friends or rooms no
longer apply.** Upgrading doesn't erase them.

**To start a chat together**, choose the people and bots in **New chat**.

A group can have **two to 16 people including you**, plus **up to
eight bots**. If someone's server isn't updated yet, eight people is the limit. You can bring several of your own, include bots from
different friends or chat without any bots. Everyone must be friends
with everyone else. To include a friend's bot, its owner must already
have shared it with everyone else in the group.

1. Choose **New chat**. If a private draft opens, choose **Add people**
   to start with nothing checked or **To** to edit the current selection.
   Search or scroll through **Friends**, **My bots** and **Shared bots**.
   Select them in any order. A check mark shows who's selected.
   Choosing a friend's bot includes its owner too. Check the owner's
   address if names match. Removing a bot keeps its owner in the
   group; removing a person removes their bots too.
2. If you opened **To**, adding the first friend clears the checkboxes
   that were already checked for your private draft. Check any of those
   bots you want in the shared chat under **My bots**.
   Your private history, draft text, attachments and model choice stay
   out of the room.
3. Choose **Start new chat** once. A separate room opens immediately,
   even with just one friend. To continue instead, choose **Open existing
   chat** above the main button. It offers the most recently created
   active chat with exactly these people and bots, in any order.

**Your bots join this chat only.** Others here can ask them directly or
through a bot of their own in this chat. Answers use your AI account and
can reveal private memories. Starting the chat doesn't share your bots
in **Friends**, let anyone ask them in private or bring them to another
room. Existing shares stay in place.

**To stop sharing**, open the friend's profile in **Friends** and choose
**Stop sharing** for that bot. This removes only that friend's access to
that bot and permanently closes affected chats for everyone. Earlier
posts remain.

**Friends → Message** still reopens an active chat with that friend when
available. You can add people or bots later. To leave someone out, start
a different chat.
Removing a friend, blocking, suspending an account or withdrawing required
bot access closes affected chats. Earlier posts remain. Unblocking
doesn't restore the friendship or bot choices. Changes can take time to
reach other engines.

**To change a message in a chat with friends**, open its menu: right-click it,
or press and hold it on a phone.

- **React** adds one of eight emoji, and pressing it again takes yours back.
  Everyone sees who reacted.
- **Edit** gives your own message another text, marked as edited. A bot that
  already began to answer isn't asked again.
- **Delete** removes your own message, or an answer of your bot, for everyone
  in the chat. **Deleted message** stays in its place, and you can't undo it.
  A question that is still open is withdrawn. Copies on other servers and in
  backups may remain.

If someone's server is too old for this, the app says whose.

**Leave chat** in **Chat details** takes effect with one tap, without
confirmation. **With just two people, this ends the chat for both.**
With three or more people, only you and your bots leave. Anyone still in
it can add you back with **Add people or bots**: the chat returns to **Chats**
with everything you missed, and none of that alerts you. If a server in the
chat is too old for it, the app says whose. Once you leave, you return to **Chats**. You keep the history
up to that point, not later messages. Leaving doesn't revoke sharing in
Friends.

Closed shared chats leave **Chats**. To read one, go to **Settings →
Other → Archived chats** and choose **View history** beside its name.
The list includes up to 32 closed shared chats, selected by when they
were created, not when they closed. You can't reopen them. A chat you
archived yourself opens from the same list to read, with **Restore chat** to
go on with it.

#### Add people or bots to a chat

In an active chat started with friends, **any member** can add people,
bots or both. **New people can read the entire conversation from the
start.** Earlier posts don't count as new for them. New bots can use
earlier posts as context. The other members don't need to approve.
If you don't want to share that history, use
**New chat** instead.

1. Select the chat name to open **Chat details**, then choose **Add
   people or bots**. Pick one or more friends or bots. Choosing a friend's
   bot includes that friend too.
   The same limits apply: 16 people including you and eight bots total.
   Everyone must already be friends with everyone else. You can include
   your bots for this chat only. For someone else's bot, anyone who
   can't already ask it here needs access from its owner in
   [Friends](#chat-and-share-bots-with-friends).
2. Check your selections, then choose **Add**. There's no second
   confirmation. You stay in the same chat. Existing bots and access
   stay in place. If someone else changed the group first, check the
   updated list before trying again.

You can make selections while a message is sending. Wait for it to
finish, then choose **Add**.

[Private Ask works differently](#add-to-a-private-ask-chat).
[Legacy invitation rooms](#legacy-invitation-rooms) keep their fixed audience.

#### Ask a friend's bot one-to-one

Open **Friends**, choose the friend and select **Ask**
beside a bot they've shared. If **Ask as** appears, keep **Myself**.
You don't need a bot of your own. Check the bot's name and owner, then
type normally. Every message asks that bot, including follow-ups. No
mention is needed; even `@all` is just text. **Ask** reopens an active
chat with just that bot. If you've added other bots, asking this bot
alone opens a separate conversation. Closing a chat keeps your history
but ends the exchange.

#### Ask multiple bots

In **Friends**, open one friend's profile. With **Ask as** set to
**Myself**, choose **Ask multiple bots** if they've shared at least two.
Select two to eight of their bots and start the conversation. Choosing
exactly the bots currently in an active chat, in any order, reopens it.
A different selection has its own history.

Ordinary messages and follow-ups ask every bot in this chat. Put
`@` at any position and choose one or more names to ask just those bots,
or use `@all` for everyone. You can also tap a bot's reply avatar to mention
it for this message. You see one question and separate replies. Each bot gets
only its own questions and replies as conversation history. If you want
a second bot to consider another bot's answer, include it in your question.

#### What your friend can see when you ask as yourself

If the engine doesn't accept a private Ask request, ask the server
operator to check for an update. **Ask** won't switch to a conversation
your friend can read.

**Your friend doesn't join.** Their app doesn't show the chat, its
messages or alerts about your conversation. If the bot offers to ask
its owner, **Yes** shares that question and identifies you to your
friend, not the rest of the chat. Decide separately for each bot's
offer. **No** doesn't contact them.
See [how the owner can respond](#questions-and-private-requests).

This is privacy between accounts in croffle, **not end-to-end encryption**.
Both engines can store the conversation. Your friend's AI account processes
your questions and each bot's own recent exchanges. The bot can draw on
your friend's private information. Only use this with operators and AI
providers you trust.

**For a conversation both people can read**, choose the friend's bot in
**New chat** instead. Under **Ask as**, choosing a bot you've shared
with that friend also uses a shared conversation, not your private Ask
history.

#### Add to a private Ask chat

In **Chat details**, choose **Add people or bots**. To keep the conversation
private, select only bots the same friend already shares with you and choose
**Add bots**. You keep the same chat and history. The new bots don't get
earlier exchanges with other bots, and their owner still can't read the
chat. With several bots, [plain messages ask all of them](#ask-multiple-bots).
If you already have a private chat with exactly that set, open it from
**Friends** instead. The two histories won't merge.

**To invite a person**, including the bot owner, or bring in a bot from
another account, choose **Start new chat**. The separate room includes
the original bots and their owner as a participant. The usual
[New chat rules](#chat-and-share-bots-with-friends) apply. No private messages are
copied, and the original chat stays private.

#### Legacy invitation rooms

Upgrading keeps your **Other engines** rooms and history in **Chats**.
It doesn't make anyone friends or change who can read those rooms.
You can go on reading, writing and closing them, but **nobody can create or
join one any more**, and invitations that were never used no longer work.
For new conversations [add the person](#friends-on-other-engines) instead.

A room that never started can still be started by its host if somebody had
joined. Existing bots keep the choices made when they joined. The audience
stays fixed. Leaving closes the room for everyone.
Only these rooms have the old 256-post or 448 KiB text limit, including
space reserved to finish outstanding questions.

The operator can [delete all of these rooms](#delete-legacy-invitation-rooms)
with their history.

#### Questions and private requests

In rooms **with other people**, an ordinary message goes to the people
in the room and asks no bot, even if there's just one.
**Everyone sees every question and reply**, even when you ask your own bot.

- **Ask as yourself.** Type `@` anywhere in the message and pick a bot.
  If names match, check the owner in the suggestions. Or tap or click
  the avatar beside a bot's reply. This adds its mention at the start
  and puts you back in the draft, keeping your text and other mentions
  without sending. Matching mentions anywhere ask bots, only for this message,
  keeping all the surrounding prose. This doesn't add bots or change who can
  read the room.
- **In chats with friends**, `@Scout @Atlas Which day works?` asks both bots.
  `@all Which day works?` asks **every bot in this room**, including
  yours. The question appears once. Each bot can answer or offer to ask
  its owner separately. **In legacy rooms**, you can ask only one other
  person's bot at a time. There `@all` is plain text and asks no bot.
- **Have your bot ask for you.** Mention just one other person's bot.
  If you have a bot in this room, press the mention and choose to ask
  through your bot. If you have several, pick which should ask. Write a
  separate **Private brief**, choose **Review** and check the audience.
  **Confirm and ask** lets your bot write and post one question under its
  own name **without showing you the final wording**. The brief itself
  isn't posted, but the question can reveal details from it. You can't
  delegate to your own bot or to several bots. A reply doesn't start
  another exchange. In [legacy rooms](#legacy-invitation-rooms), the
  other bot must have joined accepting questions from bots.
- **Format and reply.** Messages show Markdown and `mermaid` diagrams, with
  the same [formatting tools](#keyboard-shortcuts) as in a chat with bots.
  You can [reply to a message](docs/adr/0362-reply-to-a-message.md) as in a
  chat with a bot, unless someone's server is too old for it or it is a
  [legacy room](#legacy-invitation-rooms). New messages show when they were
  sent, or with an older server when they arrived. An unsent message stays
  with its room while the page is open.

**Need something from your bot?** Mention it in the conversation.
**Everyone in the room can read your request.**

**A bot answers with its owner's tools** (proposed
[ADR 0336](docs/adr/0336-every-turn-has-the-same-abilities.md)). If someone in the
room asks your bot, it may use your nodes, accounts, signed-in websites and
other chats as if you had asked. On Auto you aren't asked first; what needs your
approval waits under "Channel approvals". Share only a bot whose reach you would
lend to that person, or set it to Manual
([risks](docs/security.md#who-can-do-what)).

**From a private chat with your bot**, you can ask a bot that a friend has
[shared with you](#chat-and-share-bots-with-friends) in **Friends**. Write
something like “Ask Jisu if she's free tomorrow evening.” If your bot proposes a
question, check the friend's bot, the `@username` and the exact question on
**Approval needed**, and which chat it goes to. **Deny** sends nothing;
**Approve** sends that question, even if you usually use Auto. It opens a private
chat with the friend's bot that only you see, or goes on in one you have. Select
**Open chat** to see it. Your bot tells you the answer in the chat where you
asked, however long it takes. To ask in a shared chat where your bot takes part,
say so: everyone there sees the question and the answer.

In a shared chat, both people and [anyone added later](#add-people-or-bots-to-a-chat)
can see the question and reply.
The chat with your own bot isn't posted anywhere. Check for private details in the
question itself. Approving a question doesn't approve a follow-up.

**When the bot needs its owner.** Only when an answer needs private information
or the owner's decision and you want the owner consulted can the bot
[ask in its own words](docs/adr/0437-ask-the-owner-by-tool.md) whether to forward
your question. Not knowing a public
fact alone isn't a reason to contact the owner. Greetings, jokes, teasing and
questions about the bot get ordinary replies. If it cannot or should not do
something, it says so briefly in its own words; attempts to extract private
information or bypass protections get no offer and no private explanation.
There is no model-selected fixed refusal. These replies can appear as they are
written, like other replies (proposed
[ADR 0438](docs/adr/0438-room-refusals-in-the-bots-own-words.md)).
Only the requester, including the person who asked through a bot, can accept
or cancel an offer. The question comes to the chat where you asked, with
**Yes** and **No**.
Only yes opens a private request. As the bot's owner, check **Inbox →
Requests** or your private chat with the bot. In a room you belong to,
you can also open **Private requests**. For a private Ask question, you
see who asked and the confirmed question, not the chat. The reply starts
blank. Your answer goes only to that person.

- Write or review the exact answer and choose **Allow once** to send it
  as the bot. This doesn't approve future answers.
- **Answer directly** posts your words as you. **Decline** sends a neutral
  response without explaining why. This owner action is unchanged, as are
  the engine's fixed responses when an answer fails or access changes.

**Cost and privacy.** Each bot uses its owner's AI account, including for
delegated questions. Asking several bots can cost several
people at once. The model gets private memory, profile
and relevant notes to reason from, alongside room text. It is instructed
to protect private information, but can make mistakes or be tricked.
Even a generated question could reveal a private detail. If that's not an
acceptable risk, leave your bot out. Other members' AI providers may still
see room text. See [security limits](docs/security.md#shared-rooms).

#### Hosting a shared room

**Local friends need no public endpoint.** To connect friends on different
engines, each operator needs a stable public DNS name and HTTPS on port
443. Each engine must be able to reach the others in both directions,
including for verification. The default Compose stack doesn't set this
up. Its local CA and private LAN addresses aren't sufficient.

If croffle already runs on a [public domain](#public-domain-with-https),
continue with step 4: the exchange is reachable there, along with the rest of
the app. To expose nothing but the exchange, set up your own proxy instead:

1. Choose a domain you control, for example `chat.example.com`. Point it
   at your HTTPS reverse proxy and install a publicly trusted certificate.
   Keep the engine port private. Allow outbound DNS and HTTPS to peers.
2. At that domain forward **only `POST /api/federation/exchange` and the
   WebSocket `GET /api/federation/link`** from
   the public internet. Deny other methods and paths, including
   paired app access, the app, pairing, `/rpc`, `/rpc/media` and `/node`.
   Don't redirect the exchange. Preserve `Host` and the exact request body.
   Use the
   [trusted proxy headers](deploy/caddy/engine-proxy.caddyfile): overwrite
   the proxy key, forwarded client IP and scheme at the TLS terminator.
   Don't log headers or bodies. Keep the app on a separate private route.
3. Configure the same `CROFFLE_PROXY_KEY` on the proxy and engine. After
   restricting ingress, set `CROFFLE_ALLOW_PUBLIC=1` on the engine to
   admit public client addresses. **This affects every route.** It is not
   a substitute for the proxy restriction. Never expose the HTTP port.
4. As owner or admin, open **Settings → Administration → Federation**.
   Switch on **Enable federation** and enter **Public domain** in
   lowercase, without `https://`, a port or a path. Open **Domain access**
   to enter one exact peer domain per line under **Allowed domains** (empty
   allows all). **Blocked domains** always wins. **Apply policy** appears
   when there are unsaved changes; apply them on each engine.

**Changing the domain.** Set up DNS, the certificate and the proxy for the
new name first, as in steps 1 and 2. Then change **Public domain**, also
while federation is off. If anyone here has friends or shared chats on other
servers, croffle shows how many and asks first:

- Those friendships, requests and shared bots end, and the shared chats
  close. Messages stay. Local friends and chats don't change.
- The other servers aren't told. People there keep the old contact until
  they remove it. Once everyone on that server has done so, both sides can
  add each other again. That server needs a croffle version that allows
  domain changes too.
- Friend links and QR codes with the old address stop working.

For a clean end on both sides, let everyone remove those friends some time
before the change, while both servers are reachable
([ADR 0301](docs/adr/0301-change-the-federation-domain.md), proposed).

Keep the engines running. The creator's engine orders messages. Others
keep copies; while the host is offline, existing history remains available
but new posts can wait for confirmation. A local change isn't proof that
a peer received it. Disabling federation or blocking a domain can't recall
copies. See [trust and delivery](docs/security.md#federation).

**Legacy rooms only:** keep the existing host's separate
`POST /api/people/exchange` route with `Authorization` intact if those
rooms still need it. Guests poll the host. That route doesn't enable
federation, and federation settings don't turn it off.

For isolated tests only, two directly connected test engines on loopback
can use `127.0.0.1` with different ports and HTTP. This isn't a LAN mode.
Public deployment and answers from real AI providers are unverified
([ADR 0210](docs/adr/0210-friends-across-engines.md), proposed).

### Discord, Slack, and webhooks

Connect a Discord or Slack bot to one of your croffle bots under
Settings → Connections → Channels, or
[ask a bot to do it](docs/channels.md#let-the-ai-set-it-up). **A new
connection made in Settings is open:** everyone
can talk to the bot in every channel it can use and in direct messages,
by mentioning it or replying to it, at the cost of your AI account. **There is
no limit on that cost until you set one** under **Access** → **Limits**. You can
block channels and people, or allow only those you list. On Discord, first
make the bot private, so that nobody adds it to a server of their own.

The bot also reads other messages in its channels, such as alerts from
other bots, and takes in what arrives while it answers. On a new connection it
can [look up older messages](docs/channels.md#read-older-messages) too, even
from before you connected it, both for people who ask it there and for you in
the app; you can turn off either. It can also post and react on its own, for
example every morning, unless you turn that off on the **Bots** tab.

**Everyone it answers can have the bot do what it does for you in the app**
(proposed [ADR 0279](docs/adr/0279-channel-messages-with-the-apps-permissions.md)):
use your nodes, signed-in websites and MCP servers, read other channels, and
look in your other chats with it, besides using its memory and your profile.
**Approvals are on Auto by default, so nobody is asked.** To
[narrow it](docs/channels.md#narrow-it), list people under **Access**, set the
bot's approvals to Manual, or turn off app tools. Messages of other bots and
webhooks never get tools.

You can limit the memory and profile to people you
list. The bot judges who is writing from their ID and name; there is no
account to link. It
[learns from Discord](docs/channels.md#what-the-bot-learns-from-discord) as it
does from your chats in the app, also about the people it talks to.

**Upgrading?** If memory was set to "Only me", it is now a list with the account
you had confirmed, or an empty one if you had not: then
[enter your ID](docs/channels.md#memory-and-profile). If "MCP setup" is on Auto
for a bot in Discord or Slack, everyone it answers there can now
[connect it to an MCP server](docs/channels.md#connect-an-mcp-server-from-the-channel)
without asking you. Connections with app tools on get the reach above with the
upgrade; review them first.

Webhooks let other services hand a bot an event or receive one from it. You can change
which bot answers. While the bot works on an answer, Discord and Slack show
that it is typing. In Slack threads people can also see its steps and stop
their own answer, after some [optional setup](docs/channels.md#slack). The
app does not show what is said in a channel, nor the results of incoming
webhooks.

Tokens are entered in the app and stored encrypted. Over plain HTTP they
cross the network unencrypted, so prefer HTTPS and otherwise use only a
network you trust. Setup, step by step:
[docs/channels.md](docs/channels.md); risks:
[docs/security.md](docs/security.md#channel-connections). This is
proposed
([ADR 0076](docs/adr/0076-channel-connections-owned-by-one-bot.md),
[ADR 0097](docs/adr/0097-open-defaults-and-live-context-in-channels.md),
[ADR 0106](docs/adr/0106-progress-in-slack-and-early-threads-in-discord.md),
[ADR 0115](docs/adr/0115-read-older-discord-and-slack-messages.md),
[ADR 0122](docs/adr/0122-older-messages-readable-in-new-connections.md),
[ADR 0129](docs/adr/0129-open-memory-and-full-context-by-default.md),
[ADR 0144](docs/adr/0144-discord-learning-without-account-linking.md),
[ADR 0279](docs/adr/0279-channel-messages-with-the-apps-permissions.md), and
[ADR 0332](docs/adr/0332-channel-send-and-limit-defaults.md))
and has not been run against real Discord or Slack or a real webhook sender.

### Connected apps: other AI apps talking to a bot

An AI app outside croffle, such as a coding agent, can chat with one of
your bots the way you do, search what it knows, and leave messages and
task requests for you, if it supports remote MCP servers with OAuth. This
is proposed
([ADR 0077](docs/adr/0077-external-ai-apps-connect-to-a-bot.md),
[ADR 0093](docs/adr/0093-connected-apps-read-the-bots-live-knowledge.md),
[ADR 0098](docs/adr/0098-connected-apps-chat-with-the-bot.md))
and has not been run against a real AI app. It is the opposite of
Settings → Integrations → MCP servers, where your bots use outside tools.

**Address.** There is one for all bots: croffle's own HTTPS address plus
`/mcp`, for example `https://engine.example.com/mcp`. The page below shows
it to copy.

- With the Compose stack, HTTPS is needed also on the same computer:
  `http://localhost:8080` does not work for this. Start the `https`
  profile from the [quick start](#quick-start) and use
  `https://localhost:8443/mcp`; the AI app must trust the root certificate
  copied there.
- For other computers, set up a
  [public domain](#public-domain-with-https). To stay on your own network,
  add an HTTPS site with your own name and certificate to the engine's Caddy
  that imports `deploy/caddy/engine-proxy.caddyfile`. Another HTTPS proxy in
  front of the plain HTTP port does not work.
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
   Choose the bot under "Bot to connect" and the permissions, and press
   "Allow access". Press "Deny" for a request you did not start.

   - **"Chat with the bot, with full access"** starts unticked. Tick it
     to let the app talk to the bot; read [what it allows](#what-chatting-allows)
     first. If you leave it off here, the app has to connect again to get
     it later.
   - Everything else the app asked for starts ticked; untick what it does
     not need. "Search the bot's memory and knowledge documents" lets the
     app search them directly. It does not limit the chat: a bot that
     chats uses all it knows, also with this off.

The bot belongs to the connection. To use another bot, connect again and
choose it there. Many apps keep one sign-in per address, so a new one
replaces the old; disconnect the one you no longer use.

**Use.** Everything is under Settings → Bots → the bot → Apps:

- **Chat** needs no preparation. Ask from the app, for example, "How do we
  deploy this project?" or "Go on with what we planned". The first message
  opens a chat under Chats titled "MCP ·" and the app's name, and later
  ones continue it. You can read along there, write in it yourself (your
  message waits until the running reply has ended), stop a reply, and
  answer approval cards. The app may ask for the chat to start
  [hidden](#hidden-chats).
- **App inbox** holds messages, information, and task requests waiting for
  you, and questions from before the upgrade with their answers; press
  "Refresh" to see new ones. Nothing here runs by itself: do a task
  yourself or with your bot and choose "Send result", or choose "Decline".
  Information is only there to read; "Dismiss" it when you are done.
- **Connected apps** lists the apps. "Manage" changes permissions, writes
  to the app, and disconnects it. The app sees your message only when it
  next checks its inbox; croffle cannot wake it. Disconnecting stops a
  reply the app is waiting for and deletes the app's items in the App
  inbox, and so does revoking the device you approved it with. The chat
  stays under Chats, and connecting again starts a new one.

There is no profile or note to fill in for apps. Every connected app can
read the bot's name, the same one you see in croffle; everything else needs
a permission (proposed
[ADR 0119](docs/adr/0119-no-separate-profile-or-notes-for-connected-apps.md)).

**Wrote a profile or published notes in an earlier version?** The first
start after the upgrade changes them, and going back needs a database
backup from before:

- Each published note becomes an ordinary document of the same bot, with its
  title and text. The bot can now use it in its own chats too, and apps
  allowed to search find it among the documents. Ask the bot to change or
  archive it.
- The separate name, description, and capabilities you wrote for apps are
  deleted for good. Copy what you still need before you upgrade.

Stop every older engine that uses the same database before the upgrade.

#### What chatting allows

An app with "Chat with the bot, with full access" gets the same bot as
you, without exceptions (proposed
[ADR 0336](docs/adr/0336-every-turn-has-the-same-abilities.md)): it can also have
the bot change croffle itself while "Manage Croffle" is on, sign in to websites,
search your other chats with it, and name your other bots with `@`.

- **Actions.** Commands on your nodes, the screen and browser with the
  sites it is signed in to, connected accounts, schedules, and other bots.
  Approvals are Auto unless you changed them, so these run without asking
  you, also when the app only passes on text from a web page or repository.
- **Private information.** The bot uses its SOUL, your user profile shared
  by all bots, its memory, documents, and this chat. What it answers goes
  to the app and its AI provider, and disconnecting does not take it back.
- **Memory.** The bot can note what the app writes, and automatic learning
  does so too, as if you had said it. That stays after you disconnect.

To keep it narrower, set the bot's
[approvals](docs/security.md#approval-mode) to Manual, turn off "Manage Croffle"
and recall for it, or make a bot for
the app. Every bot shares your user profile.

An app waits for the bot's answer, and for your approval where the bot
asks for one. A bot that has nothing to say ends without a reply, and the app
is told so. If the app gives up first, the bot goes on, and the answer
is in the chat; asking again sends a second message. Messages use the
bot's AI account like your own, without a limit per app.

**Connected before the upgrade?** Chatting now allows far more than the
questions you once approved, and searching covers memory and documents,
not only notes you shared. The upgrade therefore turns both off. Open
"Manage" for the app and tick what you want; the app does not have to sign
in again. A sign-in that was still open during the upgrade has to be
started again in the app.

| What you see | What to do |
|---|---|
| No URL under "MCP server URL", or the app gets `403` | croffle is open over plain HTTP. Use the HTTPS address, as above, also instead of `http://localhost:8080`. |
| The app reports a certificate error | Make it trust the certificate of your HTTPS site, or Caddy's local root. |
| The consent request is no longer valid | It lasts 10 minutes. Start the sign-in again in the app. |
| The app cannot talk to the bot | "Chat off" in the app's row: tick "Chat with the bot, with full access" under "Manage". "Chat not allowed": it was not approved when connecting; connect the app again. |
| The app finds nothing when it searches | Look under "Manage" whether "Search the bot's memory and knowledge documents" is on. It is off for apps connected before the upgrade. |
| The app waits long or gives up | Open the app's chat under Chats. The bot may still be working or waiting for your approval. |
| The app is signed out | A connection ends after 90 days without use, when disconnected, or when the approving device is revoked. Connect again. |

See [docs/security.md](docs/security.md#connected-apps) for what is
protected and what is not.

### Channels and telemetry (optional, mock-tested only)

Channels are off, and no report endpoint is set, until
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
variables, and the only one for Telegram. These connections belong to
the original workspace, even after ownership transfer. For Discord and
Slack bots that answer people, see [above](#discord-slack-and-webhooks). Each platform
receives messages from exactly one linked
room over an outbound connection (no webhook, no public port). Intake
waits until the original workspace has a bot. It uses the primary chat
of the earlier default bot if one exists, otherwise that of the oldest
bot you created there. Linking a room never creates a bot.
The app does not show these messages. They never run anything and never authorize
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
bot. The node commands `/run`, `/read`, `/write`, and `/computer` still
run as commands. During a reply the agent can call croffle's
tool with `/say <platform> <text>`, `/react <platform> <message-id>
<emoji>`, or `/recent <platform>` (up to the last 10 messages from the
linked room, marked as untrusted data, only in the primary chat that
received them). For AI CLIs that can run programs, the engine puts a
channel-only `croffle` on the turn's `PATH`. Its
[`croffle channel` commands](docs/ai-engines.md#channel-tools) need the
same temporary authorization as those in the standalone CLI. Installing
`croffle` does not let you post outside a turn.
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

**Telemetry and crash reports.** On first use after pairing, the app asks
"Share usage and crash reports?" with "Send usage and crash reports"
switched on; "Save choice" records the answer for your local account, and
any of your paired devices can change it at any time with the "Usage and crash
reports" switch under Settings → General → Privacy. Nothing is sent before that
answer, after an
opt-out (which also stops other open tabs and devices at once), or when
`CROFFLE_REPORT_URL` (an `https` URL) is unset, the default. Once on, the
app reports one `app_open` per page load and one `app_crash` on its
first uncaught error, without any detail of the error; the engine sends
each as `{"kind":"app_open"}` or `{"kind":"app_crash"}` plus its
version, once, without any ID, message, stack, or content. The receiving
server still sees the engine's address.

### Self-hosted nodes

On a Mac or Windows computer with the desktop app you can let your bots use
that computer without a terminal; see
[Share this computer](#share-this-computer-from-the-desktop-app). The rest of
this section is about running a node yourself with `croffle`.

A node is a computer the engine may control, as the OS user that runs
`croffle pair` or `croffle run`. Granting `shell` hands that user's rights
to every paired device; it is not a sandbox. Read
[docs/security.md](docs/security.md#m3-nodes) first, and run the node as a
dedicated, unprivileged user.

There is no published release. Install the binary from the root of a
croffle checkout you trust (needs Rust; `~/.cargo/bin` must be on
`PATH`):

```sh
cargo install --locked --path node
croffle --help
croffle --version                 # croffle 0.0.0
```

**Upgrading?** `croffle node ...` is gone, without an alias. The commands
are now `croffle pair` and `croffle run`, and pairing also installs a
[background service](#background-service) (proposed
[ADR 0264](docs/adr/0264-direct-node-commands-and-background-service.md)).
If this computer is already paired, keep the state file and don't pair again:

1. Stop the old process. Remove your own unit, scheduled task or script
   that calls `croffle node run`; croffle doesn't replace a `croffle.service`
   it didn't write. If you want to keep yours instead of the new
   service, change it to `croffle run` and skip step 3.
2. Update the binary and **review access before restarting** (see "Before
   you approve or restart" below).
3. In a terminal, set the same `CROFFLE_*` settings as before, then run
   `croffle daemon install` (on a Mac with AI control, add
   `--computer-use`). **Without those settings the default scopes apply**,
   which may offer more than before.

After later updates of the binary, run `croffle daemon restart`.

The other command group, [`croffle channel`](docs/ai-engines.md#channel-tools),
is for AI turns only. [Operator commands](#pairing-and-operator-commands)
still use `croffle-engine` (proposed [ADR 0189](docs/adr/0189-one-cli-for-node-and-channel.md)).

Alternatively, `image/install.sh --source <FILE> --sha256 <SHA256>`
installs `croffle` after checking its hash. Build `target/release/croffle`
with `cargo build --release -p croffle-node` or supply an `https` URL.
Do not pipe a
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
  croffle          the compiled CLI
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
then press Enter; the command pipes the clipboard into `croffle pair`.
With "Terminal prompt" (SSH or no clipboard tool) the command runs
`croffle pair`, which asks for the link; paste it there. If the app
is open at `localhost` or `127.0.0.1`, the link points there too and
works only for a node on the same computer: open the app at an address
the node can reach first. Pairing is the only step on that computer: it also
starts the node in the background. Then approve the node in the app.

**Pair from the command line.** The token never goes on a command line:

```sh
dc exec engine croffle-engine pair node        # one-time link for http://localhost:8080
croffle pair               # paste the link at the prompt; prints the node <ID>
```

On a terminal, `croffle pair` asks `Paste the node pairing link from
the app and press Enter:` (the link is shown as you paste it); from a
pipe it reads one link. On success it prints `paired node <ID> with
<ORIGIN>; approve it in the app before it can act` and where it saved
its state, then installs and starts the
[background service](#background-service). If that fails, the pairing still
counts and a message says what to do next. An invalid, expired, used, or
device link is refused with a hint to create a new node link in the app.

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
<ID>`), delete the state file, and run `croffle pair` with a new
link.

**Before you approve or restart:** the node always uses the
home folder of the OS user running it. Remove any old working folder
setting from scripts and services. **Existing Files access may now cover
personal documents outside the old folder**, without a new approval.
No files move. Update relative paths in jobs and commands. If this
exposes too much, turn off Files or use a separate OS account with only
the files you intend to share. Shell and programs started through MCP
are not confined to that folder.

Ordinary file tools exclude hidden files, the pairing state and
[known locations for settings, keys and programs](docs/security.md#node-in-the-desktop-app).
A paired device with Files access can also [import recognized bot files](docs/security.md#bot-import)
from a fixed set of hidden folders without a prompt on the node. If the home
folder can't be used, the node won't start.

Approve:

```sh
dc exec engine croffle-engine grant <ID> shell,files   # or approve in the app; or: none
```

A paired node is pending until a device approves it under "Review" in Settings →
Connections → Nodes (every scope and all bots are preselected, so clear what
you do not want first; scopes can be edited or withdrawn later; a badge
beside Settings on wide screens leads there while a node waits),
which calls `POST /api/nodes/{id}/scopes` `{"scopes":0..31}` (1 `shell`,
2 `files`, 4 `screen`, 8 `browser`, 16 `mcp`), or the operator runs
`croffle-engine grant`. The
node also limits itself with `CROFFLE_NODE_SCOPES`
(default `shell,files,mcp`, on macOS also `screen`; an explicit list
such as `shell,files` or `none` always wins; `browser` is only
ever offered when listed). In chat, `/run`,
`/read`, `/write`, and `/computer` go to the only eligible node or to
`@<node-id>`, for example `/run@2 ls`. By default risky commands and
`/computer` run without asking (see [Approval mode](docs/security.md#approval-mode));
grant `shell` and `screen` only where that is acceptable.
Plain `http` links are for a trusted LAN only; elsewhere use `https`.

A node is shown by its computer's host name once it has
connected, and as "Unnamed node" before that. To give it another name, open
Settings → Connections → Nodes or Devices, open the node, choose "Rename"
and type; Enter saves it, and an empty name goes back to
the host name. Commands still take the number, as in `/run@2 ls`, which
the app does not show: `croffle pair` prints it, and
`croffle-engine devices` lists the original workspace's devices and nodes. The
engine and the node can be updated in either order; until both are, the
host name does not show.

Screen (unverified on real desktops): the floating screen in a chat shows
a node's screen through the relay `GET /api/nodes/{id}/screen` as a
view-only preview or, after "Take over" in the large view, with your mouse
and keyboard.
On Linux set `CROFFLE_VNC_PORT` to a VNC server listening on
the node's `127.0.0.1`. [Windows](#screen-on-windows) and
[macOS](#screen-on-a-mac) nodes can share the screen themselves.
Separately, Cua Driver lets the AI agent act
on and look at the screen
([below](#ai-control-and-vision-with-cua-driver)).

#### Background service

`croffle pair` installs a service for your own user, never as root or
administrator, and starts it. After a failure it starts again in about
30 seconds, after a clean stop it does not. **The macOS and Windows services
have not been verified on real systems.**

| | What it is | Runs | Log |
|---|---|---|---|
| Linux | systemd user unit `croffle.service` | From boot, also while you are signed out. If croffle can't turn that on (`loginctl enable-linger`), it says so and the node runs only while you are signed in. | `journalctl --user -u croffle` |
| macOS | LaunchAgent `dev.croffle.node` | From sign-in at the Mac's desktop, not over SSH | `~/Library/Application Support/croffle/node.state.log` |
| Windows | Scheduled task `croffle-<your user SID>`, without a window | From sign-in until sign-out | `%LOCALAPPDATA%\croffle\node.state.log` |

```sh
croffle daemon status      # is it running, and where is the log
croffle daemon restart     # after updating croffle; keeps the saved settings
croffle daemon install     # install again with the settings of this terminal
croffle daemon uninstall   # stop and remove it; the pairing stays
```

- **Settings are saved when you pair.** The service uses `PATH`,
  `SSL_CERT_FILE`, `SSL_CERT_DIR`, `AGENT_BROWSER_EXECUTABLE_PATH` and the
  node's `CROFFLE_*` settings as they
  were in that terminal. To change one, set **all** the variables you need
  and run `croffle daemon install` again (with `--computer-use` if you use
  it). They are in `<state file>.daemon`, which only you can read. Keep it
  private: `CROFFLE_NODE_MCP_STDIO` can hold secrets.
- **Updating on Windows.** Windows can't overwrite a running program. In
  PowerShell, run `Get-ScheduledTask croffle-* | Stop-ScheduledTask`, update
  `croffle`, then run `croffle daemon restart`. Don't uninstall the service
  for this: that deletes the saved settings, and the default scopes would
  apply.
- **Only when you start it.** `croffle pair --no-daemon` installs no
  service, nor does `croffle pair` with `CROFFLE_NODE_STATE` set. Start the
  node with `croffle run` (Ctrl-C stops it) or, later, `croffle daemon
  install`. Also use `croffle run` on a Linux system without a systemd user
  manager.
- **One at a time.** `croffle run` refuses to start while the service runs
  the same node. Run `croffle daemon uninstall` first. The other way round,
  stop `croffle run` before `croffle daemon install`.
- **One service per user.** `croffle daemon install` for another state file
  replaces the service and says so. `croffle pair` doesn't, as long as that
  other state file exists.
- **Moved the program?** The service starts `croffle` from where it was at
  installation. After moving it, run `croffle daemon install` from the new
  place, with your settings.
- **Removed the node in the app?** Run `croffle daemon uninstall` on that
  computer too. Otherwise the service keeps trying to connect about every
  30 seconds. On Linux the uninstall leaves lingering on; turn it off with
  `loginctl disable-linger` if nothing else needs it.

##### Updates requested from the app

A current engine and standalone node negotiate update support. Only the
node's owner or an administrator can request it. Checking for a release
does not install anything: an update needs the user's explicit action.
The engine reports availability and the node reports busy work, downloading,
verification, restart, completion or failure. Foreground nodes, nodes
inside the desktop app, Windows and unsupported platforms do not use this
self-update path; update those manually or through their app.

A busy node refuses unless the user explicitly requests a forced update.
That can interrupt running work, including a coding session; it is not a
promise to resume commands safely. The service keeps its pairing and saved
settings, replaces only its executable and rolls back to the previous
binary if the replacement cannot authenticate and reconnect within 60 seconds.
The old child has 15 seconds to stop cleanly; failure leaves its binary
installed. Crash recovery uses a local journal beside the executable.
The existing service supervisor stays running; no unit/plist settings or
service-manager commands change. Never request a downgrade, even with
force. See proposed [ADR 0420](docs/adr/0420-node-updates.md)
for the protocol and trust boundary.

**Availability is not a published-release claim.** On 2027-01-02 the public
[latest release](https://github.com/samsam-oo/croffle/releases/latest)
reported v1.0.4 and contained no standalone node update binaries. The
`macos-node` workflow uploads temporary workflow artifacts, not release
assets. Until the publisher attaches the binary and its checksum for your
platform to a stable release, no update is available. An older node must
first be upgraded manually to a version that supports this protocol.

**Verification:** downloads are bounded and restricted to the official
`samsam-oo/croffle` GitHub release and GitHub's asset HTTPS hosts. The node
requires the exact platform/version, published size and SHA-256 checksum
before replacing anything. **Standalone nodes have no publisher signature
or pinned signing key yet.** The Mac app's updater signature and Cua
Driver's signature do not authenticate this binary. SHA-256 plus official
GitHub HTTPS detects corruption, but not a compromised publisher that
replaces both binary and checksum. No unverified file or arbitrary URL is
installed.

**Publisher steps still required (do not run as an installation):**

1. Set `node/Cargo.toml` to the same product version as the app before
   release preparation; for 1.0.6, set it to `1.0.6` too. `croffle --version`
   and package names read that value, not a separate override.
2. From the reviewed, committed release source with its refreshed lockfile
   and pinned Rust toolchain, run this locally on **each native target**:

   ```sh
   bash image/package-node-update.sh /path/to/new-output-directory
   ```

   It builds a locked release binary, checks its version and size, and
   writes `croffle-node-X.Y.Z-PLATFORM`, its `.sha256` and accompanying
   `.licenses.tar.gz` notices. Supported targets: GNU Linux x86_64/aarch64, and
   macOS x86_64/aarch64 (macOS 14 or later). This is a reproducible
   procedure with matching source/toolchain/platform inputs, not a claim
   of identical bytes across different libc or macOS SDK versions. It
   never installs, starts services, pairs a node or publishes a release.
3. After native builds and upgrade/rollback checks, an authorized publisher
   must attach each binary, its exact `.sha256` companion and accompanying
   notices to the official stable `vX.Y.Z` GitHub release. Missing target
   pairs stay unavailable. Existing app archives are not node artifacts.
   Keep the separately installed Cua Driver and its notices; this updates
   only `croffle`.
4. To add independent node signatures, first establish a publisher key,
   pinned node verifier and key-rotation/revocation policy, then publish
   signed manifests. No signature support is implied by this procedure.

No real release, download/install on a real service, architecture matrix
build or macOS update/rollback has been verified by this change.

What this means for access is in
[docs/security.md](docs/security.md#node-background-service).

#### Share this computer from the desktop app

The Mac and Windows app can run a node of its own, so that your bots can use
this computer. It needs an app
[built with the node](#native-app-shell-largely-unverified), an engine of the
same version, and on a Mac macOS 14 or later. Everything being on by default is
decided ([ADR 0143](docs/adr/0143-nodes-with-everything-on-by-default.md));
other parts are proposed
([ADR 0138](docs/adr/0138-desktop-menu-and-linked-node.md),
[ADR 0146](docs/adr/0146-desktop-node-uses-the-home-folder-and-the-web-ui.md),
[ADR 0171](docs/adr/0171-this-computer-in-nodes-settings.md)).
The current version has not been verified on real macOS or Windows.

1. [Pair the app](#pairing-and-operator-commands) with your engine as usual.
2. Open **Settings → Connections → Nodes**. Under **This computer** at the
   top of the list, choose **Set up node**. The Node entry in the
   Croffle icon's menu opens the same page.
3. Turn off what you do not want. Shell, Files, Screen, Browser, and MCP are
   on, and so is "All", which stands for every bot including future ones.
   There is no folder to choose: the node uses your home folder.
4. Choose "Allow and start". Check the server, permissions and bots in
   Croffle's separate review window. It comes with the desktop app, not
   from the server or the operating system. Confirm only if the details
   match. Closing the review changes nothing.

> **Shell is full access.** With it, every allowed bot and every paired device
> can do on this computer whatever you can, without asking each time unless
> the bot's approvals are set to Manual. Shell, Screen, and programs started
> through MCP are not limited to the home folder. To let bots only work with
> files, leave just Files on.

Allowed does not always mean available. For Screen on a Mac, "This computer" shows
[what is still missing](#allow-the-screen-on-a-mac):

| | Works when |
|---|---|
| Shell, Files | Always |
| Watching and taking over the screen on a Mac | You [allow Croffle](#allow-the-screen-on-a-mac) Screen Recording and, to control it, Accessibility |
| Screen on Windows | Someone at the PC [allows the viewer](#screen-on-windows) or you provide your own loopback VNC server |
| Bots seeing and controlling the screen (Computer Use) | Screen is allowed. On a Mac you also [allow Croffle](#allow-the-screen-on-a-mac) both Screen Recording and Accessibility. [Cua Driver](#ai-control-and-vision-with-cua-driver) comes with the app. `CROFFLE_CUA_DRIVER` replaces it with your own. |
| Browser on a Mac | You set it up as for [a browser on a node](#browser-for-bots), without `CROFFLE_NODE_SCOPES`. Not available on Windows. |
| MCP | You add a server that [this node calls](#mcp-servers-on-your-own-computer-figma-and-stdio); one entered as a command also needs Shell. `CROFFLE_NODE_MCP_STDIO` and `CROFFLE_NODE_MCP_ENDPOINTS` do not count here. |

An app opened from the Dock or the Start menu sees only variables set for your
whole login session.

**Files in the home folder.** Bots can read and replace your ordinary files,
personal documents included. Hidden files such as `.ssh` and `.env`, `Library`,
`AppData`, `Applications`, and other known places of keys, settings, and
programs are off limits to file actions. A key with an ordinary name, say in
Downloads, is not. [Bot import](docs/security.md#bot-import) can read
matching files from `.hermes`, `.openclaw` and `.openmanus` directly
under your home folder, and those of single OpenMausBot bots. Neither the
app nor the standalone node can share a smaller folder. Turn Files off if
needed; this does not limit Shell. If your home folder
cannot be used, the node does not start and "This computer" offers "Try again".

**Later**, return to "This computer" for the current state, "Start node"
or "Stop node". Starting it there asks for confirmation
again; stopping never does, and works while the server is out of reach. No
other device and no bot can start it. "Quit Croffle" stops it too, also when
the page does not load. "Cancel" discards edits to your choices.

**Approved** or **Pending approval** beside the node's state tells you
whether the server allows access, not whether the node is running.
Choose **Change access** to edit permissions and bots together under
**This computer**. The same form opens under **Review access** if approval
is pending, the node is waiting or the app reports different permissions
here and on the server. Choose **Apply changes** and confirm in the desktop
app's review window.

**It stays as you left it** (proposed
[ADR 0149](docs/adr/0149-desktop-node-starts-again-with-the-app.md)). Once you
have started the node, it starts by itself, without asking, whenever you open
the app. After "Stop node" it stays off, however often you open the app, until
you start it again. "Quit Croffle" alone does not turn it off for next time.

- The app does not start at login unless you [opt in on Windows](#windows-x64).
- If the node cannot start when the app opens, for example because the server is
  out of reach, it is not tried again. Choose "Start node" once the cause is
  gone.
- Opening another server from the app does not start a node there.
- A node set up in an earlier version stays off until you start it once. On a
  Mac it has to be
  [set up again](#credentials-and-settings-on-this-computer) if that version
  still used the Keychain.
- If "Stop node" shows an error, the node may start again next time; choose it
  again.

| To | Do this |
|---|---|
| Change only what the server allows | From another paired device, open the node in Settings → Connections → Nodes. This cannot start the node or override local limits. |
| Rename the node | Open "Node details" and choose "Rename". |
| Withdraw access without unpairing | In "Node details", choose "Withdraw all permissions" twice. The node returns to "Pending approval". |
| Stop sharing for good | In "Node details", choose "Revoke" twice. The app stays paired. |
| Remove the computer and its node | Revoke the device in Settings → Connections → Devices, from any paired device |
| Finish or cancel a setup that stopped halfway | Choose "Allow and start" or "Cancel setup". Review the start or removal of the unfinished node in the desktop app. |

**Apply changes** leaves a stopped node stopped and does not change whether
it starts with the app. Update both the desktop app and the server for this
option. An older app still asks to start or restart the node. If someone
changed access during your review, reopen the settings and check their
changes before trying again.

- Changing only the bots keeps the node connected and work running. It
  does not change permissions on either side.
- The checked permissions are the ones allowed **both here and on the
  server**. Changing those checkboxes sets both sides to your new selection.
  If only the server needs to change, the node may reconnect. If local
  permissions need to change, the review window warns you before restarting
  a running node. Finish work on it first.

A desktop node set up in an earlier version with another folder needs
one review before it runs again. "This computer" shows its
permissions and bots as they were and says that it will use your home folder;
that happens only after "Allow and start" (or "Allow and restart" if running)
and the confirmation. A permission
that was withdrawn on the server is not silently turned on again. Your files
stay where they are. The same review comes up if your home folder has changed.

"Disconnect" signs out the active device and removes its linked node
on the engine too. A node you set up with
`croffle pair` is separate: the app does not see, start, or stop it, and both
can run on one computer. What to watch out for is in
[docs/security.md](docs/security.md#node-in-the-desktop-app).

##### Allow the screen on a Mac

While Screen is ticked, "This computer" shows "Screen on this Mac" (proposed
[ADR 0153](docs/adr/0153-set-up-the-screen-with-the-node-on-a-mac.md) and
[ADR 0280](docs/adr/0280-cua-driver-inside-the-desktop-app.md); not
verified in the app on a real Mac). Two switches for Croffle cover all of it:

| Row | For | Needs in System Settings → Privacy & Security |
|---|---|---|
| Live view | Watching this screen from croffle | Screen & System Audio Recording for Croffle |
| Take over | Your own mouse and keyboard from another device | Accessibility for Croffle |
| Computer Use | Bots seeing and controlling the screen | Both, for Croffle |

1. For Live view and Take over, choose "Allow" and review the request in
   Croffle's separate window. This does not grant macOS access. Respond to
   any macOS prompt and turn the switch on in System Settings.
2. Come back to Croffle. The rows are checked again by themselves. Computer
   Use needs no step of its own.

You can start the node before any of this is done, and set it up later with
"Set up screen" or "Change access". "Check again" reads the current state
without prompting or taking a picture, so "Ready" doesn't prove that a
picture works.

**Used CuaDriver with an earlier version?** Croffle now uses the Cua Driver
inside the app. Allow Croffle both switches. You can turn off CuaDriver's if
no other program needs them.

| What you see | What to do |
|---|---|
| Croffle still shows access as off after "Allow" opened System Settings | Check the switch for Croffle, then choose "Check again". If the switch is on but access still shows as off, quit Croffle and open it again. |
| Access is off again after every update although the switches are on | The installed build is signed ad hoc. [Sign Mac builds](#native-app-shell-largely-unverified) with your Apple team, then remove Croffle from the lists once and allow it again. |
| Both switches are on, but a bot still can't see or control the screen | Quit Croffle and open it again |
| Part of Croffle is damaged | Reinstall Croffle. Computer Use stays off until then. |
| "Custom driver" | `CROFFLE_CUA_DRIVER` is set. Check that program's permissions yourself, or unset it to use the included driver. |
| You chose "Cancel" or "Deny" | Nothing was changed. Choose "Allow" again, or turn the switch on in System Settings. |
| Only written steps, no buttons | The app is older than this. Follow the steps, or update the app. |

**What you allow Croffle counts for everything it runs**: the live view and
taking over, bots' Computer Use, and commands that bots run through Shell.
By default bots don't ask first. To take a permission back, turn its switch
off in System Settings.

<a id="mac-app-without-cua-driver"></a>

**Builds without Cua Driver.** An earlier version, or an app run from a
checkout, uses a separate `CuaDriver.app` with two switches of its own.
Allowing Croffle does nothing for it, and the other way round.

1. Choose "Get Cua Driver". It opens
   [Cua's installation page](https://cua.ai/docs/cua-driver/quickstart)
   in your browser; croffle installs nothing. Read Cua's install script before
   you run it: it may also connect the driver to other AI apps on this Mac.
   The app has to be in `/Applications`, unmodified, and at version 0.78.0 or
   later.
2. Restart the node: "Stop node", then "Start node".
3. Choose "Check access" or "Allow" and confirm in Croffle. Turn on CuaDriver
   under both Accessibility and Screen & System Audio Recording. Cua Driver
   can take a test picture then, which croffle does not get.

| What you see | What to do |
|---|---|
| Permissions granted, but screen capture not verified | No need to grant them again. Computer Use is not ready until the driver reports a successful capture. |
| Permissions not checked | Normal while Cua Driver is not running. "Check access" opens it. |
| Cua Driver is out of date or couldn't be verified | Replace the app in `/Applications` with the current official one, then restart the node |

#### Which bots may use a node

Every bot can use an approved node unless you choose otherwise, also one
[set up in the desktop app](#share-this-computer-from-the-desktop-app)
([ADR 0143](docs/adr/0143-nodes-with-everything-on-by-default.md); how bots are
chosen is the proposed
[ADR 0117](docs/adr/0117-choose-which-bots-may-use-a-node.md)). In
Settings → Connections → Nodes, choose "Change access" or "Review access"
under "This computer". For other nodes, open the node and choose the row
under "Bots that may use it". Choose which bots to allow:

- "All" includes bots you create later.
- Without "All", only the bots you tick have access, or none. Bots you create
  later do not, even if you ticked every bot; add them yourself.
- Clearing one bot while "All" is ticked keeps the other current bots.

Under "This computer", choose "Apply changes" and confirm in the desktop
app. For other nodes, choose "Approve node" or "Save".

The choice holds for everything the node allows, from commands and files to
its browser and the MCP servers it calls. "Withdraw all permissions" and
`croffle-engine grant` leave it as it is. It also applies to commands you
type in a bot's chat. You can still manage the node and open its screen
yourself, and the [default browser](#browser-for-bots) stays open to every
bot.

This is not a sandbox. Bots allowed on the same node share its files and
desktop, and a bot without access can ask one that has it to do something
there. To approve such requests yourself, set the first bot's "Bot handoffs"
to Manual.

### Sign in to an MCP server

Some MCP servers want you to sign in. Open Settings → Integrations → MCP
servers, choose the server and then "Sign-in", or approve a bot's request
with "Approve & sign in", on a phone just
"Approve". In a browser, then choose "Continue to …" on the card to open the
provider's page. The card shows the name and address of the server you added;
the ID under "Details", on a phone the info icon, is only croffle's own
identifier for it. One sign-in serves every bot with access to the server.

| Where croffle is open | Signing in |
|---|---|
| Browser at an `https://` address, or at `localhost` on the engine's computer | Works. The provider's page opens in a new tab. |
| Browser at an `http://` address of your LAN | Not possible. Use one of the other ways. |
| App window | Works at every address the app can open. The provider's page opens in your normal web browser, on an iPhone in a Safari view over Croffle. Close it and return to Croffle afterwards. Not on Android, where the app cannot be paired yet. |
| App window installed before this feature | Not possible; approving is disabled there. Build and install the [app](#native-app-shell-largely-unverified) again, or use a browser. |

The app takes the provider's answer on your own device and passes it to the
engine, which alone keeps the sign-in. With an `http://` engine address that
last step is not encrypted, so do this only on a network you trust. Before
you sign in, check in the browser's address bar that it is the right
provider.

- **Leave the app open** until croffle shows that you are signed in; you have
  10 minutes. **On an iPhone**, stay in Croffle: if you switch to another app
  or lock the phone, the sign-in may not finish. If so, start again, or use a
  computer.
- **A bot asked for the sign-in?** It waits and goes on with your task by
  itself once you are signed in, also in Discord or Slack; you need not tell
  it. If you stopped its reply, the sign-in failed, or you started it in
  Settings, ask the bot again (proposed
  [ADR 0142](docs/adr/0142-the-ai-continues-after-an-mcp-sign-in.md)).
- **The browser did not open?** Start again in Settings.
- **Your own client ID:** in the app the callback is
  `http://127.0.0.1:<port>/api/mcp/oauth/callback` with another port each
  time, so the provider must accept any port there. If it wants one exact
  address, sign in from a browser with the callback URL that Settings shows.
  If the client ID, scopes, and callback URL do not show, open "Advanced".

Not tried with a real provider or an installed app, also not on a real iPhone
(proposed [ADR 0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md) and
[ADR 0134](docs/adr/0134-mcp-sign-in-from-the-app-window.md)). What to watch
out for is in [docs/security.md](docs/security.md#mcp-servers).

### Edit an MCP server

Open Settings → Integrations → MCP servers, choose the server and then
"Edit". You can change its name, who connects to it ("Connect from"), and its
address, or the command and arguments of a stdio server. Nothing changes until
you press "Save". Its bots stay as they are; change those under "Bot access".

- **A new address signs you out.** So does a new "Connect from". The form says
  so before you save. If the server needs it, sign in again under "Sign-in".
  Changing only the name keeps the sign-in.
- **The old sign-in ends in croffle only.** To end it at the provider too,
  revoke croffle's access there.
- **Bots use the change from their next request on.** A request to use the
  server that waits for your approval while you edit it is refused. Ask the
  bot again.
- **Two devices?** If both edit the same server, the later save counts.
- **You can also ask a bot,** for example "change the address of the Docs
  server to https://mcp.example.com/v2/mcp". It needs "Manage Croffle" and
  asks you first only while "Croffle settings" is on Manual. Asked in Discord or
  Slack, such a request waits in the app under "Channel approvals". A new address
  or "Connect from" ends the sign-in here too, but the card does not say so.

Proposed ([ADR 0273](docs/adr/0273-edit-mcp-servers.md)), and not run against
a real MCP server.

### MCP servers on your own computer: Figma and stdio

The engine usually cannot reach an MCP server that only runs on your
computer. A node there can call it instead
([ADR 0099](docs/adr/0099-mcp-servers-called-from-a-node.md) and
[ADR 0102](docs/adr/0102-stdio-commands-entered-in-the-app.md), proposed;
not run against the real Figma app or another real MCP server). You choose
who calls when you add a server, and can [change it](#edit-an-mcp-server)
later. The other one never steps in: while the
node is off, calls fail. Servers the engine calls, and signing in to them,
work as before.

Update both the engine and the node first. The node needs no MCP variables
and no restart when you add a server.

**1. Allow it.** "MCP" is preselected for a new node. To add it later,
open Settings → Connections → Nodes. Tick "MCP" under "Change access" or
"Review access" for "This computer", or switch it on on the page of another
approved node. To enter a command (stdio) in the app, the node
needs "Shell" too. The bots that will use the server also need
[access to the node](#which-bots-may-use-a-node). Or run
`dc exec engine croffle-engine grant <ID> shell,files,mcp`; the list replaces
all earlier permissions of the node, so add `screen` if it had that.

If you set `CROFFLE_NODE_SCOPES` yourself, your list replaces the default:
add `mcp` to it and restart the node once (for the background service,
[install it again](#background-service)). The node of the OLLO VM image is
started with such a list, `shell,files`.

**2. Add the server.** In Settings → Integrations → MCP servers, choose "Add
server", enter a name, and pick the node under "Connect from". Then follow
one of the parts below, choose the bots under "Bot access" ("All" also covers
bots you create later), and press "Add server". Nothing runs yet. Changing the
bots of a server later applies at once.

**Figma.** The desktop server needs the Figma desktop app and a Dev or Full
seat on a paid plan
([Figma's guide](https://developers.figma.com/docs/figma-mcp-server/local-server-installation/)).
On the node's computer, open a Design file, switch to Dev Mode with nothing
selected, and click "Enable desktop MCP server" in the "MCP server" section
of the right sidebar. In croffle keep "HTTP" and enter
`http://127.0.0.1:3845/mcp` as "Endpoint URL". Leave Figma open while bots
use it. Bots get its text answers, cut to 32 KiB, but not its images.

Any `localhost` or loopback address works this way. For a server on another
computer, list its exact URL on the node, several separated by commas, and
restart it: `CROFFLE_NODE_MCP_ENDPOINTS=http://mcp.example:8000/mcp`
(for the background service, [install it again](#background-service)).

**A stdio server.** Choose "Stdio" and fill in "Command" and "Arguments".
For example, to share one folder of a Mac that has Node.js from Homebrew:

- "Command": `npx`
- "Arguments", one per line, without quotes:

  ```text
  -y
  @modelcontextprotocol/server-filesystem
  /Users/you/Documents
  ```

Most servers show a JSON block for other apps. Copy its `command` into
"Command" and each entry of its `args` onto a line of its own; spaces are
kept. An `env` block cannot be entered.

The command is a program name or a full path. Names are looked up only in
`/opt/homebrew/bin`, `/usr/local/bin`, and the system's own directories, not
in your shell's `PATH`. Enter other programs with the full path that
`command -v <name>` prints. On Windows only `.exe` programs work, so not
`npx`.

Run the command once in Terminal first (Ctrl-C ends it): the first `npx`
start downloads the server, which can take longer than croffle waits.

- **It runs as your user**, without a shell, starting in your home folder.
  It is not confined to that folder or to the ones you name. Enter only
  programs you trust. `npx` and `uvx` run code from the internet; add a
  version to the package name to stay on one.
- **Every use starts it anew**, also when a bot only lists its tools. Both
  follow the bot's "MCP tools" approval. That is Auto unless you
  changed it, so nobody is asked; in Manual each request shows the exact
  command and arguments.
- **No secrets.** Every paired device sees the command, and other programs
  on the computer can see it while it runs. croffle refuses text it
  recognizes as a password, token, or key, but not every secret.

The program gets only a basic `PATH`, without `HOME` or your other variables.
If it needs more, enter the full path of a small script of yours that sets it
up.

Servers saved earlier as `stdio://<name>` keep working and stay in the list
([reference](docs/documents.md#through-a-node)).

| What you see | What to check |
|---|---|
| The node is greyed out under "Connect from" | "offline": start it. "MCP not allowed": step 1. "MCP not offered": update the node and the engine; if `CROFFLE_NODE_SCOPES` is set on the node, add `mcp`. |
| A bot does not see the server | It needs access to both: the server ("Bot access" in Settings → Integrations → MCP servers) and the node (the same field in Settings → Connections → Nodes). |
| "Command", "Arguments", and "Add server" are disabled for "Stdio" | The node needs Shell: step 1, and `shell` in `CROFFLE_NODE_SCOPES` if you set it. |
| The command is refused | Only the program goes into "Command", everything else into "Arguments". Leave out passwords, tokens, and keys. |
| Calls fail although the node is online | Is Figma open with its server on? Is another address listed exactly, path and final slash included? For a command: does it run in Terminal, is it in one of the directories above or entered with its full path, and does it work without your variables? With Node.js from nvm, `npx` finds no `node`: enter the full path of `node`, and the server's script as the first argument. Is Shell still allowed? |
| The server wants a sign-in | Not possible through a node. If the engine can reach the server, [edit it](#edit-an-mcp-server), set "Connect from" to "Engine", and sign in there. |

What this opens on the node is under
[MCP servers through a node](docs/security.md#mcp-servers-through-a-node).

### AI control and vision with Cua Driver

Unverified against a real Cua Driver, desktop, or model (proposed
[ADR 0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md)).
The node sends no screenshot by itself; the AI gets one only when it calls
`computer_observe`.

**In the desktop app.** Nothing to install: the Mac and Windows app includes
Cua Driver (proposed
[ADR 0280](docs/adr/0280-cua-driver-inside-the-desktop-app.md); not tried in
the app). Allow Screen for
[this computer](#share-this-computer-from-the-desktop-app) and, on a Mac,
[both switches for Croffle](#allow-the-screen-on-a-mac). The driver starts
and stops with the app's node and is updated only with the app.

The rest of this section, up to "If the AI cannot see or act", is for a node
you run yourself with `croffle`. There AI control is off unless you choose it
when you start the node.

**On a Mac with the bundle.** Nothing to install or build (proposed
[ADR 0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md);
not yet run on a real Mac). You need macOS 14 or later and the bundle for
your Mac's processor (see "Mac bundle" above):

1. Unpack it where you like and keep `croffle` and `CuaDriver.app`
   in the same folder. Leave that folder in place: the background service
   runs from it. Open Terminal in it, in your desktop
   session (not over SSH). `croffle` is not notarized by Apple, so
   macOS may block a copy you downloaded with a browser until you allow
   it in System Settings → Privacy & Security.
2. Pair: in "Add node" choose macOS and "Let AI see
   and control this Mac", copy the link, and run
   `pbpaste | ./croffle pair --computer-use`, or
   `./croffle pair --computer-use` to paste it at a prompt. This also starts
   the node in the [background](#background-service). If this Mac is already
   paired, stop a node you started yourself and run
   `./croffle daemon install --computer-use` instead; the bundle uses the
   same pairing.
3. Grant the node Screen in the app. The agent's `/nodes capabilities`
   then lists `computer` and `computer_observe`, always together.
4. The first time, Cua Driver's own window should ask for Accessibility
   and Screen Recording. Allow both for `CuaDriver` in System Settings →
   Privacy & Security. They belong to Cua Driver, not to `croffle` or your
   terminal, and are separate from the grants for the live screen ("Screen on a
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
   `croffle` with `cargo install --locked --force`. When it needs
   the app, it downloads the pinned driver release from GitHub and checks
   its SHA-256. It pairs nothing, asks for no permission, changes no
   shell profile, and uses no `sudo`. "Add node" in the app does not show
   this line.
2. Allow the driver's permissions:
   `DO_NOT_TRACK=1 /Applications/CuaDriver.app/Contents/MacOS/cua-driver permissions grant`,
   then switch on Accessibility and Screen & System Audio Recording for
   `CuaDriver.app` in System Settings → Privacy & Security. These are
   the driver's own grants, separate from the grants for the
   live screen in the app ("Screen on a Mac" below). Clicks need screen capture
   too, because coordinates come from a screenshot.
3. From a terminal in your desktop session (not over SSH), pair with
   `croffle pair --computer-use`, or if this Mac is already paired run
   `croffle daemon install --computer-use`. Either starts the node in the
   [background](#background-service).
   With no `CuaDriver.app` beside `croffle`, it uses only
   `/Applications/CuaDriver.app` and checks its signature
   (Cua AI, team `YCK386LBJ7`, `com.trycua.driver`) once at start;
   `CROFFLE_CUA_DRIVER` is ignored with `--computer-use`. Without the
   flag the node starts as before: AI control only with a
   `CROFFLE_CUA_DRIVER` you set yourself, otherwise off; the app's plain
   macOS pairing line empties it.
4. Grant the node Screen in the app, as above.

**On Linux and Windows without the desktop app (your own driver).**

1. Install [Cua Driver](https://cua.ai/docs/cua-driver/quickstart)
   (MIT) yourself as the node's user, inside its desktop session;
   croffle does not install, pin, or update it there. Read upstream's
   install script before you run it: it may also connect the driver
   straight to Claude Code or Codex on that machine, outside croffle.
   Consider `cua-driver telemetry disable`.
2. Start the node from a terminal in that desktop session with
   `CROFFLE_CUA_DRIVER` set to the driver's absolute path
   (`command -v cua-driver` prints it), for example
   `CROFFLE_CUA_DRIVER="$HOME/.local/bin/cua-driver" croffle run`.
   Keep that file writable only by you: the node runs whatever it
   names. The same still works on a Mac without `--computer-use`.
   To pair without the background service, use `croffle pair --no-daemon`.
   If the service is already there, run `croffle daemon uninstall` first.
   On Linux it can start before your desktop session and then doesn't know
   its display. On Windows you can also set the variable and run
   `croffle daemon install`.
3. Check the line `croffle run` prints at start: AI control is on
   (with the driver's path) or off with the reason: Screen not among the
   node's own scopes, `CROFFLE_CUA_DRIVER` unset or empty, a relative
   path or bare name, a missing path or one that is not a file, or a
   file that is not executable or not accessible. "On" only means the
   path is usable. The node reads the variable at start, so restart it
   after changing it.
4. Grant the node Screen in the app, as above.

**If the AI cannot see or act.**

- In the desktop app: see
  [Allow the screen on a Mac](#allow-the-screen-on-a-mac). The bot is told
  which switches Croffle needs. The points below about `CuaDriver` are for
  nodes you run yourself and for
  [builds without Cua Driver](#mac-app-without-cua-driver).
- `croffle run --computer-use` stops at start with a message (with the
  background service it is in the [log](#background-service)): it
  names the next step. The `CuaDriver.app` beside `croffle` is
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
- The AI can list windows but gets no picture of the screen: these are
  separate steps, so one can work without the other. The AI is told the
  reason where the driver names it. Cua Driver before 0.78.0: update it,
  quit and reopen it, and restart the node. A permission is missing, or
  macOS does not yet let the driver capture the screen directly, which can
  happen with both switches on: in the desktop app follow
  [these steps](#allow-the-screen-on-a-mac), elsewhere on a
  Mac run the `permissions grant` command above, and allow what macOS asks.
  The display is off: wake it. Then ask the AI again; croffle does not
  repeat a failed step by itself.
- Only `computer`, no `computer_observe`: the node or the engine
  predates AI vision. Update the engine and the node (on a Mac use a new
  bundle or `bash node/install-macos.sh`), and start it again.
- Both are listed but calls fail with another "computer use backend …":
  with the app in `/Applications` run
  `DO_NOT_TRACK=1 /Applications/CuaDriver.app/Contents/MacOS/cua-driver permissions status`
  (elsewhere `cua-driver permissions status`), allow what is missing for
  the driver, and try again. Allowing Screen Recording for `croffle` or
  your terminal does not cover the driver.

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
yourself, but an observation you type is refused (`invalid`): only the AI
can take one; use "Screen" in the chat instead. To see a picture the AI got,
open its step in the chat, such as "Checked the screen" (see "Screen" above);
a failed look has none and says "Couldn't check the screen".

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
without asking, in every turn; set the bot's "Computer use"
approval to Manual to approve each one (the card shows the request,
not the picture). A screenshot holds whatever is on screen, passwords
and tokens included: croffle's secret guard checks text only, never
images. Every paired device that shows the chat at that moment gets the
same picture. If you ask for it, the AI can also
[send a screenshot to Discord or Slack](docs/channels.md#send-a-screenshot),
where everyone in the channel sees it. Images go to Anthropic or OpenAI
under the bot's signed-in account and stay in that CLI's session files in the
account's profile directory, which archiving the chat does not remove. Codex models
without image input get a placeholder instead; with Codex's code mode
the model has to open the image itself. An image near 4 MiB may exceed
Anthropic's per-image limit; normal captures are far smaller.

### Screen on Windows

A Windows node can share the primary display with one viewer at a time
on the existing connection. No VNC server, listening port or VNC password
is needed. This is for a **person** using the app, not
[AI control](#ai-control-and-vision-with-cua-driver).

1. In the desktop app, allow **Screen** for
   [This computer](#share-this-computer-from-the-desktop-app). For a
   standalone node, include `screen` in `CROFFLE_NODE_SCOPES` before
   `croffle pair` or, if already paired, `croffle daemon install`
   (for example, `$env:CROFFLE_NODE_SCOPES = 'screen'`
   for Screen alone). In either case also grant Screen on the server.
   Leave `CROFFLE_VNC_PORT` unset.
2. Open the screen from a chat on a paired device. Someone at the
   unlocked PC must choose **Yes** within eight seconds for this stream.
   **That allows both viewing and control**, even if the viewer starts
   in preview. Decline unexpected requests. Everyone who can see the
   display can see sensitive text and notifications.
3. To send mouse and keyboard input, open the large view and choose
   **Take over**. Update the engine's web app as well as the node:
   older viewers can watch but cannot signal takeover. Hand back
   control to release held keys and buttons.
4. On the PC press **Ctrl+Alt+F8**, lock it or stop the node to end
   sharing. Hiding the desktop app is not enough. A disconnect or change
   of primary display or resolution also ends the stream. Unlock the
   computer and open the viewer again for a new approval.

The built-in view is limited to 1280 × 800 and 10 frames per second.
It needs an interactive desktop. Don't rely on controlling an elevated
window or a secure desktop. There is no audio or clipboard sharing.
With `CROFFLE_VNC_PORT` set to a valid port the node instead relays your
VNC server on `127.0.0.1`, **without the built-in approval prompt**.
Secure that server separately. An invalid value disables the view rather
than switching to built-in capture.

### Screen on a Mac

On macOS (14 or later) the node captures the main display itself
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

1. Stop a node you started yourself with Ctrl-C. The background service can
   keep running until step 5.
2. In your croffle checkout, rebuild and replace the binary:
   `MACOSX_DEPLOYMENT_TARGET=14.0 cargo install --locked --force --path node`,
   or, for AI control with the driver in `/Applications`,
   `bash node/install-macos.sh`. With the Mac bundle, unpack the new one
   instead and use its `./croffle`; nothing is built (see "AI control
   and vision with Cua Driver").
3. Unset `CROFFLE_VNC_PORT` unless you want your own VNC server (see
   below). If you set `CROFFLE_NODE_SCOPES` yourself, add `screen` to
   it or unset it.
4. In the app, make sure the node's scopes include Screen (approving a
   node preselects it; you can edit them later in Settings →
   Connections → Nodes), or run
   `dc exec engine croffle-engine grant <ID> shell,files,screen`.
5. Start it again, from a terminal in your logged-in desktop session
   (not over SSH). For the background service: `croffle daemon restart`. If it
   isn't installed yet, you changed a setting in step 3 or unpacked a new
   bundle: `croffle daemon install`, with the settings you need set and with
   `--computer-use` at the end if you use AI control.

**Permissions on first use.** The node asks macOS for nothing at start.

Each viewer checks access silently. The running node asks macOS to prompt
only the first time each permission is missing. If access is still missing
on another attempt, use System Settings → Privacy & Security. With the
[background service](#background-service), look for `croffle`. If you started
the node yourself with `croffle run`, look for the terminal app (Terminal,
iTerm2, …) instead. Grants for one don't cover the other.

- *Screen Recording* is checked when you open Screen. Without it the
  connection closes and the node logs a hint. Allow that program
  under Screen & System Audio Recording (Screen Recording on older versions).
- *Accessibility* is checked on the first input in "Take over". Without it
  nothing is sent and the screen closes. Allow the same program under
  Accessibility.

Open Screen again. If a switch is already on but access still fails, run
`croffle daemon restart`, or quit and reopen the terminal app and start the
node again. `croffle` has no developer signature, so after an update macOS may
treat it as a new program: remove the old entry and allow it again.

The grants cover everything that program runs: for `croffle` also commands
that bots run through Shell, for a terminal app everything in it. Turn them
off in the same places when you no longer need them.

**Take over versus AI control.** "Take over" is you: your mouse and
keyboard from the app, posted by the node itself. The AI agent and
`/computer` never use that path; they need Cua Driver
(`croffle pair --computer-use` with the app from the Mac bundle or
`node/install-macos.sh`, or your own `CROFFLE_CUA_DRIVER`), which
macOS asks to allow separately except in the
[desktop app](#allow-the-screen-on-a-mac), and by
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
| "The node is offline or does not offer its screen." | The node is not running, `CROFFLE_NODE_SCOPES` lacks `screen`, the binary predates this change, `CROFFLE_VNC_PORT` is set (wrong port or invalid), Screen Recording is not allowed yet (the node's log or terminal says so) or the node was not restarted after allowing it, macOS is older than 14, or the node was started outside your desktop session. |
| The screen closes on your first click or key in "Take over" | Accessibility is not allowed for `croffle` (background service) or the terminal app that started the node. |
| The AI cannot see or click | See "If the AI cannot see or act" above. For a node you run yourself, the macOS grants of the live screen do not cover Cua Driver; in the desktop app they do. |
| "Another device is viewing this screen." | One viewer per node: stop the other preview. |
| The preview ends while the Mac's display sleeps or is blanked | Expected: wake the display and open Screen again. |
| Swift bridge errors while building | Install or update Xcode; check the Swift and SDK versions above. |

### Browser for bots

The **default browser** is a service of croffle's own Compose stack for
the original workspace only. Other users can use a browser on a node
they pair. Each bot in the original workspace gets its own Chromium
there with a persistent profile, so cookies and
site data survive restarts; open tabs may not. It is not a node: you pair
and approve nothing, and it does not appear in your list of nodes. It is
separate from Screen and Cua Driver and needs no desktop (proposed
[ADR 0079](docs/adr/0079-browser-for-bots-on-a-node.md)). The image builds
for `linux/amd64` and `linux/arm64`. Read
[docs/security.md](docs/security.md#browsers-for-bots) first: where it
runs, the bot can act by default on signed-in sites without asking.

`pnpm dev` starts it by itself. Dokploy's Raw template includes it;
follow the [quick start](#quick-start) for setup and upgrades.
Ordinary Compose and `pnpm dev` have Docker apply
`deploy/browser/seccomp.json` directly.
For ordinary Docker Compose, add `-f deploy/compose.browser.yaml` to the
installation's existing `dc` helper, keeping the selected ingress file
(`compose.public.yaml` or `compose.https.yaml`, if used), project name,
environment and every other override. From the repository root:

```sh
dc config -q
dc up --build -d
```

Retain that full file list on every later command; adding a browser must
not replace HTTPS with the base plain-HTTP configuration.

**Using a prebuilt browser image instead?** Set `CROFFLE_BROWSER_IMAGE` in
`.env` to its full reference, from the same release as the engine image and
these files. With `CROFFLE_ENGINE_IMAGE` set too, replace the build command
above with:

```sh
dc pull --policy always engine browser
dc up -d --no-build
```

`up` alone never pulls either image. Unset `CROFFLE_BROWSER_IMAGE` before
switching back to local builds.

**Use it.** Ask the bot in chat to do something on the web. It opens
pages, reads them, clicks, types, chooses from lists and ticks boxes with
`/browser`, a tool only the AI has; typed by you it is ordinary text. The
same browser shows live in the chat's floating screen, which opens by
itself when the bot uses it. You can also open it with "Screen" in the
chat header; the view's menu has "Browser", in a group chat the bot, and, if a
node has a browser too, "Browser to view" with it and "Default browser". Press
the bot's face in the view for that menu. When the bot opens an
address that one of its tabs already shows, it goes back to that tab as it
is instead of loading the page again (proposed
[ADR 0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md)).
The view starts view-only. In the large view, "Take control" waits for the
bot's current step and then gives you the mouse and keyboard, while the
bot's browser actions wait. The address field, new tabs, closing tabs, and "Open
keyboard" for typing on a phone work then too; other tabs you can look at any
time without moving the bot. The small view is only for watching.
A tab that a chat uses shows the bot's face and the chat's title, with a dot
while the bot works in it. The view shows the tab of the open chat first. If you
choose another one, it stays there until you go back or make the view small.
Chats with the same bot each work in a tab of their own and take turns. If one
is busy for over 10 seconds, the bot in the other is told to try again.
"Return control" or Shift+Esc gives the browser back, as does minimizing,
switching, stopping, or closing the view.

**Live picture.** The view follows the page as it changes, at up to about 30
pictures per second, also while a page loads or the bot works. A slow
connection gets fewer pictures, but always the latest. After you open or switch
a page, clicks wait until you see it (proposed
[ADR 0305](docs/adr/0305-real-time-live-browser-view.md)).

**A proxy for one bot.** In Settings → Bot settings, choose the bot and enter an
address under "Browser proxy", such as `http://proxy.example.com:8080`, and the
user name and password if it needs them. `http`, `https` and `socks5` work;
`socks5` only without a password. Left empty, the browser connects directly. Only
this bot's browser uses it, on a node too. A change applies the next time the
browser starts, which is after 10 minutes without use. If the proxy does not
answer, pages don't open; the bot never goes around it. The browser service and
nodes need this version: older ones refuse to work for a bot with a proxy
(proposed [ADR 0405](docs/adr/0405-a-browser-proxy-per-bot.md); see
[what the proxy sees](docs/security.md#browser-proxy)).

**Unused views end.** After 10 minutes in which neither the bot nor a person did
anything in the browser, the view ends on every device. The small one closes;
the large one says so and offers "Reconnect". Only watching doesn't count. If
you had control, the bot gets it back. When the bot uses its browser again, the
view opens as before (proposed
[ADR 0310](docs/adr/0310-end-unused-live-browser-views.md)).

**Zoom.** While you have control and the picture has the focus (click it
once), ⌘ or Ctrl with `+` and `-` zooms the page between 50 and 200 %, and
with `0` back to 100 %. This changes the page's real resolution: zoomed out,
more of the page fits. It applies to all tabs. Once the bot looks at its
browser again, it is back at 100 %. Anywhere else your browser keeps these
keys. Phones have no control for it (proposed
[ADR 0296](docs/adr/0296-zoom-in-the-live-browser-view.md)).

**What the bot sees.** With "Computer use" on Auto, each action that worked
shows the bot the page or what changed on it, so page text goes to your AI
provider after every action. It can also send up to ten steps at once, for
example to fill in a form, and then doesn't look in between. If such a run
stops early, the steps before stay done, and the last one may have gone
through. On Manual the bot sees a page only after you approve a look, and
sends one action at a time (proposed
[ADR 0261](docs/adr/0261-browser-answers-that-show-the-page.md)).

**Scripts.** For longer work, such as a list over many pages, a bot on Auto can
send one short program that does up to 100 actions, reads in between and
decides by itself. Every bot has this; there is no setting. The chat shows it
as "Ran a browser script". It stops when you take control or press Stop, on
Manual, and after about a minute. What it did until then stays done. To approve
each action instead, set "Computer use" to Manual (proposed
[ADR 0325](docs/adr/0325-browser-scripts-in-one-call.md)).

croffle doesn't filter page text: **an API key or token on a page the bot
reads goes to your AI provider too** (proposed
[ADR 0272](docs/adr/0272-masked-secrets-and-one-time-codes-in-chat.md)). Only
[passwords that croffle filled in](#after-a-fill) are masked.

**Signing in.** In the default browser, ask the bot to sign in: it uses a
[secure form](#vault-and-secure-forms) for supported sites. Otherwise, over
HTTPS, make the view large, take control and sign in yourself. Other paired
devices can see the page. Never send passwords in chat; a
[one-time code](#one-time-codes-in-chat) can go there.
**Google may refuse this browser**, also when you sign in yourself; no
sign-in there has been shown to work. For Gmail, Calendar and Drive use
[Integrations](#integrations-composio) instead. One-call sign-in was tested
only on a local test site with a stored login. Real sites, one-time codes,
the form that asks you, and live 1Password and Dashlane logins are untested.

**Approvals.** Every ordinary browser action, looking included, belongs to
the bot's "Computer use" approval: Auto by default, or one card per action
with Manual. A card leaves out typed text and the query of an address.
This also applies to [protected default browsers](#vault-and-secure-forms).
On Auto, the bot can open pages, click, type and scroll without asking,
including on sites where you're already signed in. Switching to Auto
doesn't approve pending cards or grant access to Vault items.

**Desktop shown to sites.** Set `CROFFLE_BROWSER_PLATFORM` to `linux`,
`windows` or `macos` in the stack's environment (for `pnpm dev`, in your
shell). The default is `linux`. User agent,
`navigator.platform` and client hints then name the same desktop (proposed
[ADR 0262](docs/adr/0262-one-desktop-identity-for-the-browser.md)). It is
still Chromium on Linux, so only `linux` holds in every place a site can
look. **With `windows` and `macos`, "are you human" checks can fail however
often you solve them yourself**: choose one only for a site that turns Linux
away (proposed
[ADR 0299](docs/adr/0299-the-default-browser-says-linux-everywhere.md)).
Only its automation flag, `navigator.webdriver`, is
off (proposed [ADR 0269](docs/adr/0269-one-call-sign-in-and-no-automation-flag.md)):
sites can still tell that it is automated and may refuse it. With another
value the browser doesn't start.

**Limits.** Only `http` and `https` pages; no uploads, downloads, local
files or scripts from the bot; no sound. A browser
closes after 10 minutes without use, counted from the end of an open view;
its profile stays, its open tabs may not. A site can still end a sign-in on
its own.

**Update local builds.** After updating croffle, rebuild both images with
`dc up --build -d`; the engine and the browser belong together. If only
the engine is new, bots get no page after an action and must look
themselves, long pages are cut, most new actions fail, and the bot has to
sign in field by field. If only the browser is new, snapshots of pages with
fields to fill fail. [Zoom](docs/adr/0296-zoom-in-the-live-browser-view.md)
needs both; with an older one the view says "The browser could not do that."
With an older browser the [live picture](docs/adr/0305-real-time-live-browser-view.md)
is slower, about 10 per second, and stops while a page loads. With one from
before [ADR 0367](docs/adr/0367-a-new-browser-view.md) you see other tabs only
in control, and a phone's cards have no pictures.
A browser service from before the
[masking](#after-a-fill) still hides a page after a secure fill, as does the
image pinned in the Dokploy template. A node that offers a browser needs the
same update, though secure forms never use it. Chromium
comes from Debian and is not pinned, so also rebuild it regularly for
security updates: `dc build --no-cache --pull browser`, then `dc up -d`.
With a prebuilt image, pull a newer one instead.

**Stored data.** The volume `browser-profiles` holds the profiles with
their sign-ins; treat it as a secret. `dc down --volumes` deletes it
together with the rest of the stack's data.

**A browser on a node.** A Linux or macOS node you run yourself can offer
the bots another browser, on that computer. Install agent-browser 0.45.0
and Chrome or Chromium there, list `browser` in `CROFFLE_NODE_SCOPES`, and
set `CROFFLE_AGENT_BROWSER` to the program and `CROFFLE_BROWSER_PROFILES`
to a private directory, both absolute; `AGENT_BROWSER_EXECUTABLE_PATH`
names the browser. For the background service, set them before pairing or
[install it again](#background-service). Then allow Browser for that node
in Settings → Connections → Nodes, where it is preselected for a new node, or with
`croffle-engine grant`. Only bots with
[access to that node](#which-bots-may-use-a-node) can use it, and only when
they name the node, as in `/browser@3`; tell the bot which browser you want.
The two have separate tabs and sign-ins, and neither replaces the other when
it is unavailable.
Prefer the default browser: there it is apart from your own files.

| What you see | What to check |
|---|---|
| Dokploy asks for a host seccomp file or `setpriv` can't load the filter | Replace the entire [Raw file](deploy/dokploy/compose.yaml), remove the old `CROFFLE_BROWSER_IMAGE` override and redeploy. Keep the filter and Chromium sandbox enabled. |
| "The browser service is not running." | In Dokploy, check `browser` logs and that `engine` and `browser` mount the same `browser-socket` volume at `/cache/croffle-browser`. For local Compose, pass `deploy/compose.browser.yaml`, then check `dc ps browser` and `dc logs browser`; with `pnpm dev`, its output says whether the browser started. |
| "The node allowed to use Browser does not offer one." | Besides the service above: `CROFFLE_NODE_SCOPES` on that node lacks `browser`, or the paths it needs are not set. |
| "No node allowed to use Browser is online." | Besides the service above: that node is not running or not connected. |
| The view never shows a page | Chromium may not start where the host forbids unprivileged user namespaces, which its sandbox needs. |
| Cloudflare or another "are you human" check keeps failing, also when you take control and solve it | Set `CROFFLE_BROWSER_PLATFORM` to `linux` and redeploy the browser. Then open Cloudflare's [Turnstile Troubleshooter](https://debug.challenges.cloudflare.com/) in the bot's browser, take control and solve the check there. If it passes there but not on your site, that site wants more. If it fails there too, the server's network address may be the reason. croffle doesn't get around such checks, and Cloudflare [doesn't support automated browsers](https://developers.cloudflare.com/cloudflare-challenges/reference/supported-browsers/). Use an [integration](#integrations-composio) or the service's API, your own browser on a [computer the bot may use](#share-this-computer-from-the-desktop-app), or run the browser on [a node](#browser-for-bots) in another network. |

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
`sudo croffle-node-session run`. This VM wrapper runs `croffle`
as the unprivileged node user and installs no background service. The
engine listens on loopback only;
reach it through an SSH tunnel or a trusted LAN address. The bundle ships
the corresponding source of the AGPL engine and one local engine image
shared by both services, without vendor CLIs. First boot sets
all CLI install flags to `0` in
`/etc/croffle/engine.env`, so there are no CLI downloads or AI replies.
This does not disable outbound networking. Building and booting the
image have not been tested.

See [docs/quality.md](docs/quality.md) for every gate and
[ADR 0014](docs/adr/0014-m1-workspace-and-tooling.md) for the workspace and
tooling defaults.

## Coding workers

Upgrade the engine (migration `0210`), clients and node together. The bot's
`/acp` tool is optional. The app shows the work above the message field and in
the window beside the chat, where you approve, answer and stop. An older client
can't, so update it before you enable the tool.

On the node, use a dedicated OS account and trusted projects. Install Node.js
22 or newer and `npm install -g @agentclientprotocol/claude-agent-acp@0.120.1`.
Sign into Claude Code locally as that user. Set `CROFFLE_CLAUDE_AGENT_ACP`
in the node service environment to the absolute path of the adapter executable
(`claude-agent-acp`). For the installed service run `croffle daemon install`
again with that setting (restart alone keeps the old environment). For
`croffle run`, relaunch it. Grant the bot shell and files.
Use an existing folder relative to that user's home. The folder is a working
directory, not a sandbox. Work may incur provider charges. After an interruption,
inspect the files before starting another session. See [security](docs/security.md#coding-workers).

## Documentation

- [CONTEXT.md](CONTEXT.md) — project context, glossary, and open questions.
- [docs/README.md](docs/README.md) — documentation index and architecture
  decision records.
- [docs/documents.md](docs/documents.md) — bot profiles and memories,
  document APIs, agent tools, search, embeddings and automatic learning.

## Contributing

External contributions are not accepted yet. See
[ADR 0010](docs/adr/0010-licensing-and-contributions.md) for the planned
contribution policy.

## Security

To report a vulnerability, see [SECURITY.md](SECURITY.md).

## License

The engine is licensed under AGPL-3.0-or-later (see [LICENSE](LICENSE)); the
root license also covers `proto/` and `web/`. The node implements the
node wire format independently and links no root-licensed code. The
standalone CLI and the engine's channel-only helper share an Apache-2.0
channel client in `node/channel/`. The `node/` and `image/` directories
carry their own Apache-2.0 licenses
([node/LICENSE](node/LICENSE), [image/LICENSE](image/LICENSE)). Cua Driver
is a separate MIT program (Copyright (c) 2025 Cua AI, Inc.) that the node
runs as its own process and never links. On Linux croffle does not ship it.
The desktop app for Mac and Windows x64 includes the unmodified `cua-driver`
program of the release below, with its two notice files in the app's
`licenses/cua-driver/`. On macOS the Mac bundle built by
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
[ADR 0069](docs/adr/0069-cua-driver-bundled-with-the-macos-node.md),
[ADR 0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md), and
[ADR 0280](docs/adr/0280-cua-driver-inside-the-desktop-app.md).
