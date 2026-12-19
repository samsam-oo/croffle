# 0004 — Database

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner

## Context

The engine persists the append-only event log, bots, memory, routines, and
account metadata (see [0003](0003-transport-and-wire-format.md)). Clients
replay the log by cursor and also receive live events.

The engine must support rolling updates, where an old and a new engine
container briefly run against the same data. The engine runs under Docker
Compose (see [0002](0002-engine-runtime.md)).

Nothing described here is implemented yet.

## Decision

- **PostgreSQL** is the database, run as a container in the Compose stack.
- **No Redis.** Live fan-out to subscribers uses an **in-process broadcast**
  inside the engine.
- The database is used for durable storage and for **replay by cursor**.

## Alternatives considered

- **SQLite**: simpler to operate and embed, but rejected because it cannot
  support rolling updates with two engine processes sharing the data.
- **Redis** for pub/sub fan-out: rejected in favor of in-process broadcast. A
  likely reason (not owner-stated) is that a single engine does not need an
  external broker and avoids another service to run and secure.

## Consequences

- One more container in the Compose stack, with its own volume, upgrades, and
  resource use.
- In-process fan-out only reaches subscribers connected to the same engine
  process. During a rolling update, clients on the old process must reconnect
  and resume by cursor.
- Clients must handle the boundary between replayed and live events without
  gaps or duplicates.
- Backups of the database are the OLLO platform's concern and out of scope for
  this repository. Backup guidance for self-hosters outside OLLO is not
  decided.

## Open questions

- PostgreSQL major-version upgrade procedure for existing installations.
