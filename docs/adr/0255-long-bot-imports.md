# 0255 — Long bot imports

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending)
- Owner direction: import text longer than 8,192 bytes without having
  to shorten or deselect it first.
- Extends [0201](0201-import-a-bot.md). Supersedes the body limit and
  long-document context handling in [0031](0031-bot-documents-memory-and-search.md)
  items 3 and 10. Amends [0039](0039-agent-history-task-skill-and-node-tools.md)
  item 4 for imported drafts only.
- Superseded in part by
  [0275](0275-learned-and-imported-skills-on-by-default.md) (proposed): in
  item 4, imported skills start enabled unless they exceed 8 KiB. The limits
  stay.

## Context

A personality can exceed the old limit just by combining identity and
voice from two files. Users could preview the text but not keep it in
its intended document. A skill can also be worth keeping even if it is
too long to approve.

## Decision

1. Use the existing document limit of 65,536 UTF-8 bytes each for SOUL
   (identity first when combined), MEMORY and each imported skill body.
   Store the reviewed text intact. Reject larger selections rather than
   cutting, reordering or splitting them into notes. Keep the [import
   request limits](../documents.md#import-api): 1 MiB without notes or
   chats, 32 MiB otherwise. Keep the same secret and ownership checks.
2. Allow editing SOUL and MEMORY at that size in the [profile](../documents.md#bot-profile).
   Allow 648 KiB of JSON on that route for escaped text and a photo.
   Keep the documents API at 128 KiB, USER at 8 KiB and notes at 64 KiB.
3. Give direct chats the start of a long SOUL or MEMORY, up to 16 KiB
   each after escaping. Identify any remainder by document, version and
   byte offset for [paged reads](../documents.md#agent-tool-doc). Don't
   increase automatic learning or approval budgets.
4. Import every skill disabled. Keep summaries at 512 bytes. Keep
   `/skill` creation, replacement bodies and activation at 8 KiB, even
   on Auto. Let the bot read the full draft in pages and shorten it
   before activation. Manual approval shows the entire proposed version.

## Alternatives considered

- Split excess text into notes: changes what the bot treats as its own
  identity, memory or procedure.
- Raise the activation limit too: importing a draft doesn't require
  approving longer instructions or showing only part of them.

## Consequences

The model may not request every page. Put key details first and review
all the text: even material beyond the first prompt can [reach the AI
provider](../security.md#bot-import). Large skill collections can still
exceed the combined request limit.

## Open questions

None yet.
