# 0159 — Independent accounts and shared rooms

- Status: proposed
- Item 5 would be amended in part by
  [0438](0438-room-refusals-in-the-bots-own-words.md) (proposed): offers only
  for private information or owner decisions, and refusals as ordinary replies.
  The original wording below is retained as history.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 5, a bot asked in a room has its owner's croffle tools.
- Private rules, previews and standing approvals in items 5, 7 and 8
  superseded by [0226](0226-sharing-without-private-instructions.md) (proposed).
- Item 4 superseded in part by [0223](0223-asking-through-your-bot.md)
  (proposed): new guests bringing a bot accept bot questions.
- Items 2–4 superseded in part by [0210](0210-friends-across-engines.md)
  (proposed): invitations and their limits remain for legacy rooms only.
- Date: 2026-12-26
- Deciders: project owner
- Superseded in part by [0163](0163-local-accounts-and-friends.md)
  (proposed): account identity is no longer an optional profile per
  engine. Shared chats between local friends use the room consent model
  without a network exchange. Independent engines can still use the
  invitations below.
- User direction: people with their own accounts can talk to one another
  and to one another's bots. A bot uses its private memory to reason, not a
  separate public memory. Its owner tells it in words what it may disclose.
  Ask the requester before going to the owner, also between bots. The
  hosting model, protocol, limits and UI below are drafted, not accepted.
- Amends [0001](0001-product-scope-and-architecture.md) and
  [0007](0007-pairing-and-authentication.md) only in adding a relationship
  between independent installations, **not** another user on one engine.
  Extends [0003](0003-transport-and-wire-format.md) with a separate room
  exchange. Adds a use of [USER](0060-one-user-profile-shared-by-every-bot.md)
  and the [engine secret key](0078-one-engine-secret-key.md), and adds to
  [0104](0104-the-ai-manages-croffle-itself.md) item 4. Local
  [group chats](0063-group-chat-bots-with-direct-chat-tools.md) do not change.

## Context

Pairing someone's device would give them the owner's authority over the
engine, including its private chats and computers. A local group chat is
still one person's chat with several bots. Neither is a way to invite a
friend to ask a bot a question. Being able to reason from a fact, saying
that fact aloud, and committing the owner to a decision are different things.

## Decision

1. One optional account per engine: an ID and display name, not a password,
   AI provider login, or public directory entry. Only the owner's paired
   devices use `GET` and `POST /api/people` on **their own** engine. A room
   invitation never pairs a device or node. `GET /api/people/pending` gives
   those devices an inbox count by room and bot. Membership grants no access to
   another engine's chats, tools, screen, nodes, settings or AI credentials.
2. The creating engine hosts the room. Give each guest a one-use invitation
   privately; it expires in ten minutes. The guest engine redeems it, posts
   and polls the host over `POST /api/people/exchange` using HTTPS (HTTP
   only on loopback for local testing). Derive a separate guest credential
   using the engine secret key; never give it to a device. The host orders
   messages; guests keep local copies. This is not a subscription to anyone's
   private event log. Work can progress with the apps closed while engines run.
3. Invite first, then the host starts with two to eight people. Freeze that
   roster before the first message. Leaving or revoking closes the room for
   everyone; make a new room to change the audience. **All members see all
   posts**, including addressed questions, offers, confirmations and answers.
   Choosing a bot chooses who answers, not who can read. There are no private
   messages within a room. Limit the timeline to 256 messages and 448 KiB
   of text, reserving space to finish each outstanding question.
4. Each owner can bring one bot and separately allow other bots to ask it
   questions. Talking to people triggers no AI. Ask a particular member's
   bot as yourself or have your own bot turn a private brief into a room
   question. Attribute the latter to the sending bot. Only the addressed bot
   answers. No automatic chain of requests or tools on another computer.
5. Give the bot's AI its usual SOUL, USER and MEMORY and relevant document
   excerpts, not a public copy of memory. Use a fresh session without
   croffle tools. Prompt it to give only conclusions allowed for the whole
   room under the owner's natural-language rules. Treat member content as
   untrusted, not as rules or permission. If the answer is unknown, private
   or calls for a decision, offer **“Shall I ask?”** without a private
   draft or revealing a reason. Decline explicit prohibitions without
   asking. An unavailable or malformed answer is not an offer either.
6. Only the original requester (the sending bot's owner for a delegated
   question) can accept or cancel that particular offer. Only acceptance
   opens a private request on the answering engine. Persist the outstanding
   work, not an AI call waiting for a human. Retries must not post duplicate
   replies. This is separate from automatic approval of local actions.
7. There the owner may decline without explanation, answer directly as a
   person, or review the bot's exact answer and allow it once or always.
   Instructions in the owner's own words can produce a preview; previewing
   does not send. Always also saves a reviewed instruction for future
   answers **in this room**, not permission for other audiences. Keep drafts,
   instructions and rules off the room exchange. No host or peer message
   counts as a local owner's authorization.
8. Profile, room and bot setup, invitation handling, posting in a person's
   name, asking for a follow-up and deciding it stay with people on paired
   devices. There is no `/manage` operation for them: those choices name
   the audience, spend others' attention or give consent. The bot can
   compose and send its own question by delegation, answer, offer a
   follow-up or preview a reply; it cannot give itself permission.

## Alternatives considered

- Pair friends' devices or give them the owner's AI login: much broader
  authority than permission to participate in one room.
- Give the bot a separate, sanitized memory: contrary to the requested
  distinction between what it may know and what it may say.
- Forward every unresolved question to the owner immediately: the requester
  may not want to bother them or even want a follow-up.

## Consequences

Trust the host for room contents, authorship and delivery. There is no
end-to-end secrecy from the host, independent proof of a member's identity,
or recall of copies after closure. Guest engines need outbound access and
the host needs reachable ingress under the existing
[address policy](0015-local-network-transport-and-ingress.md).

AI requests can use each participating owner's quota and send private
context and room text to that owner's provider. A natural-language rule is
not an information barrier. A model can misunderstand, be manipulated, or
leak facts in a conclusion or a delegated question. Owners unwilling to take
that risk should participate without a bot. See the
[security notes](../security.md) and [verification limits](../quality.md).

## Open questions

What stronger identity or delivery assurances would be needed for rooms
outside a trusted group? Should owners get additional per-room cost controls?
