# 0217 — Add in one step

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (interaction details proposed)
- Supersedes only the separate confirmation in
  [0198](0198-add-people-and-bots-to-a-chat.md) item 1 and
  [0208](0208-bots-for-this-chat-only.md) item 3.

## Context

The owner wants adding people or bots to an existing chat to take one
step after selection, just like starting a new chat.

## Decision

- In a shared chat, show “New members can see the full chat history.”
  only while something is selected. **Add** applies the selection.
- In private Ask, **Add bots** adds only bots already shared by the same
  friend. For people or another owner's bots, **Start new chat** opens
  a separate room without copying private messages.
- Allow selection while a message sends. Enable the final action only
  when ready. Never submit automatically.

## Alternatives considered

A separate review repeats the selection and delays every addition.

## Consequences

There is no second chance to catch a mistaken selection before sharing
history. [Access and history rules](../security.md#adding-people-and-bots)
remain unchanged, including isolation between bots in private Ask.

## Open questions

None yet.
