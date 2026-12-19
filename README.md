# croffle
Open-source bot platform: one engine, many computer-use nodes

croffle is a single-user bot platform built around one main engine that you
talk to, plus any number of nodes — computers the engine controls through
Computer Use. The core feature is watching each bot's browser or screen live
inside the app. You can self-host it or run it on OLLO cloud VMs.

## Status

Pre-alpha, design phase — nothing is implemented yet. The documents in this
repository describe agreed directions, not existing features.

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

The engine is licensed under AGPL-3.0 (see [LICENSE](LICENSE)). The `node/`
and `image/` directories will carry their own Apache-2.0 LICENSE files when
they are created. See
[docs/adr/0010-licensing-and-contributions.md](docs/adr/0010-licensing-and-contributions.md).
