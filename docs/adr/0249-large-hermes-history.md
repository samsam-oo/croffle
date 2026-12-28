# 0249 — Preview large Hermes history

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending)
- Amends [0206](0206-import-chat-history-and-read-from-a-node.md) items
  1 and 2, [0215](0215-detect-local-bots-on-desktop.md) and
  [0233](0233-node-home-and-bot-import.md) item 3 for large Hermes
  databases only.
- Amended by [0250](0250-hermes-write-ahead-log.md) (proposed) for
  journal handling and compact previews of small databases with a WAL.

## Context

A Hermes `state.db` can grow beyond the 64 MiB preview limit even when
recent conversations would fit. Loading history then fails before the
user can choose chats. The database can also contain sensitive data
unrelated to the conversations.

## Decision

1. Keep discovery separate from loading. Only with **Include chat history**
   on, a named node or a confirmed, detected **Local** desktop installation
   prepares a compact preview for `state.db` over 64 MiB through 8 GiB.
   Use the same read-only operation on both. Read the already opened,
   link-checked file, not a path reopened by SQLite. Require a checkpointed
   database and check for active journals before and after reading.
2. Build a fresh in-memory SQLite database with only the session and
   message fields needed for review. Prefer recent whole conversations,
   up to 512 chats, 50,000 messages and 64 MiB. Signal omissions with
   `croffle_preview_truncated` only when needed. The reader checks the
   name in `sqlite_schema`, never queries that table. Keep parsing and
   selection on the reviewing device.
3. For a named node, issue a short-lived opaque snapshot identifier with
   the compact size in the [manifest](../documents.md#import-api). Read
   chunks of that same in-memory preview through `read_bot_import_chunk`,
   including for visible exports. Recheck access on each request. Keep
   one preview per Files root until the final chunk, a failed access
   recheck, replacement or five minutes of inactivity. Expiry requires
   a new listing. This isn't a grant of Files access.
4. Keep whole-file reads up to 64 MiB, the manual picker and drop limit,
   ordinary file tools and all transfer budgets unchanged. Creation with
   chats still accepts at most 32 MiB of selected JSON.

## Alternatives considered

- Raise the raw limit: exposes unrelated data and makes the engine and
  reviewing device handle potentially gigabytes for one preview.
- Rebuild for every chunk: repeats work and risks mixing different
  versions of a conversation in one download.

## Consequences

Update and restart the engine and node, or update the desktop app for
Local detection. The source computer does extra work and holds private
content in memory. Even a compact preview can expose secrets in raw
messages before selection. A journal check doesn't make a live database
safe to copy. Stop Hermes cleanly first. Older or very large chats may
need a separate export. See [Hermes history](../documents.md#hermes-history)
and [Bot import](../security.md#bot-import).

## Open questions

None yet.
