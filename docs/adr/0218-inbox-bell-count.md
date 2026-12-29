# 0218 — Inbox bell count

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details proposed)
- Supersedes only the unread dot in [0172](0172-personal-inbox.md) item 1.
- Amended in part by [0327](0327-the-inbox-beside-the-chat.md) (proposed): on
  wide screens the bell also closes the Inbox it opened. The count stays.

## Context

A dot doesn't tell you how many unread Inbox items you have.

## Decision

On the wide rail and mobile bottom bar, show the pending count on the
Inbox bell. Only when nothing is pending, show the unread Inbox item
count instead. Each unread group counts once, not once per message.
Hide zero, show 1–98 exactly and show **99+** from 99 up. Keep the full
count in the accessible description.

## Alternatives considered

Adding unread and pending counts could count the same request twice.

## Consequences

Reading a request doesn't clear it. Chats and app icons still count
unread messages separately.

## Open questions

None yet.
