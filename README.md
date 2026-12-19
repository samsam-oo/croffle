# croffle
Open-source bot platform: one engine, many computer-use nodes

croffle is a single-user bot platform built around one main engine that you
talk to, plus any number of nodes — computers the engine controls through
Computer Use. The core feature is watching each bot's browser or screen live
inside the app. You can self-host it or run it on OLLO cloud VMs.

## Status

Pre-alpha. Milestone M1, the foundation for the first demo, is a runnable
skeleton only: an engine with a `/healthz` endpoint backed by PostgreSQL, a
minimal offline node binary, a small protobuf schema with Rust and
TypeScript codegen, a static web shell with light and dark themes, a local
Docker Compose stack, and one quality runner. There is no chat, bot, node
control, pairing, or authentication yet. Most documents in this repository
describe agreed directions, not existing features; see
[CONTEXT.md](CONTEXT.md#current-status).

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

Local Docker Compose stack (engine, PostgreSQL, Caddy). Put random,
URL-safe values (for example `openssl rand -hex 32`) into a local `.env`,
which is never committed:

```sh
cp .env.example .env              # then replace both placeholder values
docker compose --env-file .env -f deploy/compose.yaml up --build
curl -k https://localhost:8443/healthz
docker compose --env-file .env -f deploy/compose.yaml down   # -v deletes data
```

Only `https://localhost:8443` on loopback is published, with a certificate
from Caddy's internal local CA, so `curl -k` or the exported local root
certificate is needed. Validate the Compose file without starting it:
`docker compose --env-file .env.example -f deploy/compose.yaml config --quiet`.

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
