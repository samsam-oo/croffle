# 0211 — Organize folders first

- Status: proposed
- Amended in part by proposed
  [0412](0412-persona-aware-organize-and-automatic-filing.md): eligibility,
  prior-parent undo and automatic filing; stable folders-first manual
  ordering remains.
- Date: 2026-12-27
- Deciders: project owner
- 2026-12-31: amended by proposed [0391](0391-strict-filing-and-a-folder-with-the-title.md).
- Supersedes only the one-level folder restriction of
  [0074](0074-flat-chats-folders-and-a-helper-model.md).

## Context

The user asked for folders above chats after pressing Organize, including
inside subfolders. Filing related chats alone leaves mixed lists, and
0074 allows no subfolders. Chats still share one list across bots.

## Decision

Put folders before chats at the top level and inside every folder on
Organize. The following details are drafted, not owner-approved:

1. Keep the second press and existing filing rules. Only top-level folders
   are filing destinations. The helper neither nests folders nor orders
   rows. Keep the disclosure limits of [0155](0155-organize-with-bounded-chat-context.md)
   and [0176](0176-organize-by-chat-and-folder-topics.md).
2. After filing, order each visible sibling list once, including inside
   closed folders. Keep pins separate above the list. Preserve relative
   order among folders and among chats. Save the result in the engine;
   manual reordering still works afterward.
3. Undo covers filing and ordering together, including runs that change
   only order. Only when neither changes does Organize return a helper
   error or, without an error, ID 0.
4. New folders start at the top level. Move an existing folder into or
   out of another with its contents. Reject cycles and moves that put
   any folder deeper than level eight, counting top-level folders as one.

## Alternatives considered

Sorting every time the list is drawn would override manual ordering.
Sorting only when the helper finds matches would leave mixed lists when
all chats are already filed.

## Consequences

Migration `0110_chat_subfolders.sql` adds an optional parent to a folder;
existing folders stay at the top level. Migration `0111` adds order data
for Undo. Neither change restores the bot-specific trees of
[0047](0047-chat-explorer-and-group-chats.md). See the
[chat tree contract](../security.md#chat-explorer-and-group-chats).

## Open questions

None yet.
