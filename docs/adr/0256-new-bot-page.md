# 0256 — New bot page

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending)
- Owner direction: bot setup and import are too complex for a modal.
- Amends [0092](0092-default-model-in-settings-and-for-a-new-bot.md)
  item 4 only for presentation. Extends [0201](0201-import-a-bot.md).

## Context

Creating a bot from scratch needs only a name. Importing one can mean
checking long documents and private conversations from several sources.
Showing both tasks together makes even simple setup hard to scan.

## Decision

Use one workspace page at `/chats/new-bot` with visible navigation.
Show the name, optional model and a way to start an import. Switch to
[import review](../documents.md#review-and-continue) in place of those
fields, not over them. Keep both drafts in memory across steps.

**Back to setup** doesn't apply a selection. Require review and **Use
selection** or removal of an unfinished import before **Create bot**.
Only that last action creates a bot. Neither step adds draft data to
the address or a separate browser history entry.

## Alternatives considered

A larger dialog still mixes setup with review and offers little extra
room on a phone. Separate addresses for the steps would imply that a
link could reopen a private selection.

## Consequences

Browser Back leaves creation rather than stepping through review.
Leaving the page loses unsaved work. [Node preview exposure](../security.md#bot-import)
and [import limits](0255-long-bot-imports.md) are unchanged.

## Open questions

None yet.
