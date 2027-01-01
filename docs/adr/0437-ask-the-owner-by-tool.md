# 0437 — Ask the owner by tool

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (direction); mechanism and limits drafted
- Amends the offer path in [0438](0438-room-refusals-in-the-bots-own-words.md).

## Context

The owner wants ordinary conversation and refusals in the bot's own words,
not a choice of stock sentences. An owner decision still needs review.

## Decision

Keep `reply` and `silent` only. When the requester wants the owner consulted
about a private matter or decision, the bot calls the room-only croffle action
`/ask_owner {"text":"…","draft":"…"}`. The call ends generation. Only the
bot's neutral confirmation question (`text`, one line, at most 512 UTF-8
bytes) becomes an `offer` post. No reasons, hints or claims of approval.
The optional draft is private, discarded entirely for private Ask. The
requester's yes still opens one review; only the owner's explicit decision
returns. Failures and owner-selected Decline are unchanged. No migration or
new controls.

## Alternatives considered

Continuing generation after this call could let the next reply repeat the
draft. Using `/ask` would contact the owner before requester consent.

## Consequences

Credential and format checks apply to decoded fields. A verbatim draft in
the public question is refused, but semantic disclosure remains a model
risk. Both offer fixtures now simulate calls rather than historical CLI
output. Real provider behavior is unverified.

## Open questions

How reliably do real models recognize when the requester wants review?
