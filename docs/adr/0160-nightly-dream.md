# 0160 — Nightly Dream across a bot's chats

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner
- Superseded in part by [0164](0164-dream-evidence-and-ideas.md)
  (proposed): timing and retries, comparing episodes, earlier evidence,
  related topics, merging and retiring notes, and paired actions on ideas.
- Owner-endorsed direction: each bot independently looks across chats at
  night, not just summarizing them. It looks for recurring patterns, changes
  to what it remembers, and ideas to offer the user.
- Drafted, not separately approved: the schedule, defaults, evidence rules,
  limits, storage, settings and presentation below.
- Extends [0090](0090-capture-consolidation-and-skill-learning.md) and
  [0144](0144-discord-learning-without-account-linking.md); supersedes only
  the four-field policy in [0109](0109-automatic-learning-on-by-default-and-set-per-bot.md)
  items 2 and 7.
- Exception to [0104](0104-the-ai-manages-croffle-itself.md) item 1:
  `/manage` covers the switch and hour through `learning` and `set_learning`,
  but only a paired device can read ideas (`GET /api/ai/dreams`). There is
  no `dreams` operation: untrusted suggestions stay out of agent prompts.

## Context

Capture asks what to keep from a batch of recent turns. Consolidation
sorts notes without a model. Neither looks for a pattern that emerges only
when the bot compares separate conversations. A bot's MEMORY is shared
across chats, but two people talking to the same bot need not agree.

## Decision

1. Run Dream separately from Capture, when idle, at most once per bot per
   UTC day at or after a chosen hour. Default to 03:00 UTC and on, only
   while memory learning is on. Use the bot's model order without tools,
   as for the separate review in [0031](0031-bot-documents-memory-and-search.md).
2. Keep Capture's exclusions and Discord MEMORY rules. Start with up to
   seven days, respecting the bot's memory start, then use Dream's own
   position. Require two distinct chats for one speaker. Keep direct chat
   separate from each Discord sender. Send bounded exchanges, MEMORY and
   topic titles, never SOUL, USER or skills.
3. Require exact user quotes from two such chats for each pattern or idea.
   For a correction require the exact old MEMORY line and a quoted change
   from the same speaker. File facts with their sources and the existing
   actor and version checks. No change is a valid outcome.
4. Show ideas as read-only text in bot settings for 24 hours. Do not send
   notifications, start work or save ideas as memories. Switching Dream or
   memory learning off or on clears ideas, invalidates a pending review and
   starts there. Changing the hour does not replay turns. Neither change
   grants another review that day.

See [Dream](../documents.md#dream) and [settings](../documents.md#settings)
for limits and the paired-device API.

## Alternatives considered

- A nightly summary repeats recent chat without identifying what changed.
- A shared review across bots would disclose conversations to other bots'
  providers and mix their memories.
- Acting on ideas would treat an inference as permission.

## Consequences

An extra model call can send previously reviewed text again, including
recent eligible chat from before the upgrade. A quote establishes the words,
not the inference. A mistaken note can shape later replies in other chats;
any paired device can see ideas. Real-provider quality is unverified.

## Open questions

- Are the default hour, lookback and idea lifetime useful in practice?
