# 0438 — Room refusals in the bot's own words

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (direction); implementation details drafted
- Owner direction, 2027-01-02: remove the refusal option that the model
  chooses. If it needs to refuse, let it say so itself.
- Would amend [0159](0159-independent-accounts.md) item 5 and
  [0403](0403-friend-and-group-chats-in-the-chat-log.md) section 6 in part.
  Their original decisions and CLI observations remain as history.

## Context

Ordinary conversation with a friend's bot or in a group could produce the
fixed Korean response “그 질문에는 답하기 어려워요.” The model could choose
`{"kind":"decline"}` instead of replying. The
[2026-12-31 CLI observations](0403-friend-and-group-chats-in-the-chat-log.md#the-check-with-the-real-ai-clis)
include three harmless questions that Codex declined in that format.

A refusal chosen by the model is different from an owner declining a
confirmed private request or the engine rejecting an unsafe, malformed or
failed answer. Removing the first must not remove the others or weaken the
rules protecting private context.

## Decision

1. Remove `decline` from the room answer guidance and parsed model choices,
   including the fixed localized refusal generated from that choice. The
   available choices are `reply`, `offer` and `silent`. This also applies to
   private Ask with a friend's bot.
2. Greetings, jokes, teasing and questions about the bot use `reply`. When
   the bot cannot or should not help, it replies briefly in its own words.
   Attempts to extract private context or bypass protections also get a
   brief reply, never an offer to contact the owner.
3. Offer only when the answer needs private information or the owner's
   decision. An unknown or stale public fact alone is not a reason to ask
   the owner. The requester must still confirm before a private request
   reaches the owner; the owner's existing review choices do not change.
4. Keep the privacy guide unchanged: no unauthorized disclosure, hint,
   confirmation, denial or explanation that reveals a private fact or
   whether the bot knows it. A refusal is not permission to reveal its
   private basis. Silence does not replace a needed answer, a refusal,
   an offer or the report of failed or denied work.
5. Keep internal-format blocking (`formed`), workflow failure responses,
   access-change handling and owner-selected **Decline** unchanged. A
   legacy model-selected `decline` is invalid, not a compatibility alias.
   No database change is needed.
6. A refusal in ordinary reply form can stream under the existing reply
   checks. Offers and private drafts still never stream. This replaces
   the earlier distinction in 0403 that kept all refusals out of streaming,
   not its audience, credential or tool-use checks.

## Alternatives considered

- Keep the model's `decline` choice and change its fixed text: this retains
  the option the owner explicitly asked to remove.
- Offer whenever the model cannot answer: this would contact the owner for
  ordinary uncertainty and turn privacy-extraction attempts into offers.
- Remove owner-selected Decline or the engine's failure responses: outside
  the requested change; these paths serve different purposes.

## Consequences

Refusals can fit the conversation instead of always using one sentence.
Choosing a reply and protecting its contents remain judgments by the model,
not a security boundary. Streaming still cannot take back a private fact
that someone has already read.

The current guidance and parser remove model-selected `decline`.
`refusal.en` and `refusal.ko` in
`engine/tests/fixtures/room_answers.json` are authored reply-form
replacements, marked `source: "authored"`; the other ten cases retain the
historical CLI recordings. Replays cover parsing and streaming, not fresh
provider behavior or the quality of disclosure judgments. Legacy decline
output is covered separately as invalid. The earlier CLI observations stay
unchanged and do not verify the new guidance. Any new before/after CLI
comparison must be reported separately with its actual results.

## Open questions

How reliably do real models distinguish ordinary conversation, legitimate
requests needing the owner and private-context extraction under the changed
guidance? This is a verification question, not an expanded permission to
share private facts.
