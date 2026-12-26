# 0173 — Focus when switching chats

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner
- Amends [0027](0027-conversation-first-workspace.md) item 3 only for
  initial focus after a mouse click.

## Context

The user asked to start typing immediately after clicking another chat,
while treating keyboard navigation separately.

## Decision

A mouse click on another chat in the list, including a pinned chat, search
result or shared chat, focuses its writable message box at the end of any
draft without scrolling the page. This applies at any window width.
Keyboard and touch keep their usual focus, on "Back to chats" in the
narrow layout.

## Alternatives considered

Focusing the box on every switch would interrupt keyboard navigation and
could bring up the on-screen keyboard when someone taps a chat to read it.

## Consequences

Only the click moves focus, not later updates or browser history. New chat
and returning to the list are unchanged.

## Open questions

None yet.
