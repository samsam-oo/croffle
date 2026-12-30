# 0335 — The same start for every run of a Claude session

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending)
- Owner direction in chat, 2026-12-30: find and fix two causes of wasted
  tokens, `/compact` runs and resumed chats that miss the prompt cache.
- Drafted, not approved individually: listing web tools to turns that may not
  use them, and how they are refused.
- Amends in part [0199](0199-provider-web-search.md) item 1 (proposed): on
  Auto, more turns than those allowed to search see the tools. Amends in part
  [0191](0191-context-compaction-in-direct-chats.md) (proposed): a `/compact`
  fork lists the tools of the chat.

## Context

The provider caches a request by its start: the tools, then the system prompt,
then the messages. If the tools differ, nothing after them is found, and the
whole chat is written to the cache again. The provider also drops earlier
thinking then (`thinking_drop` with `prefix_mismatch` in the CLI's records).

croffle changed the start of a chat's requests in two places:

- A turn nobody's message started (a schedule, work and messages between bots,
  notices, ended background commands) ran on the chat's session without
  `WebSearch` and `WebFetch`, which the user's own turns have. In one morning's
  records of an engine on 1.0.1, every turn that missed the cache within its
  hour, apart from the first after a compaction, was one that lost these
  tools, the four reported ones included.
- The `/compact` fork ran without any tool and without the memory skill. All
  seven such runs read 2,440 to 2,783 tokens from the cache and wrote 84,339 to
  131,039. The CLI's own compaction during a turn, with the tools and prompt of
  that turn, read over 162,000 and wrote none.

The CLI asks for a cache lifetime of 5 minutes for either kind of compaction
and of an hour for turns. That is the CLI's choice and not a cause: its own
compaction does the same and still reads the whole chat.

## Decision

1. **One list of tools per session.** A turn that goes on in the session of a
   private chat with Computer use on Auto lists `WebSearch` and `WebFetch`,
   also when it may not use them. On Manual no turn lists them, as before.
2. **Listed is not allowed.** Such a turn leaves them out of `--allowedTools`,
   which refuses `WebSearch`, and adds `--disallowedTools=WebFetch(domain:*)`.
   The rule is needed: without it Claude Code reads the sites on a list of its
   own, such as `docs.python.org`, with no permission.
3. **`/compact` starts like the chat.** The fork gets the tools, the croffle
   server and the memory skill of the chat's turns. No tool is allowed, not
   croffle's either, and a call that came anyway would reach nobody.
4. **Only Claude Code, and only shared sessions.** Runs with a session of their
   own (groups, channels, reviews, a turn while a compacted context waits) list
   only what they may use.

## Alternatives considered

- **Web tools for automatic turns too.** Simplest and just as good for the
  cache, but it widens what runs without a person. 0199 left that out.
- **The tools on Manual too.** Changing Computer use would then keep the cache
  as well, at about 700 tokens per call and with tools that never work.
- **`WebFetch(*)` or `WebSearch(*)` as the rule.** Claude Code then takes the
  tool off the list, which is what this avoids.
- **An hour's cache lifetime for `/compact`.** It would cost more per token
  written and does not help a run that finds the cache.

## Consequences

- An automatic turn can try a web tool and be refused. It can still use
  `/browser` under the usual rules.
- For these turns the CLI's permission check, not the absence of the tools,
  keeps the web away. A CLI update has to be checked for it.
- The first turn of each session after the update, and the first after
  Computer use or the memory skill changes, still write the cache again.
- Checked with Claude Code 2.1.358 against a local stand-in for the API: the
  same tools and system prompt for the three kinds of run, and refusals for
  public sites, `localhost` and an IP address. The saving with the real API is
  not verified.

## Open questions

- Codex also gets its web search switched per turn on one thread. Whether that
  costs its cache has not been measured, and it has no known way to list the
  tool and refuse it.
