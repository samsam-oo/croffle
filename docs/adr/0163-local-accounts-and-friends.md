# 0163 — Local accounts, friends and shared chats

- Status: proposed
- Item 2 superseded in part by [0440](0440-active-account-links.md)
  (proposed): expiry and reuse of account links.
- Item 1's separate databases and related provisioning/backup consequences
  superseded in part by [0373](0373-workspace-row-security.md) (proposed):
  one shared database with forced workspace row security and offline import.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): a bot asked by a friend or in a room has its owner's croffle
  tools.
- Per-friend instructions in item 4 superseded by
  [0226](0226-sharing-without-private-instructions.md) (proposed).
- Item 4 superseded in part by [0223](0223-asking-through-your-bot.md)
  (proposed): no separate permission for questions from bots.
- Item 5 amended by [0208](0208-bots-for-this-chat-only.md) (proposed):
  a bot's owner can give people access in one room only.
- Superseded in part by [0203](0203-new-chat-starts-fresh.md) (proposed):
  two-person reuse in item 5 no longer applies to New chat.
- Date: 2026-12-26
- Deciders: project owner (details pending)
- User direction: several people use one engine. The owner, too, uses
  a real account. Put conversations in Chats and contacts in People.
  No new way of connecting installations in this change.
- Supersedes in part: [0001](0001-product-scope-and-architecture.md)
  (single user), [0007](0007-pairing-and-authentication.md) (no username),
  [0016](0016-m2-core-pairing-events-chat-approvals.md) item 2 and
  [0060](0060-one-user-profile-shared-by-every-bot.md) (scope of the event
  log and USER), and [0159](0159-independent-accounts.md) item 1 (one
  optional profile per engine). Extends [0074](0074-flat-chats-folders-and-a-helper-model.md)
  and 0159. The implementation choices below are drafts.
- Item 4 superseded in part by [0192](0192-share-bots-when-starting-a-chat.md)
  (proposed): choose newly shared bots in New chat, not on the profile.

## Context

A friend should be able to join the same installation without getting my
chats, credentials or computers. A second device pairing for my account
would give them all my authority. A name attached to a room cannot separate
our devices, events, bots or background work. An upgrade must not change
who owns the existing workspace or invalidate existing room identities.

## Decision

1. Run one engine with one listener and one local account directory. Each
   person has a stable random ID, a changeable local `@username`, a display
   name, avatar and status, and a private workspace. The original database
   holds both the directory and the first user's workspace. That user starts
   as owner and keeps the previous People ID and name where present. Old
   devices, nodes, rooms and history stay theirs. Provision a fresh PostgreSQL
   database on the same server for each additional person. Use separate
   connection pools, event streams, workers and file locations. Only the
   original directory governs membership.
2. Authenticate everyone, including the owner, by account-bound device key.
   The first pairing for an invited member and an extra pairing for myself
   use the same short-lived, single-use link format but grant different
   accounts. The server determines the workspace from the credential,
   never a supplied username, account ID or object number. No password,
   self-registration, sign-in via an AI provider, or privileged owner login.
3. Members manage their own workspaces. Admins can also invite and suspend
   or resume members. The owner can also manage admins, change roles and
   transfer ownership to an active, paired user, becoming an admin. Transfer
   changes authority in the directory, not data, keys or devices. Suspension
   is not deletion. No management role gives an app user entry into another
   workspace.
4. Use People for profiles, local friend requests by exact handle, accepting,
   declining, removing and blocking, and choosing which bots to share with
   each friend. No bot is included by default. Give each shared bot its own
   instructions in words and a separate choice about questions from bots.
   Send the friend the bot's identity and that choice, not the instructions.
5. Start a direct or group conversation in Chats with a fixed audience of
   two to eight people, all friends of one another. Reuse a live direct chat
   with the same people and bot choices regardless of who starts it. At most
   one bot per person participates in a given room, shared with **everyone**
   else there. Removing a required relationship or grant, blocking or
   suspending a participant ends the affected local rooms, not their history.
6. Preserve the room contract of 0159. All people see every post. Only an
   addressed bot answers, reasoning from its private context for that whole
   audience. A private brief may become a public question under the sending
   bot's name. Only the requester can confirm a follow-up; only then does
   the answering bot's owner get a private request, available in their bot
   chat. Neither a local role nor an automatic tool approval decides it.
   Keep existing invitation and host exchange between independent engines
   separate: no local account, friendship or access grant follows from it.

## Alternatives considered

- Keep an optional People profile: no account boundary for existing work.
- Add a user filter to every existing table and query: a missed filter,
  event subscription or job could expose another person's data.
- Require an installation per person: still useful for independent rooms,
  but not the requested shared installation.

## Consequences

Existing workspace queries stay local, but numbers can repeat across
accounts. The operator must allow database creation and connections, budget
connections and disk per member, and restore the directory, all workspace
databases, files and engine key together. The initial limit is 16 accounts
including the first. See [upgrade instructions](../../README.md#local-accounts).

This is for a trusted installation, not hostile tenants. One engine, OS
identity, database role and root secret remain powerful. An operator or
compromised process can reach private data. A bot's disclosure instructions
are guidance to a model, not secrecy guarantees. See [security](../security.md#local-accounts)
and [verification limits](../quality.md#shared-room-checks).

## Open questions

What recovery should be offered after loss of all of a member's devices
without giving managers an impersonation facility? What additional resource
limits or isolation would be needed for larger or less trusted groups?
