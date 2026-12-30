# 0335 — The same tools and prompt for every run of a session

- Status: proposed
- Amended in part by [0358](0358-images-from-nodes-and-every-bot.md)
  (proposed): items 2 and 4, Codex's image generation follows the bot's choice
  of accounts for pictures and the account that answers.
- Date: 2026-12-30
- Deciders: project owner (details pending)
- Owner direction in chat, 2026-12-30: find and fix two causes of wasted
  tokens, `/compact` runs and resumed chats that miss the prompt cache. Then:
  a turn nobody's message started is the same bot and may use every tool, with
  web search exactly as in the user's own turns, for Codex too, so that the
  start of a session's requests never changes; `/compact` still runs no tool.
  Later that day the owner extended this to turns that others start
  ([0336](0336-every-turn-has-the-same-abilities.md)).
- Drafted, not approved individually: which chats count as the user's own,
  image generation in the same turns, and how `/compact` refuses the web tools.
- Amends in part [0199](0199-provider-web-search.md) item 1 (proposed): web
  search in automatic turns too. Amends in part
  [0113](0113-images-in-chat-in-both-directions.md) item 8 (proposed): Codex's
  image generation in automatic turns too. Amends in part
  [0191](0191-context-compaction-in-direct-chats.md) (proposed): a `/compact`
  fork lists the tools of the chat.

## Context

The provider caches a request by its start: the tools, then the system prompt,
then the messages. If the tools differ, nothing after them is found, and the
whole chat is written to the cache again. The provider also drops earlier
thinking then (`thinking_drop` with `prefix_mismatch` in the CLI's records).

croffle changed the start of a chat's requests in two places:

- A turn nobody's message started (a schedule, a check-back, work and messages
  between bots, notices, ended background commands) ran on the chat's session
  without `WebSearch` and `WebFetch`, which the user's own turns have. In one
  morning's records of an engine on 1.0.1, every turn that missed the cache
  within its hour, apart from the first after a compaction, was one that lost
  these tools, the four reported ones included. Codex got its web search,
  image generation and the guidance on images switched in the same way.
- The `/compact` fork ran without any tool and without the memory skill. All
  seven such runs read 2,440 to 2,783 tokens from the cache and wrote 84,339 to
  131,039. The CLI's own compaction during a turn, with the tools and prompt of
  that turn, read over 162,000 and wrote none.

The CLI asks for a cache lifetime of 5 minutes for either kind of compaction
and of an hour for turns. That is the CLI's choice and not a cause: its own
compaction does the same and still reads the whole chat.

## Decision

1. **Automatic turns have the user's web tools.** In every chat, a turn nobody's
   message started gets Claude
   Code's `WebSearch` and `WebFetch` or Codex's live web search as the user's
   own turns do: allowed on Auto for Computer use, absent on Manual. Its
   searches are logged and count toward the reply's limit in the same way.
2. **And Codex's image generation,** which is part of the same list of tools.
   Pictures made in such a turn are kept in the chat instead of dropped. The
   guidance to draw only when asked goes along.
3. **`/compact` starts like the chat but runs nothing.** The Claude Code fork
   gets the tools, the croffle server and the memory skill of the chat's turns.
   No tool is allowed, not croffle's either, and a call that came anyway would
   reach nobody. Leaving the web tools out of `--allowedTools` refuses
   `WebSearch`, but Claude Code reads the sites on a list of its own, such as
   `docs.python.org`, with no permission. So the fork also gets
   `--disallowedTools=WebFetch(domain:*)`.
4. **Whoever starts a turn, the tools are the same.** Web search and image
   generation follow the bot's Computer use and the CLI alone, also in answers in
   Discord and Slack, for webhooks, friends' questions and connected apps, and in
   the automatic turns of their chats. What else such turns may do is in
   [0336](0336-every-turn-has-the-same-abilities.md).

## Alternatives considered

- **Listing the web tools to automatic turns but refusing them.** Kept the
  cache and the limit of 0199, and was built first. Not chosen: the owner wants
  these turns to have every tool.
- **The tools on Manual too, refused.** Changing Computer use would then keep
  the cache as well, at about 700 tokens per call and with tools that never
  work.
- **`WebFetch(*)` or `WebSearch(*)` as the rule for `/compact`.** Claude Code
  then takes the tool off the list, which is what this avoids.
- **An hour's cache lifetime for `/compact`.** It would cost more per token
  written and does not help a run that finds the cache.

## Consequences

- Searches and page reads now happen with nobody watching. Text a scheduled
  turn works on, such as mail or a page, can steer a request and put private
  context into a query or an address. Computer use on Manual turns this off,
  for the user's own turns too.
- The same holds for turns that a channel, a webhook, a friend or a connected app
  starts: whoever can write there can have the bot search and read pages.
- No two turns of one session differ in their tools any more, so alternating
  between croffle and a connected app in the same chat keeps the cache too.
- For `/compact`, the CLI's permission check, not the absence of the tools,
  keeps the web away. A CLI update has to be checked for it.
- The first turn of a session after its tools or guidance change, with this
  update, Computer use or the memory skill, still writes the cache again.
- Checked with Claude Code 2.1.358 against a local stand-in for the API: the
  same tools and system prompt for turns and `/compact`, and refusals there for
  public sites, `localhost` and an IP address. Codex is checked with a fake CLI
  only. The saving with the real API is not verified.

## Open questions

- A manual compaction of Codex still switches web search and image generation
  off, as Codex has no known way to list them and refuse them. Whether that
  costs its cache has not been measured.
