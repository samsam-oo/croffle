# 0223 — Asking through your bot

- Status: proposed
- Editable private instructions in item 1 superseded by
  [0226](0226-sharing-without-private-instructions.md) (proposed).
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: remove separate permission for questions from bots.
- Supersedes that choice in [0159](0159-independent-accounts.md) item 4,
  [0163](0163-local-accounts-and-friends.md) item 4,
  [0167](0167-friends-and-asking-a-shared-bot.md) item 3,
  [0190](0190-several-people-and-bots-in-one-chat.md) item 4,
  [0192](0192-share-bots-when-starting-a-chat.md) items 1–2,
  [0195](0195-share-bots-in-friends.md) item 2,
  [0208](0208-bots-for-this-chat-only.md) item 2 and
  [0209](0209-mention-bots-in-shared-chats.md) item 3.

## Context

Sharing answers who can ask a bot. Asking through a bot is a choice
about who speaks for the requester. A second permission made that choice
unavailable even when both bots were already in the conversation.

## Decision

1. Include questions through a friend's own bot in every existing and
   new share, including [across engines](0210-friends-across-engines.md).
   Keep private instructions editable per friend and bot. Stopping
   sharing still closes affected chats.
2. In a room with friends, one of your participating bots can ask one
   other person's participating bot. Check both identities and access
   for the whole audience. Room-only access works only there. Keep the
   explicit choice to delegate and review the brief and audience. Never
   start an exchange automatically or delegate in private Ask.
3. Outside the room, each person must have shared their bot with the
   other in Friends. Publishing via [`/friends`](../documents.md#agent-tool-friends)
   still needs device approval of the exact question, even on Auto.
4. In legacy invitation rooms, join with a bot that accepts questions
   from bots. Respect existing members' fixed choices.

## Alternatives considered

Hiding the switch while honoring its old value would strand earlier
shares. Turning every room invitation into a lasting share would give
access outside the room.

## Consequences

A friend can now ask through a bot even if an old share excluded it.
Both owners can incur AI costs. A generated question or reply can reveal
private facts despite instructions. See [security limits](../security.md#asking-a-bot).

Remove `allow_bots` from `/api/social`. No migration or manual update:
ignore historical grant flags, write `true` on new grants and leave
existing values alone. Keep the [peer event](../security.md#federation)
field for queued deliveries. Only [legacy rooms](../security.md#invitations-reach-and-storage)
use the timeline field as permission.

## Open questions

None yet.
