# 0169 — Unread messages on folders

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (pending)
- Supersedes only the folder count in [0126](0126-chat-list-and-live-viewer-controls.md), item 3.
- Owner direction, 2026-12-29: folders show only the number of unread
  messages, never how many chats they hold. This also holds for the folder
  cards of [0300](0300-calm-floating-chat-layout.md) (proposed).

## Context

The user suggested showing only unread messages on a folder. The number of
chats inside says nothing about whether there is anything new to read.

## Decision

With Compact Mode on or off, an open or closed folder shows one badge:
the sum of unread messages in the chats listed inside it. Pinned chats
listed separately and archived chats do not contribute. At zero there is
no badge or count. Above 99 the badge reads “99+”; the folder's accessible
description gives the exact total as “N unread”.

## Alternatives considered

Counting chats with unread messages would give the same number for one
new message and several in the same chat.

## Consequences

Opening a folder reveals its chats without marking them read. Chat badges
and the unread rules in [0103](0103-compact-mode-for-the-chat-list.md),
item 7, stay the same.

## Open questions

Whether the owner accepts this change.
