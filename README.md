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
approval of risky `/run`, `/write`, and `/read` actions. There are no nodes
yet, so no action is executed, and the web shell is not connected to the
engine. Most documents in this repository describe agreed directions, not
existing features; see [CONTEXT.md](CONTEXT.md#current-status) and
[ADR 0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md).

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
`CROFFLE_AI` is `codex` or `claude`; those need an operator-built image
with the CLI and network egress (see
[docs/security.md](docs/security.md#implementation-boundaries)).

Validate the Compose file without starting it:
`docker compose --env-file .env.example -f deploy/compose.yaml config --quiet`.
`docker compose config` and `docker inspect` print the secrets from `.env`;
do not share their output.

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
the node. The `node/` directory carries its own Apache-2.0 license
([node/LICENSE](node/LICENSE)), and `image/` will when it is created. See
[docs/adr/0010-licensing-and-contributions.md](docs/adr/0010-licensing-and-contributions.md).
