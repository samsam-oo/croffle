# 0226 — Sharing without private instructions

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: remove private instructions. Owners set any limits in
  their own bot harness.
- Supersedes private instructions, previews and standing approvals in parts
  of [0159](0159-independent-accounts.md), [0163](0163-local-accounts-and-friends.md),
  [0190](0190-several-people-and-bots-in-one-chat.md),
  [0192](0192-share-bots-when-starting-a-chat.md),
  [0193](0193-ask-a-friends-bot-one-to-one.md),
  [0195](0195-share-bots-in-friends.md),
  [0198](0198-add-people-and-bots-to-a-chat.md),
  [0205](0205-review-sharing-without-instructions.md),
  [0208](0208-bots-for-this-chat-only.md), [0220](0220-chat-details.md)
  and [0223](0223-asking-through-your-bot.md).

## Context

Choosing who can ask a bot is separate from deciding how it answers.
Removing the room editor alone left earlier instructions in effect.

## Decision

1. In Friends, share selected bots or stop sharing one bot with one
   friend. Keep membership, bot identity and access checks. Remove
   per-friend and room instructions, including from model input.
2. Keep asking directly or through a bot with a private brief. Only the
   requester can send a follow-up to the owner. The owner can approve
   the exact reply once, answer personally or decline. No preview or
   standing permission. Private Ask review still starts blank.

## Alternatives considered

Hiding the controls but applying old instructions would leave owners
unable to change what the bot receives.

## Consequences

Earlier settings remain stored but unused. No migration. Clients use
[`grant` and `revoke`](../security.md#what-other-people-learn), not
`share`, and [resolve one request](../security.md#asking-a-bot) at a time.
A bot still uses its personality, profile and private memory and can
reveal too much.

## Open questions

None yet.
