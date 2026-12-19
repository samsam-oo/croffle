# 0003 — Transport and wire format

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner

## Context

The engine talks to two kinds of peers: client apps (see
[0005](0005-client-app-and-ui-stack.md)) and nodes (see
[0001](0001-product-scope-and-architecture.md)). Both need low-latency,
bidirectional streams. Clients disconnect often (mobile, sleep, network
changes) and must catch up without missing or duplicating events.

Model output arrives as many small token deltas. Storing each delta as its own
row would inflate the log without adding value.

Nothing described here is implemented yet.

## Decision

- Transport is **WebSocket** using **binary frames**.
- Messages are encoded with **protobuf**.
- State is modeled as an **append-only event log**. Clients subscribe to
  **resumable streams** identified by a cursor and resume from their last
  cursor after reconnecting.
- The app is a **view of the log**: what the UI shows is derived from events,
  not from separate mutable state.
- A **single writer** appends events. This avoids gaps where sequence numbers
  are assigned in a different order than transactions commit, which would let
  a reader skip an event that commits later with a lower sequence number.
- **Token deltas are coalesced** before they are stored.

## Alternatives considered

- JSON text frames: not evaluated in depth; protobuf binary frames were chosen
  for size and schema evolution.
- Server-Sent Events or plain HTTP polling: not evaluated in depth; they do not
  give a single bidirectional channel for both clients and nodes.
- Multiple concurrent writers with database sequences: rejected because of the
  sequence-versus-commit-order gap described above.

## Consequences

- A shared protobuf schema becomes the contract between engine, nodes, and
  clients; schema changes must stay backward compatible.
- Binary frames are harder to inspect by hand; debugging tools for decoding
  frames will be needed.
- The single writer is a throughput ceiling and must stay cheap per event.
- Replay by cursor is served from the database, while live fan-out is
  in-process (see [0004](0004-database.md)).
- Coalescing means the stored log is not a byte-exact record of streamed
  deltas; the final content is preserved.

## Open questions

- Coalescing window and flush rules for token deltas.
- Cursor format and retention policy for old events.
- Whether live subscribers receive uncoalesced deltas or only the coalesced
  events.
