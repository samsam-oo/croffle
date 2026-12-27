# 0205 — Review sharing without instructions in New chat

- Status: proposed
- Retaining instructions in Friends and rooms superseded by
  [0226](0226-sharing-without-private-instructions.md) (proposed).
- Items 2–3 superseded by [0208](0208-bots-for-this-chat-only.md)
  (proposed): start in one step with access for this room only.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: remove per-bot instructions when starting a group chat.
- Supersedes only the option to supply instructions in New chat in
  [0187](0187-bring-your-bot-to-new-chat.md) items 2 and 3 and
  [0195](0195-share-bots-in-friends.md) item 3.

## Context

Choosing who joins a conversation and deciding what a bot may say are
separate tasks. A friend who gains access can ask the bot outside this
chat, so removing the instruction fields must not remove consent.

## Decision

1. In a private draft, put **Add people** at the end of the **To** row.
   It opens the picker with nothing checked. **To** keeps the draft's
   bots checked.
2. When starting a chat with friends on this engine, **Review sharing**
   lists who would gain access to each of your bots.
   Keep the list read-only. Only **Share and start chat** grants
   access. Changes to the people, bots or missing access require review
   again. Keep [fresh chats and suggestions](0203-new-chat-starts-fresh.md).
3. For [local chat creation](../security.md#local-room-access), accept
   only `users` in `share`, or `bot_id` and `users` in each `shares`
   entry. Reject extra fields, including `rules` even when empty. Add
   exactly the confirmed grants and create the room together or do
   neither. New grants start without instructions and allow questions
   from people only. Never change existing grants.

## Alternatives considered

- Share automatically on selection: picking a bot would give friends
  lasting access before its owner could review the audience.
- Ignore instructions from older clients: the owner could believe the
  bot received guidance it never saw.

## Consequences

Friends can ask immediately, before the owner adds instructions in
[Friends](../../README.md#friends-on-this-engine). Replies can reveal
private memory. Clients that send `rules` at creation must omit it.
Existing instructions, room settings and private Ask approvals do not
change. No migration is needed.

## Open questions

None yet.
