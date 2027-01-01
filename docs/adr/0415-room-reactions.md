# 0415 — Room reactions with any emoji and bot actors

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner (direction); implementation details below are drafted
- Amends reaction defaults in [0403](0403-friend-and-group-chats-in-the-chat-log.md)

## Context

The owner directed any emoji, including tones, flags and ZWJ sequences, and
natural bot reactions (items 24–25). Older peers validate strictly; an unknown
reaction can break delivery rather than merely remain invisible.

## Decision

**Drafted validation:** shared `events::reactions::valid_emoji` checks a Unicode
emoji database (`emojis` 0.9.1, Unicode 18.0) and one extended grapheme cluster.
`MAX_EMOJI_BYTES = 64` bounds UTF-8 input. Valid qualified/unqualified variants,
including `❤` and `❤️`, keep their exact spelling. Reject VS15 text presentation,
ordinary text/digits and bare components (tones, hair, regional indicators,
selectors or ZWJ), not valid compound emoji.

Shared `PER_ACTOR = 8` limits active emoji per actor/message;
`MAX_POST_REACTIONS = 128` limits distinct emoji and `MAX_REACTORS = 512` limits
**total active actor/emoji pairs**, not names per emoji. Room actors retain the
64 historical changes per actor/post policy; private reactions do not. Removal
frees active capacity; satisfied adds/removes are no-ops.

Keep `PeopleChange` `react`, ordered `post_react`, existing proofs and string
`PostReaction.by`. Human actor keys are 32 lowercase hex owner IDs; bot keys
append `:<positive-decimal-bot-id>`, derived from `Post.author`/`author_bot`.
Bots change only their own reactions and need existing participation rights.
An actually answering friend's bot may react in its private Ask exchange only
where the root question addresses that exact bot; its human owner remains
unable to see or act there. User changes reach the next direct Ask turn as
context, without starting one. Ask keeps this room protocol, not private
`ChatReact`. Active archived rooms accept reactions without restoring the chat;
closed/left rooms refuse them. Reactions are not retryable pending posts.
No new table.

The app shows them as [0414](0414-private-chat-reactions.md#in-the-app) says,
with a number in chats of more than two people or several bots, and names the
bots that reacted. While `can` lacks `reactions`, its panel has only the eight
older emoji and says why; the six quick ones are among them.

Advertise peer feature `reactions`. Nonlegacy emoji or any bot reaction needs
it on every participant server and the ordering host. Older `edits` peers
retain human 👍 👎 ❤️ 😂 😮 😢 🎉 🙏 reactions. Unsupported operations return
`old_server`, never skip numbered entries. History/outbound/admission use the
same gate; removing a reaction does not remove incompatible historical entries.
Precise app fields are in [the RPC inventory](../rpc.md); bot use is in
[0414](0414-private-chat-reactions.md).

## Alternatives considered

Skipping deliveries leaves sequence gaps; sending unknown shapes breaks strict
peers. Translating emoji to the original eight changes meaning and cannot
preserve bot identity.

## Consequences

Update engine and clients together and reload tabs. Federated peers may upgrade
separately, but advanced reactions wait for all required servers; incompatible
history can prevent an older server joining later. Existing authorization,
blocking, membership, closure and archive rules remain. No mixed-version,
real-AI, device or deployment verification is claimed.

## Open questions

Owner acceptance of drafted limits and capability policy; see
[context](../../CONTEXT.md#current-status).
