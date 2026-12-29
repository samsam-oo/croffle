# 0184 — Inbox ideas and chat blockers

- Status: proposed
- Account choice previews superseded by
  [0235](0235-use-assigned-app-accounts-by-id.md) (proposed).
- The look of the Ideas row amended by
  [0327](0327-the-inbox-beside-the-chat.md) (proposed); its place stays.
- Date: 2026-12-26
- Deciders: project owner (direction agreed, details proposed)
- Supersedes [0181](0181-ideas-in-the-chat-list.md) for placement only.
  Extends [0172](0172-personal-inbox.md).

## Context

A bot can keep working without a decision on a Dream idea. A bot waiting
for permission, an answer or an account choice cannot.

## Decision

Show [Ideas](../documents.md#ideas) only in **Inbox → All** with **Unread
only** off, after **Needs attention** and before recent activity. Keep
review grouped by bot, the same explicit actions and confirmations, the
24-hour limit and access from each bot's profile and settings. Ideas send
no alerts and add no badge, read marks, unread count or pending count.

Above **Pinned** in the chat list, show at most one compact preview that
opens a pending approval, bot question or connected-account choice. Prefer
unread items, then the newest within each group. Reading a request does
not resolve it. Never use this space for replies, failures, mentions,
friend requests or ideas.

## Alternatives considered

Showing every pending Inbox item would let a friend request or a failure
displace a decision that a bot is waiting for.

## Consequences

The chat list stays short. People may miss an idea before it expires.
Inbox still shows the other requests. Neither change needs a new API.

## Open questions

None yet.
