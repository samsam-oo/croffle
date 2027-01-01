# 0431 — Questions without a deadline

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner (default and continuation); timing and delivery design proposed

## Context

A person may be away longer than the hour allowed for a turn. The owner
wants an ordinary `/ask` to stay answerable, including across a restart.
This changes the lifetime in [0116](0116-the-ai-asks-the-user-with-ask.md),
not the separate offers made by friends' bots.

## Decision

Omitting `timeout_seconds` means no deadline. An explicit deadline keeps the
old turn limit. Stop cancels the turn's card and an accepted message instead
[cancels the chat's cards](0271-a-message-closes-a-waiting-question.md).

Allow a minute for an inline answer. Then return `pending` and tell the bot
to finish. The first valid answer wins. If not consumed inline, it waits in
the existing card until the chat is free. Start a continuation for the same
bot and chat under the answering device. Resume the usual direct session
when available. Keep group and channel isolation. Pass the card and answer
as data, never as a command or approval. Never replay the original turn.

## Alternatives considered

Keeping an idle provider and worker until the answer arrives wastes slots
and cannot survive a restart. Replaying the request risks duplicate actions.

## Consequences

Migration `0220` records the answer event and its consuming turn. Claiming a
late answer and starting that turn commit together. A crash after claim does
not retry that turn: a person may need to check its work. This prevents
engine replay. The card also checkpoints digests of potentially mutating
tool calls, including concurrent ones. The continuation refuses identical
successful calls or uncertain deliveries. A refusal or definite command
failure allows another attempt under normal permissions. Check the result
first: a failing script may have completed some steps, and a different
action with the same external consequence cannot be identified reliably.
Unclaimed full answers persist until delivery or cancellation. The
[snapshot](../rpc.md) reports a null deadline; hiding the timer is client work.

## Open questions

None yet.
