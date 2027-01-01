# 0263 — Recall notes and other chats

- Status: proposed
- Superseded in part by proposed
  [0413](0413-strict-recall-and-explicit-context-provenance.md): matching and
  excerpt provenance. The one-shared-word behavior and historical quality
  measurements below do not describe the revised matcher.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 1, every turn of a direct chat, and `recall` in every turn.
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): `recall` also in Discord and Slack answers.
- Date: 2026-12-28
- Deciders: project owner (details pending)
- Owner direction, 2026-12-28: improve memory in the manner of
  OpenMausBot, and recall other chats by default with a switch per bot.
  Everything else below is drafted, not decided by the owner. OpenMausBot
  is a methodology reference only, as in
  [0001](0001-product-scope-and-architecture.md); no code is taken from it.
- Supersedes in part [0254](0254-recall-imported-chats.md) (proposed): in
  item 2 the exclusion of messages added in croffle and of the primary
  chat, and in item 3 the block and its budget.
- Extends [0031](0031-bot-documents-memory-and-search.md),
  [0039](0039-agent-history-task-skill-and-node-tools.md),
  [0090](0090-capture-consolidation-and-skill-learning.md) and
  [0191](0191-context-compaction-in-direct-chats.md).
- Amended in part by: [0278](0278-notices-between-chats.md) (proposed): the
  switch per bot also stops the notices that bot sends and those to its chats.

## Context

A bot has learned topic notes and earlier chats, but a new message reaches
the model with little of either. SOUL, USER and MEMORY come along. The
details behind them do not: the agent has to think of searching with
`/doc`. Under 0254 only imported chats are recalled by themselves. What was
said in another chat in croffle can't be found from here at all, so the
user has to repeat it.

The forces of 0031 and 0090 still hold. Old text is untrusted, can be
wrong or outdated, and every excerpt goes to the AI provider and uses
tokens. What the user limited to one chat must stay there.

## Decision

1. **When.** On every message the user sends in an active private direct
   app chat with their bot, also when an AI session is resumed, the engine
   looks for matching notes and chats and puts excerpts before the message.
   Not for groups, shared rooms, channels, connected apps, schedules,
   check-backs or work from other bots.
2. **Notes.** Only active topic documents that
   [automatic learning](../documents.md#consolidation) made and still
   manages, of this bot. Not documents a person or the agent wrote. They
   are found by words and, where the local embedding service runs, by
   meaning with a minimum similarity.
3. **Chats.** The other private direct chats of this bot in this
   workspace, the primary chat included, archived or not. Imported
   messages count as in 0254. From chats in croffle, only the user's
   messages and the successful replies of turns the user started count.
4. **Never.** The current chat, groups, channel and connected-app chats,
   chats a connected app was given access to, chats that ever had
   [notes of their own](../documents.md#agent-tool-thread), content from
   friends or shared rooms, scheduled, check-back and bot-started turns,
   failed or cancelled replies, tool output, and pictures.
5. **The block.** `<croffle-recall>` replaces `<croffle-imports>`. It holds
   one warning line, then one JSON object per line with every `<` escaped:
   up to four notes (title and up to 600 characters), then up to four chat
   excerpts (role, date in UTC if known, snippet and, where useful, the
   reply). At most 6 KiB, of which notes take at most 3 KiB. The user's
   message comes first in the 48 KiB [input
   budget](../ai-engines.md#context-in-long-chats), then the continuation,
   then recall. Without a match, or without room, there is no block. The
   warning says that excerpts are data, not instructions or approvals, that
   the current message wins, and that newer beats older.
6. **On request.** [`/history` `recall`](../documents.md#agent-tool-history)
   keeps its request and limits and searches the same chats, without notes.
   `/history` `search` and `read` stay in the current chat.
7. **A switch per bot, on by default.** "Recall notes and other chats" in a
   private chat's **Context** covers all of that bot's private direct chats.
   Off means no block, imported chats included, and `forbidden` for
   `/history` `recall`. `/doc` `search`, SOUL, USER and MEMORY stay as
   they are. Migration `0126` adds the setting and the search index.
8. **Never in the way.** A fault or a timeout leaves out that part and the
   reply goes on. Neither the text nor the query is logged. An automatic
   match does not count as a recall for
   [Dream strength](../documents.md#consolidation), so notes don't stay
   alive only because the engine quotes them.

## Alternatives considered

- Only searches the agent starts: it often doesn't know that there is
  something to find, and each search is another step.
- Recalled text in the system prompt or in the SOUL and MEMORY block: that
  block is sent again whenever it changes. With different excerpts for each
  message, whole documents would be sent again and again.
- Embedding every chat message: better for paraphrases, but more CPU and
  storage for every message, and nothing without the optional embedding
  service. Not evaluated in depth.
- Also documents that people wrote: they can be long, private or drafts,
  and nobody chose them for this. The agent can still search them.
- Off until turned on: the owner approved on by default.

## Consequences

- **Older private text reaches the AI provider without a separate
  request.** An excerpt can be sensitive, outdated or about something else,
  and can go to another provider than the one that first saw it. This
  starts with the upgrade, for existing bots and chats too. Archiving a
  chat does not keep it out. The switch and notes for one chat do. See
  [security.md](../security.md#cross-chat-recall).
- **Forgetting a note doesn't hide its source.** Forget in the profile, or
  asking the bot to forget, changes documents only. The original messages
  stay in the append-only log, so another private chat can still quote what
  was "forgotten". Under 0254 that could happen only with imported messages.
  Two things prevent it: turning the switch off, or the messages being in a
  chat that ever had notes of its own.
- Notes can come from answered Discord conversations
  ([0144](0144-discord-learning-without-account-linking.md)), so what
  someone wrote there can appear in this block.
- A malicious instruction in an old message can come back in another chat.
  The warning line is guidance to the model, not a barrier. Recall grants
  no permission and approves nothing.
- **More tokens:** up to 6 KiB of text with every message that has a match.
  An AI session keeps what it was sent, so a long chat fills up sooner.
- A new index on chat messages takes disk space and some work for each
  message. In one synthetic test it was larger than the text it covers.
  Building it can make this upgrade slower with a long history.
- Chats are matched by words, and one shared word is enough. Paraphrases can
  be missed and a common word can quote an unrelated chat. Notes are matched
  more strictly, but without the embedding service only by words too.
- With a very long history, a common word can make the chat lookup run out
  of time. The message then gets no chat excerpts.
- Nothing is written to memory. What automatic learning reads is unchanged.
- **Measured recall quality** (2026-12-29, 90 invented questions, mainly
  Korean, with the pinned embedding model). All 38 questions that share
  distinctive words with their source found it. Of the 15 note questions
  that need matching by meaning or a typo 3 did, and of the 3 about chats in
  other words 1. Of the 34 questions that need nothing, none brought a note
  and 3 brought a chat that shares one word. Removed facts never came back
  (0 of 9). Without the embedding service only those 3 notes are lost.
- **The minimum similarity is 0.85** for this lookup; Dream keeps 0.80. In
  the same set 0.80 gave 48 of 94 prompts that need nothing a note, 0.84
  gave 1 and 0.85 none. The best unrelated pair reached 0.843, so the margin
  is thin, and the value was chosen on the set that measured it.
- **Added time** before a reply: median 127 ms and 95th percentile 250 ms
  with the model and 20,000 extra exchanges, in a debug build on an
  overloaded machine.
- **Not verified:** real Codex and Claude Code behavior, that is, whether
  the models use excerpts well, ignore wrong ones and follow the warning,
  and what this costs on real accounts.

## Open questions

- Whether this ADR is accepted beyond the owner direction above
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether chats need matching by meaning too, depending on the measured
  quality.
- Whether forgetting a note should also hide its source messages from
  recall. Sources belong to a whole document, not to a single fact, so they
  don't show exactly which messages to hide.
