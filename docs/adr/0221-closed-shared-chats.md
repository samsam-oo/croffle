# 0221 — Closed shared chats

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: leave without confirmation and return to Chats on success.

## Context

Closed conversations crowd out chats people can still use. A bot's owner
matters when reviewing who's in a chat, not on every visit.

## Decision

1. Leave closed shared chats out of Chats and its badges. In **Settings →
   Other → Archived chats**, show each available title with **View history**.
   Keep the existing selection: up to 32 closed chats, the most recently
   created, not the most recently closed.
2. Show the name and participant counts in the chat header. Put bot
   ownership and [adding participants](0198-add-people-and-bots-to-a-chat.md)
   in [Chat details](0220-chat-details.md), not the header. Manage lasting
   access in [Friends](0195-share-bots-in-friends.md).
3. **Leave chat** in Chat details takes one tap, with no confirmation.
   Return to Chats when leaving succeeds. In a two-person chat this ends
   the conversation for both. With three or more people, only the person
   leaving and their bots leave. Earlier posts remain available.

## Alternatives considered

A **Closed** label in Chats still leaves inactive conversations in the way.

## Consequences

History stays read-only. Viewing it neither restores access nor changes
which posts anyone can read. Archived bot chats still require **Restore**.

## Open questions

None yet.
