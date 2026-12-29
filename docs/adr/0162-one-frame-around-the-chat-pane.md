# 0162 — One frame around the chat pane

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (pending)
- Amends, in part: [0024](0024-tonal-chat-app-design.md) items 1 and 3.
- Superseded in part by [0300](0300-calm-floating-chat-layout.md) (proposed):
  the pane has no border. Its rounded corners and margins stand.

## Context

The user suggested framing the conversation so it stands apart from the
chat list more clearly than background tone alone allows.

## Decision

Only when the list and chat sit side by side, one subtle rounded border
in the current theme encloses the header, messages, composer and bottom
controls of an existing chat or “New chat”. The list stays flush. A narrow
strip of its background shows above, below and to the right of the chat.

## Alternatives considered

Keeping tone alone would preserve the borderless design but leave the
edge of the conversation less distinct.

## Consequences

Individual messages gain no borders. In the single-pane layout the chat
still fills the screen edge to edge.

## Open questions

Whether the owner accepts this exception.
