# 0417 — Resume a bot's provider session within one room

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner (reuse and isolation); lifecycle drafted here

## Context

The hidden chat of a room and bot survives a restart, but each question used
to start a new provider thread. Reusing a thread can save provider work and
also keeps earlier inputs, tool results and untrusted conversation in scope.

## Decision

Only a turn answering a question may resume its workspace, room and bot's
previous thread. Migration 0218 adds a nullable pointer on `people_sessions`.
Do not share pointers with ordinary chats, schedules, reviews or delegation.
Every turn still receives the current question, audience and bounded context.
This does not enable memory writes, learning or recall across chats.

Consume the pointer under the hidden chat lease before running the CLI.
Require the previous reply in this room and unchanged audience, permissions,
title, edit and deletion history, account profile and model. Save a replacement
only for a checked reply without native compaction. A cancelled or failed
attempt or [owner request](0437-ask-the-owner-by-tool.md) leaves none. Retry
a missing or overfull session cold only before effects or live output.

## Alternatives considered

Sharing a bot-wide session could disclose other chats. Keeping a pointer
until success could resume a thread containing a rejected answer or draft.

## Consequences

Existing rooms start cold after upgrade. A restart after a completed turn
can resume. Invalidating a pointer is not erasure from a CLI profile, a
backup or the provider. Protect those like other private chat data. No real
provider latency improvement has been measured.

## Open questions

None yet.
