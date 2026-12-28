# 0250 — Read stable Hermes write-ahead logs

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending)
- Amends [0249](0249-large-hermes-history.md) items 1 and 4.

## Context

SQLite can retain a write-ahead log (WAL) after Hermes stops. Rejecting
any nonempty journal blocks valid imports. Reading `state.db` alone can
omit committed messages, even when the database fits the transfer limit.

## Decision

1. For history on a named node or confirmed, detected desktop **Local**
   bot, read `state.db` up to 8 GiB with its stable `state.db-wal` up to
   512 MiB. A nonempty WAL or a nonempty PERSIST rollback journal that
   SQLite invalidated by zeroing its header requires the same compact
   preview as a database over 64 MiB. Include committed changes only.
   Keep snapshot, transfer
   and creation limits unchanged.
2. Check only `state.db-wal` and `state.db-journal` beside the authorized
   database. Use read-only handles. No SQLite path reopens, shared-memory
   file access, temporary files, source changes or sidecar transfers.
3. Reject unsafe, incomplete, corrupt or oversized logs and rollback
   journals that may require recovery. Recheck stability around preview
   creation, on every snapshot chunk and after raw reads. Fail on changes;
   never retry without the log. An idle open connection alone is fine.
4. Manual selection and drop still require a standalone checkpointed
   database up to 64 MiB. They cannot establish which files belong together.

## Alternatives considered

- Checkpoint the source: modifies the user's database.
- Transfer the log: exposes unrelated data and requires the reviewing
  device to reconcile separate files.

## Consequences

A small database with a WAL now gets the same recent-chat selection as a
large one. Stability checks aren't locks or process detection. A journal
error may persist after shutdown. See [Hermes history](../documents.md#hermes-history)
for backup and export options.

## Open questions

None yet.
