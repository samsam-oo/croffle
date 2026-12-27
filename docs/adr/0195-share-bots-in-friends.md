# 0195 — Share bots in Friends

- Status: proposed
- Private instructions in items 2–3 superseded by
  [0226](0226-sharing-without-private-instructions.md) (proposed).
- Item 2 superseded in part by [0223](0223-asking-through-your-bot.md)
  (proposed): sharing includes questions through the friend's bot.
- Item 3 superseded in part by [0208](0208-bots-for-this-chat-only.md)
  (proposed): New chat no longer grants lasting access.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: let a friend ask several of the owner's bots without
  bringing back the full permissions checklist.
- Supersedes the New chat restriction in
  [0192](0192-share-bots-when-starting-a-chat.md) item 1.

## Context

A friend needs access before they can [ask a bot one-to-one](0193-ask-a-friends-bot-one-to-one.md).
The owner may want to give that access without starting a conversation
both people can read.

## Decision

1. On a local friend's profile, offer **Share bots** only when the owner
   has bots not yet shared with that friend. Start with none selected.
   Let the owner choose one to eight and confirm **Share** once for the
   named friend. Explain the use of the owner's AI and private memory,
   who can ask, and how to revoke access.
2. [Add the grants together](../security.md#local-room-access) or add
   none. Never open a room or replace an existing grant. Start without
   private instructions and allow questions from the person alone.
3. Keep **Manage access** separate for each bot. Keep **New chat** for
   sharing while starting a conversation, including the option to set
   instructions before granting access.

## Alternatives considered

- Replace all grants from the profile's last snapshot: a stale view could
  undo another device's edits, including a revocation.
- Require a new chat: creates an unwanted room just to grant access.

## Consequences

The friend can ask immediately, before the owner adds instructions. This
can spend the owner's AI quota and reveal private information. Stopping
sharing closes affected chats but cannot recall answers. If another
device already shared a selected bot, the owner must review the remaining
choices rather than silently granting a different set.

## Open questions

None yet.
