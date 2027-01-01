# 0416 — Room reply previews and progress for the bot owner

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner (visibility and quote behavior); protocol drafted here

## Context

[0403](0403-friend-and-group-chats-in-the-chat-log.md) sent unfinished
answers across accounts and servers. The owner wants friends to receive only
finished answers, and the bot owner to see progress as in a direct chat.

## Decision

In a shared chat, send the bot owner's subscribed devices typing progress,
checked text fragments and tool categories with their status. No arguments,
results or draft. Private Ask and legacy invitation rooms have no such stream.
Only typing by people and read marks travel over the federation link.

The owner directed no quotation directly below the question and a single
line elsewhere. The model is told not to repeat the question. The drafted
[ChatQuotes](../rpc.md#chat-specific-details) lookup measures adjacency among
visible messages, counting a batch as one. It returns up to 80 characters of
the current question, with whitespace collapsed, never deleted text.

## Alternatives considered

Filtering only in the client would still disclose unfinished text and work to
friends. Computing adjacency from one loaded page misses older messages.

## Consequences

The engine supplies the data, not a new presentation. Progress is lossy and
not replayed. A final post replaces it. The owner's devices can see fragments
that would not pass the finished-answer check. Update both engines to stop
older senders from transmitting fragments.

## Open questions

None yet.
