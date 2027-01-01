# 0429 — Review and forget individual remembered answers

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner (direction); RPC and storage details proposed

## Context

The owner wants to see what a bot remembers and remove one answer without
losing the others. [0178](0178-question-cards-and-remembered-preferences.md)
only offered clearing the bot's whole set.

## Decision

Let the same active paired devices list a bot's saved preferences newest
first and delete one save. Return the question, answer, time and an openable
source chat when known. Withhold suspected secrets. Use an opaque save ID as
the page cursor and deletion target, so a stale retry cannot delete a new
answer. Notify other devices to refresh without broadcasting the answer.

## Alternatives considered

Using a list position would let a simultaneous save shift the deletion to
another answer. Matching just the question would also delete replacements.

## Consequences

[RPC](../rpc.md) and migration `0220` implement the engine part. Earlier
saves lack a source. Removing a preference changes subsequent context, not
history, backups or a provider's existing session. The screen is separate.

## Open questions

None yet.
