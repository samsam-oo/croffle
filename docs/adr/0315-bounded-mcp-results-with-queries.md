# 0315 — Bounded MCP results that can be queried

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29: cut the tokens croffle uses
  and match what OpenMausBot does. OpenMausBot is a methodology reference
  only; no code or wording is taken.
- Drafted, not decided one by one: everything under Decision, such as the form
  of a cut answer, the query language, how long and how much is held, the
  checks, the label, and the variable. The 8,000 characters, the 64 MiB, whole
  leading records, and a read-only query of the held result follow
  OpenMausBot.
- Amends in part [0062](0062-mcp-servers-assigned-to-bots.md) item 8 (all
  proposed): the answer of a `call` has a smaller limit, and there is a new
  `query`.
- Extends [0100](0100-safe-details-and-elapsed-time-of-tool-steps.md) item 1
  with one label and [0302](0302-parallel-tool-calls.md) item 2 with one
  operation that only reads.
- Unchanged: which bot may use which server or account, the approval of calls,
  what is withheld from answers, and `tools` with its 32 KiB.

## Context

The answer of an `/mcp call` could take 32 KiB. It stays in the model's
context, so each later step of the reply pays for it again. Three things made
this worse:

- Many servers send the same data twice, as text and as `structuredContent`,
  and croffle passed on both.
- What did not fit was cut in the middle of a record, with only
  `"truncated":true` to say so.
- The rest was gone. To see more of it the model had to call the tool again,
  which may change something a second time.

## Decision

1. **A budget.** The answer of one `call` or `query` has at most 8,000
   characters, counted over all of its JSON as the CLI gets it, notes
   included. The 32 KiB limit in bytes of every agent tool stays above it.
2. **Nothing twice.** `structuredContent` that is the same JSON as the only
   text block is sent without that text. Everything else that fits is
   unchanged.
3. **A larger result is one value**, in `value` instead of `content`: the JSON
   it is, not JSON inside a text, which also saves the escapes. Often it fits
   that way and is complete. Otherwise it is cut at records: the first ones of
   each array, each whole, and the start of each long text. All get the same
   room, and what small ones leave goes to the others. If no record fits, the
   start of the JSON is shown as text.
4. **It says so first.** `abridged` comes before the value and holds the full
   size, what was kept of how much, the keys and array sizes, a query that
   works on this result, and the handle of the whole.
5. **The whole is held** in the memory of the engine, after everything that is
   withheld was taken out, never as the server sent it. It is held for an
   hour, at most 4 MiB for one result and 64 MiB for all together, the oldest
   dropped first. It is in no file, database, event, or log. A restart drops
   it, and handles end in a random mark, so one from before a restart never
   names a later result.
6. **`/mcp {"op":"query","result","query"?,"from"?}`** selects from it, or
   reads a text on from a character, within the same budget. It never calls
   the server, asks for no approval in either mode, and counts as a read
   beside other calls.
7. **Only for the caller.** A result belongs to the bot and the chat of its
   call, in its workspace. Before an answer the checks of a call pass again,
   and the server or account must be assigned to the bot and be the one that
   answered: same address or command, caller, and sign-in. Anything else is
   `invalid`, without a reason.
8. **A query language of our own**, a small part of JMESPath: names, indexes,
   slices, projections, filters, chosen fields, pipes, and the functions
   `length`, `keys`, `contains`, `starts_with`, and `ends_with`. The
   [reference](../documents.md#results-that-are-cut) lists it. An expression
   has at most 1,024 bytes, 200 parts, and 32 levels, and a run at most a
   million steps that count values visited or copied and text compared.
   There is no function that joins texts, so a query cannot assemble a
   withheld credential from parts. A query that cannot be used is answered
   with what is wrong, where, and an example.
9. **The log** has `/mcp query` with the service's name, under the checks of
   0100, never the handle or the query.
10. **One variable.** `CROFFLE_MCP_RESULT_BUDGET` sets the characters, from
    3,000, which the notes need, to 32,768. `0` leaves only the 32 KiB limit.
    Anything that is no number means 8,000.
11. **Guidance.** The bot is told to ask the tool for little first, then to
    query what is held, and never to call a tool that changes something again
    to see more of its answer.

## Alternatives considered

- **The `jmespath` crate** (0.5.0 of 2026-01-19, MIT, maintained; its only
  runtime dependencies are `serde` and `serde_json`, and its build adds
  `slug`). Not chosen: it has no limit on nesting or work. In a trial with a
  2 MiB stack and a debug build, 400 nested parentheses overflowed the stack,
  which ends the whole engine, and an expression of 175 bytes made an array of
  8 million entries out of two. A shorter limit on the expression does not
  help against the second, and a running query cannot be stopped from outside.
  Using only its parser would still leave the first.
- **Other crates for JMESPath.** Not evaluated in depth: forks of that crate,
  or little used.
- **Only cutting, without a query.** Not chosen: the model would call the tool
  again, which costs more and may repeat a change.
- **A file the model can read.** Not chosen: reading it back costs what the cut
  saved, and results would lie on a disk.
- **Holding results in PostgreSQL.** Not chosen: data of outside services would
  be kept, and backed up, for a passing convenience.
- **Keeping only `content` and `structuredContent` as the form of a cut
  answer.** Not chosen: with JSON inside a text, escapes take room from
  records, and a query would start from another structure than the one shown.
- **`sort_by` and the other functions.** Left out to keep the language small.
  They can be added within the same limits.

## Consequences

- A large result costs about a quarter of what it did, once instead of up to
  twice. A bot that needs all of it now needs several steps.
- A model may take a cut result for all of it, or write a query the subset
  lacks. The notes and `invalid_query` are there for that. How well the real
  CLIs follow them is not tried.
- Up to 64 MiB more memory in the engine. It is shared, so a bot with many
  large results can push out those of others, which then get `invalid`.
- After a restart, or when several engines share a database, a handle of
  another process is `invalid`.
- A new sign-in, address, command, or caller makes earlier results of that
  server unreadable. A new name does not.
- Not run against a real MCP server or a real AI CLI. The amount of tokens
  saved in real chats is not measured.

## Open questions

- Whether the owner accepts the drafted details.
- Whether 8,000 characters and one hour fit real use, and whether `sort_by` is
  missed.
- Whether long answers of other agent tools should be cut and held in the same
  way.
