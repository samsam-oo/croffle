# 0210 — Friends across engines

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (implementation details proposed)
- Owner direction: use `username@domain` without a leading `@` and the
  same Friends, bot sharing and New chat across installations.
- Supersedes in part [0159](0159-independent-accounts.md) items 2–4,
  [0167](0167-friends-and-asking-a-shared-bot.md) item 1 and
  [0180](0180-member-invitations-in-settings.md) item 1 for new chats.
  Extends [0163](0163-local-accounts-and-friends.md),
  [0198](0198-add-people-and-bots-to-a-chat.md),
  [0208](0208-bots-for-this-chat-only.md) and
  [0209](0209-mention-bots-in-shared-chats.md) to friends on other engines.
- Superseded in part by [0301](0301-change-the-federation-domain.md)
  (proposed): the domain can change (item 2), and an account ID with it
  (item 1). 0301 also answers the open question.

## Context

An invitation admits someone to one room. It doesn't make them a friend,
so starting another chat means exchanging another secret. Pairing their
phone instead would give them the wrong account. Neither is needed to
address a person who already has an account elsewhere.

## Decision

1. Keep `mina` and `@mina` for local requests. Use `mina@chat.example.com`
   for an exact address. A link or QR code shares the address, not
   authority. Sending and accepting remain separate choices. Bind the
   account ID to its home domain, not to a changeable username. Create
   no local account for a remote contact and no global directory.
2. Keep federation off by default. Owners and admins choose a stable
   domain and which peers to allow. Use direct, mutually reachable
   HTTPS exchanges. Authenticate the sending domain, not the person,
   and order retried deliveries per destination. The app continues to
   use only its paired engine.
3. Start chats from Friends or New chat, without issuing invitations,
   a separate start action or a vote. The creating engine orders the
   conversation. Each engine checks its own participants' friendships
   and grants and keeps a copy. Adding people shares all previous posts.
   Keep history beyond the invitation-room limit. In a group, leaving
   takes your bots with you and preserves your history to that point.
   With two people it ends the chat.
4. Keep lasting grants in Friends distinct from permission in one room.
   Run each bot at home. Keep [private Ask](0193-ask-a-friends-bot-one-to-one.md),
   mention, delegation and follow-up consent rules. Never transfer the
   bot's memory, private instructions or credentials to another engine.
5. Keep existing invitation rooms, their separate exchange and history,
   without inferring friendships. Their fixed audience, limits and
   closure rules don't apply to new chats with friends.

## Alternatives considered

- Keep invitation codes for new conversations: the same friends would
  still have to arrange entry outside the app for every room.
- Copy remote users into the local account directory: confuses identity
  for a conversation with eligibility to pair or manage an installation.

## Consequences

Both operators need [public HTTPS ingress](../../README.md#hosting-a-shared-room)
for one endpoint. Delivery and revocation can lag. Each participating
operator can read stored posts and must be trusted for attribution and
access checks. A model can reveal private facts in a public answer.
See [security](../security.md#federation) and [review targets](../quality.md#shared-room-checks).
Public deployment and real model behavior are unverified.

## Open questions

How should an operator move an established identity to a different domain
without silently transferring friendships or grants?
