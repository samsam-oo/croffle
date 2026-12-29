# 0316 — Compact Claude turns at a set size

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending)
- Owner direction in chat, 2026-12-29: cut croffle's token use, and "match it
  the same as OpenMausBot". The sizes and the models below are what
  OpenMausBot uses.
- Drafted, not approved individually: how the size reaches the CLI, the name
  and values of the engine setting, and the idle delays that follow from it.
  OpenMausBot is a methodology reference only, as in
  [0001](0001-product-scope-and-architecture.md); no code is taken from it.
- Amends in part [0191](0191-context-compaction-in-direct-chats.md)
  (proposed): the window its idle delays for Claude Code are measured
  against.

## Context

A turn with many tool calls sends its whole context again with every call. The
engine shortens a chat's context only between turns (0191). Within a turn only
the CLI can, and the engine never told it when. Claude Code then uses its own
size, which its documentation gives as 400,000 tokens on current models with a
window of a million, or the whole window on others. A long turn could therefore
read several hundred thousand tokens per call before anything happened.

Claude Code 2.1.358 takes the size as the flag `--autocompact` or as the
environment variable `CLAUDE_CODE_AUTO_COMPACT_WINDOW`. The variable wins over
the flag and the settings files, takes 100,000 tokens or more, and is capped at
the model's own window. This is from its documentation and the names in the
installed CLI; no model was called.

## Decision

1. **A size for every Claude Code run that gets a prompt.** 200,000 tokens, or
   1,000,000 for `claude-opus-5-6` and for the picks
   `claude-opus-5-5[1m]` and `claude-sonnet-5-5[1m]`. The CLI's default model
   and any other name get 200,000.
2. **One setting for the engine.** `CROFFLE_CLAUDE_AUTOCOMPACT` is a token
   count, clamped to 100,000 through 1,000,000, for all models. `auto` and
   `off` both leave the size to the CLI; neither turns its compaction off.
   Anything else is ignored with a warning in the log.
3. **As an environment variable, not a flag.** A CLI that does not know a flag
   refuses to start, and with it every turn. One that does not know a variable
   ignores it and compacts as before. Prepared processes and the `/compact`
   fork get the same size as the turn. Sign-in, status and model checks have no
   use for it and get none.
4. **Idle compaction follows the smaller size.** For Claude Code the 50, 70 and
   80 percent of 0191 count from the reported window or this size, whichever is
   smaller. With 200,000 set and a window of a million, a context of 140,000
   tokens is prepared after 10 seconds and one of 160,000 after 1 second. From
   100,000 tokens it stays 3 minutes.
5. **Nothing for Codex.** OpenMausBot sets no size there and leaves compaction
   to the CLI, which does it near its own window. croffle does the same, and
   the idle rule for Codex is unchanged.

## Alternatives considered

- **`--autocompact`.** Same effect, but it breaks every turn on a CLI without
  it. Checking the version first, as OpenMausBot does, is one more probe and
  one more way to be wrong.
- **The CLI's own `auto`.** Tuned by the vendor, but twice the size on current
  models, and it can change with the CLI.
- **A setting in the app, per bot or model.** Not evaluated in depth; an
  environment variable is enough to compare sizes first.
- **Ending long turns instead.** Loses work. Turns that run away are stopped by
  [0156](0156-stop-replies-that-run-away-with-tool-calls.md).

## Consequences

- Long turns read less per call, but compact more often. Each compaction is a
  call of its own that writes a summary and drops part of the prompt cache, and
  it can lose details. Whether the total falls has to be read from the records
  of [0314](0314-token-use-of-every-ai-run.md).
- Chats on a model with a million tokens but 200,000 set are now prepared 10
  seconds after a reply from 140,000 tokens instead of 700,000.
- The model list and saved choices accept no brackets in a model name today, so
  the two `[1m]` picks take effect only once such names can be chosen.
- Tests use fake CLIs. That a real CLI compacts at the size is not verified.

## Open questions

- Whether 200,000 is right for croffle's own turns, once there are records.
- Whether the size belongs in the app.
