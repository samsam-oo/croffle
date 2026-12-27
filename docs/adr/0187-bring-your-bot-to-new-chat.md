# 0187 — Bring your bot to New chat with friends

- Status: proposed
- Items 2–4 superseded in part by [0208](0208-bots-for-this-chat-only.md)
  (proposed): no sharing review or per-friend grants at creation.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- User direction: let me start a conversation with my bot and other people
  in New chat.
- Extends [0163](0163-local-accounts-and-friends.md) items 4 and 5 and
  [0167](0167-friends-and-asking-a-shared-bot.md) item 2 for local friends.

## Context

Choosing my bot after a friend used to return me to a private draft. Only
bots already shared with everyone appeared under Chat options. A friend
can ask a shared bot in other conversations too, and that bot can draw on
private memory. Choosing a recipient is not consent to grant that access.

## Decision

The permission and interaction details below are proposed:

1. In New chat, let me pick one of My bots without losing the friends in
   To. If I start with one private bot and add a friend, offer to bring
   that bot in one action. Never bring it automatically. Let me replace or
   remove it without dropping the people. Never copy private chat history,
   draft text, attachments or a model choice into the room.
2. If everyone already has access, open the conversation as usual. Otherwise
   name the friends who would gain ongoing access, explain the memory risk
   and offer optional private instructions. Only **Share and start chat**
   grants access. Changing the audience or bot discards the instructions
   and any pending consent and requires a fresh review of missing access.
3. Extend `POST /api/social` `op: "chat"` with an optional `share` object.
   Require an explicitly selected bot owned by the caller. `share.users`
   must name exactly the selected friends lacking access to that bot by
   stable user ID. Apply `share.rules` to those new grants only, with the
   usual 4096-byte limit and `allow_bots: false`. Never change other grants.
   Without `share`, require every necessary grant to exist as before.
4. Check the roster and current grants, add the confirmed grants and open
   the room in one transaction. A mismatch or failure leaves no new grants.
   Keep the fixed roster of two to eight mutual friends, at most one bot
   per person and access for every other member to every included bot.

## Alternatives considered

- Require a visit to Friends for each missing grant: interrupts selection
  and can leave grants in place even if the group cannot be formed.
- Share automatically on selection: a private draft or a change of audience
  could give someone lasting access without the bot owner's consent.

## Consequences

New grants use the existing per-friend permissions. Manage or revoke them
in [Friends](../../README.md#friends-on-this-engine). Revocation closes
rooms that need the grant but does not erase posts. Private instructions
are [guidance to the model](../security.md#shared-rooms), not a guarantee.
No migration, change to independent engines or new permission for a
friend's bot to ask questions is needed.

## Open questions

None yet.
