# 0003 — Transport and wire format

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner
- Note (2026-12-20): the proposed
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 8
  drafts answers to two open questions below: deltas are coalesced into
  stored `ai_delta` events of at most 16 KiB each, and live subscribers
  receive those stored events, not uncoalesced deltas. The final reply
  is preserved exactly across `assistant_part` and `assistant` events.
- Note (2026-12-26): [0159](0159-independent-accounts.md) (proposed)
  adds a different peer: another person's engine. Shared rooms use JSON
  over HTTP with polling, including in the app, not access to this log or
  its WebSocket. App chat streams and node connections stay as below.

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

- JSON text frames: not evaluated in depth. Likely advantages of protobuf
  binary frames are size and schema evolution (not owner-stated reasons).
- Server-Sent Events or plain HTTP polling: not evaluated in depth. They do not
  give a single bidirectional channel for both clients and nodes (not an
  owner-stated reason).
- Multiple concurrent writers with database sequences: rejected because of the
  sequence-versus-commit-order gap described above.

## Consequences

- A shared protobuf schema becomes the contract between engine, nodes, and
  clients. Likely implication (not decided): schema changes stay backward
  compatible.
- Binary frames are harder to inspect by hand. Likely implication (not
  decided): tooling for decoding frames.
- The single writer is a throughput ceiling, so work per appended event
  affects overall throughput.
- Replay by cursor is served from the database, while live fan-out is
  in-process (see [0004](0004-database.md)).
- Coalescing means the stored log is not a byte-exact record of streamed
  deltas. Likely intent (not decided): the final content is preserved.

## Open questions

- Coalescing window and flush rules for token deltas.
- Cursor format and retention policy for old events.
- Whether live subscribers receive uncoalesced deltas or only the coalesced
  events.
- Schema compatibility and versioning policy for the protobuf contract.
