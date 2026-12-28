# 0254 — Recall imported chats

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending)
- Owner direction: bring in relevant imports automatically and let the
  bot look them up as needed.
- Superseded in part by: [0263](0263-recall-notes-and-other-chats.md)
  (proposed): in item 2 the exclusion of messages added in croffle and of
  the primary chat, and in item 3 the block and its budget. The text below
  is unchanged.
- Extends [0039](0039-agent-history-task-skill-and-node-tools.md),
  [0206](0206-import-chat-history-and-read-from-a-node.md) item 4
  and [0251](0251-archive-imported-chats.md).

## Context

Someone asking about an old project may remember its name but not which
conversation to restore. A new chat has no transcript of its own to
search. Sending every old chat would expose unrelated material.

## Decision

1. On a user's message in an active private direct app chat with their
   bot, match words in that message locally, even when resuming an AI
   session. Don't do this for groups, shared chats, channels, connected
   apps, schedules or requests from other bots.
2. Search only imported user and assistant text in that bot's **other**
   private, non-primary direct chats in this workspace, regardless of
   folder or archive status. Exclude any source chat that ever had
   [chat-only notes](../documents.md#agent-tool-thread), even after
   clearing them. Exclude pictures and messages added in croffle.
   Don't restore a chat. Keep `/history` `search` and `read`
   confined to the current chat.
3. Prefer more distinct matching terms, then newer source times and
   higher cursors. Quote up to four matches, with short adjacent replies
   where useful, as untrusted JSON. Allow at most 4 KiB in the 48 KiB
   [input budget](../documents.md#review-and-continue), after the user's
   input and continuation. Omit the block if nothing matches or fits.
4. Let the agent try different keywords with
   [`/history` `recall`](../documents.md#agent-tool-history) under the
   same restrictions. Return up to four untrusted snippets, not access
   to read another chat by ID.

## Alternatives considered

- Require opening the old chat: works for continuing it, not for a
  question in a different chat.
- Summarize imports into MEMORY: would make unverified material durable
  and available beyond the intended audience.

## Consequences

This applies to earlier imports too. Matching needs no embedding service
but can miss paraphrases or match unrelated text. The answering AI
provider can receive [sensitive or misleading excerpts](../security.md#bot-import)
without a separate request. Recall grants no authority, writes no memory
and doesn't submit imported messages for automatic learning.

## Open questions

None yet.
