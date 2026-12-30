# 0357 — A Usage page, with the calls beside the conversation

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-30 (summarized from Korean): add a tab for
  token use to Settings. Count separate model calls such as a compaction too,
  count each message once by its ID, and show cache reads and writes apart.
  Show it by bot, model and day, with the cost marked as an estimate at list
  price.
- Drafted, not approved individually: everything else below, including the
  periods, the kinds, the price table and what counts as incomplete.
- Amends in part [0314](0314-token-use-of-every-ai-run.md) (proposed): item 5 on
  what is counted, item 9 on SQL as the only way to read it, and its rejection
  of `modelUsage`, of the CLIs' logs and of a cost in money.

## Context

0314 records every run, but only the calls of the conversation itself, and only
SQL shows them. To see what is missing, the CLI versions the engine image pins
were run against a local stand-in for the vendors' APIs, with a made-up key and
no account:

| Claude Code 2.1.358 | In the stream | In `result.usage` | In `modelUsage` | Message ID in the session's log |
|---|---|---|---|---|
| Call of the conversation | yes, repeated per block | yes | yes | yes, repeated per block |
| The same, cut short by steering | yes | no | yes | not checked |
| Summary of a compaction during a turn | no | no | yes | no |
| `/compact` on a fork | no | no | yes | no |
| Model that reads a web page, or searches | no | no | yes | no |

`modelUsage` runs over the whole session. The CLI writes it to the session's log
when it exits (`cost-state`) and continues from the last such line on
`--resume`, also in a fork. A fork's log also holds copies of the earlier
messages. A CLI that was killed writes no such line, and a session that isn't
saved starts from zero.

Codex 0.180.0 leaves the calls that compact a thread, by itself or on request,
out of the thread's running total when it uses OpenAI's own service. The
thread's log has one `token_usage_record` per response, with its ID, those calls
included.

## Decision

### Counting

1. **Calls beside the conversation count too.** For Claude Code they are what
   `modelUsage` grew by since the session's last `cost-state`, less the calls of
   the conversation. For Codex they are the responses in the thread's log that
   compacted it.
2. **Each message once.** Calls of the conversation are told apart by message ID
   as before, Codex's logged responses by response ID, and only those of this
   run. The IDs in Claude Code's log are not used: exactly the missing calls have
   none there, and a fork repeats the others.
3. **Each run has parts** (migration `0160`, `croffle.ai_usage_parts`): its
   counts by model, speed, and whether the prompt was long enough to cost more,
   with the calls beside the conversation apart and cache writes of an hour apart
   from those of 5 minutes. The counts in `croffle.ai_usage` are their sums.
4. **Unknown stays unknown.** `complete` tells whether every call is in a run's
   counts. It is false for a run that was stopped before it reported, or whose
   log could not be read. Runs from before have none and keep their
   counts. The page says how many runs are not known to be complete, these
   included, and that the real numbers may be higher.
5. **Logs are read after the run**, by the task that writes the row, from where
   the run began, and only for counts, model names and IDs. Nothing else from
   them is kept, shown or logged.

### Reading

6. **`GET /api/usage`** gives sums for a range of days in a time zone, by day,
   bot, model and kind as asked. It covers the workspace of the device that asks,
   and only an active device gets an answer. The handler does no more than check
   the device and read the query, as the API is about to become RPC.
7. **Settings → Usage** shows today, 7 days, 30 days or everything: new input,
   cache writes, cache reads, output and the reasoning in it, runs and the
   estimated cost, bars by day, and tables by bot, model and kind. A deleted bot
   keeps its name. Titles and Organize belong to croffle itself. Calls beside a
   conversation are a kind of their own.
8. **It updates while open**: shortly after a reply ends, and every 30 seconds
   for runs without an event, such as titles and reviews. An unchanged answer is
   a `304`. There is no new event.

### Cost

9. **An estimate at list price**, and named so with the date of the prices: not
   what was charged, and subscriptions are billed separately. The prices are in
   `engine/src/usage/prices.rs` with their date and the vendors' pages they come
   from. They cover cache reads, Claude's cache writes of 5 minutes and an hour,
   Fast mode, and long prompts: over 272,000 tokens for OpenAI, over 100,000 for
   Claude Haiku 5.5. Other current Claude models cost the same up to a million.
10. **A model or speed without a price has no cost.** The page names it and says
    that the total leaves it out.
11. **Every day is priced with today's table**, so an updated table also changes
    earlier days.

## Alternatives considered

- **Only the CLIs' logs, by message ID.** Not chosen: Claude Code's has no usage
  for the calls that were missing, and runs that aren't saved have no log.
- **Claude Code's own `costUSD`.** Not chosen: it has no counterpart in Codex and
  no source or date for its prices.
- **Storing the cost with each run.** Not chosen: a wrong or missing price could
  not be corrected later.
- **A table of sums per day.** Not chosen: it would fix one time zone, and the
  report is fast enough without: over a made-up workspace of 300,000 runs, 30
  days took under 0.1 seconds in the database and everything under 1 second.
- **An event for each record.** Not chosen: every open app would get it, though
  only this page needs it.

## Consequences

- Long turns, `/compact` and web reading now show their full use. Runs from
  before the upgrade stay lower. The page counts all of them as incomplete, so it
  shows that notice for periods that reach back so far.
- The estimate is off where a CLI doesn't say enough. Older rows are priced at
  standard speed, with cache writes of 5 minutes. For calls beside the
  conversation the speed is that of the conversation, and their prompts count as
  long only after a compaction and by their sum. Codex runs count as Fast when
  Fast mode was asked for.
- Fees per web search, generated images, taxes, discounts and regional
  surcharges are not included.
- Prices are checked by hand. A new model has no cost until the table has it.
- The formats of `cost-state` and `token_usage_record` are not documented by the
  vendors. When they change, runs become incomplete instead of wrong, and
  [quality.md](../quality.md) asks to check them with a new version.
- Not verified with a real account.

## Open questions

- How long to keep rows ([0314](0314-token-use-of-every-ai-run.md)).
- Whether to show use per chat or per AI account.
