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
Milestone M2 adds the engine core: pairing and device keys, one shared
conversation per engine over a WebSocket, chat through an AI adapter, and
approval of risky `/run`, `/write`, and `/read` actions. Milestone M3 adds
self-hosted nodes: a `croffle-node` program you pair and start yourself,
per-node scopes, shell, file, and Computer Use actions, a screen relay, a
checksum-verified installer, and a VM image definition. The web shell is
not connected to the engine yet, and nothing has been tested on a real
desktop or VM. Most documents in this repository describe agreed
directions, not existing features; see
[CONTEXT.md](CONTEXT.md#current-status),
[ADR 0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md), and
[ADR 0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md).

## Quick start

Requirements: Rust 1.99.1, Node 24, pnpm 12.14.0, PostgreSQL server binaries
(`initdb`, `pg_ctl`) for tests, and Docker Compose for the local stack.

```sh
pnpm install --frozen-lockfile    # web dependencies
pnpm quality                      # every gate (bash scripts/quality.sh)
pnpm --dir web dev                # static web shell (Vite dev server)
DATABASE_URL='postgres://<USER>:<PASSWORD>@localhost/<DB>' \
  cargo run -p croffle-engine     # engine on 127.0.0.1:3000, GET /healthz
```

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

By default only Caddy is published, as plain HTTP on `127.0.0.1:8080`. To
use it from other devices on a trusted LAN, set `CROFFLE_BIND_ADDR` in
`.env` to the host's LAN interface address (`<LAN_IP>`); never `0.0.0.0`.
The engine admits only loopback, private, ULA, and link-local client
addresses; `CROFFLE_ALLOW_PUBLIC=1` turns that off and is risky. Traffic is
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
minutes; a client posts the token to `POST /api/pair` and receives its
device key, then authenticates `GET /ws` and `/api/bots` with it. No client
for this flow ships yet. The engine uses the `echo` adapter unless
`CROFFLE_AI` is `codex` or `claude`; those need a private build with the
CLI and network egress (below).

Validate the Compose file without starting it:
`docker compose --env-file .env.example -f deploy/compose.yaml config --quiet`.
`docker compose config` and `docker inspect` print the secrets from `.env`;
do not share their output.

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
croffle-node pair          # paste the link on stdin; prints the node <ID>
dc exec engine croffle-engine grant <ID> shell,files   # or: none
CROFFLE_NODE_ROOT="$HOME/croffle-work" croffle-node run   # foreground; Ctrl-C stops
```

A paired node is pending until a device approves it with
`POST /api/nodes/{id}/scopes` `{"scopes":0..7}` (1 `shell`, 2 `files`,
4 `screen`) or the operator runs `croffle-engine grant`; no app for this
ships yet. The node also limits itself with `CROFFLE_NODE_SCOPES`
(default `shell,files`; add `screen` explicitly). In chat, `/run`,
`/read`, `/write`, and `/computer` go to the only eligible node or to
`@<node-id>`, for example `/run@2 ls`. Plain `http` links are for a
trusted LAN only; elsewhere use `https`.

Screen (optional, unverified on real desktops): set `CROFFLE_VNC_PORT` to
a VNC server listening on the node's `127.0.0.1` for the live relay
(`GET /api/nodes/{id}/screen`; the viewer is not built yet), and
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
