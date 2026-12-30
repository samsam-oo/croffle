# 0314 — Token use of every AI run

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending)
- Owner direction in chat, 2026-12-29: cut croffle's token use, matching
  OpenMausBot, which keeps a record of what its runs use.
- Drafted, not approved individually: everything below, including the kinds,
  the columns, and keeping rows without a limit. OpenMausBot is a methodology
  reference only, as in [0001](0001-product-scope-and-architecture.md); no code
  is taken from it.
- Amended in part by [0357](0357-a-usage-page.md) (proposed): the calls a CLI
  makes beside the conversation count too, and there is an API and a page.

## Context

Nobody could say where the tokens went. `croffle.ai_sessions.used_tokens` is
the size of a chat's last context ([0191](0191-context-compaction-in-direct-chats.md)),
not a sum. Turns in groups and channels, answers of guests, reviews, helper runs
and summaries keep no session, so the CLI has no log of them either. Without
numbers, no change to prompts, tools or compaction can be judged.

## Decision

1. **One row per CLI run** in `croffle.ai_usage` (migration `0139`): every
   account attempt that was handed its prompt or reported usage. A fallback to
   another account and a retry with a new session are runs of their own. A
   signed-out account, a missing CLI or a forgotten session, which fail before
   the prompt, leave none.
2. **What a row says.** Start and end; bot, chat, turn and account, where there
   is one; provider, model and effort; the kind of run; the outcome; and the
   counts. The model is the chosen one, or for the CLI's default the one the CLI
   named.
3. **Kinds are a closed list.** `chat`, `group`, `guest`, `connected` (an app),
   `scheduled`, `automatic` (work and messages between bots, notices, ended
   background commands), `channel`, `people`, the idle reviews `capture`,
   `learning` and `dream`, `helper`, and `compaction`. What started a turn comes
   before where it ran: a scheduled turn in a group is `scheduled`.
4. **Outcomes.** `ok`, `failed` (also at the run's own time limit), or
   `cancelled`: stopped from outside by a person, newer work, or a limit on more
   than this run.
5. **Counts are sums over the run's calls.** Fresh input, cache writes, cache
   reads and output are apart, since they are priced apart. Reasoning is part of
   the output and also on its own where reported. The context and window after
   the last call and the number of tool calls come along.
   - Claude Code: each call of the main loop once, by its stream events. The
     `assistant` frames are copies. The totals of each `result` are preferred
     where they are larger; they leave out a call that steering cut short, which
     the stream had shown. A steered run adds up its several results.
   - Codex: what the thread's running total grew by. A repeated notification
     adds nothing, and earlier turns of a resumed thread are left out. Its input
     includes cached tokens, which are taken off.
6. **Unknown stays `NULL`**, never 0 or an estimate.
7. **A reply never waits for its record.** The row is written by a task of its
   own once the run is over, also when the run was dropped. A failed insert
   leaves a warning in the log and nothing else.
8. **No content.** No message text, tool arguments, commands, output or
   credentials. Removing an account keeps its rows without the account. A
   deleted bot or chat keeps its rows, as their records also stay.
9. **Read with SQL.** [A ready query](../ai-engines.md#token-use) gives tokens
   by day, bot, kind and model. There is no API and no view in the app.

## Alternatives considered

- **The CLIs' own logs.** Missing for every run without a stored session, in
  another format per vendor, and inside the profile that holds the login.
- **`modelUsage` of Claude Code's `result`.** The most complete count, but after
  a resume it includes the session's earlier runs, and the engine cannot tell
  how much. It would count a long chat again with every message.
- **Counters per bot and day.** Smaller, but they cannot answer the next
  question, such as which kind of turn grew.
- **Writing the row with the reply's transaction.** Exact, but it ties the reply
  to it, and cancelled runs have no such transaction.
- **A cost in money.** Prices change and subscriptions have none per token.

## Consequences

- The effect of [0316](0316-compact-claude-turns-at-a-set-size.md) and later
  changes can be compared before and after.
- The numbers are lower than the bill where a CLI makes calls it does not report
  per run: for Claude Code the summary of a compaction within a turn and the
  model that reads web pages. A `/compact` fork may report no tokens at all; its
  row then has a time and an outcome only.
- An engine that stops right after a run can lose that run's row.
- The table grows by one row per run and is never cleaned up.
- The database now shows when and how much each bot worked, without what about.
  It also names a model or effort picked for one message, which was kept nowhere
  before; the pick itself is still not saved.
- Tests use fake CLIs. The counts of real CLIs are not verified, nor that
  Codex's input includes its cache writes, which the engine assumes.

## Open questions

- How long to keep rows, and whether to fold old ones by day.
- Whether the app should show use per bot.
