# 0225 — Organize into existing subfolders

- Status: proposed
- Amended in part by proposed
  [0412](0412-persona-aware-organize-and-automatic-filing.md): already-filed
  chats that were never manually placed may move, with their original
  parents retained for undo.
- Date: 2026-12-27
- Deciders: project owner
- 2026-12-31: amended by proposed [0391](0391-strict-filing-and-a-folder-with-the-title.md).
- Supersedes only the top-level filing restriction in item 1 of
  [0211](0211-organize-folders-first.md).

## Context

The user asked Organize to file matching loose bot chats into existing
subfolders. A title such as “Travel” alone cannot distinguish a client's
travel from the user's own.

## Decision

Use matching existing folders down to level eight, counting the top level
as one. The following details are proposed:

1. Keep the eligibility rules of [0155](0155-organize-with-bounded-chat-context.md).
   Never offer or file shared rooms, already filed, manually placed, pinned,
   archived or channel-only chats. One chat can join an existing folder.
   Creating a folder still needs two chats and creates only a top-level
   folder, never a chain of folders.
2. Offer whole paths, skipping any with an archived component or a title
   the secret guard rejects. Number destinations from one for this prompt
   only. For example, `Existing folders: [{"folder":1,"path":["Work","Client","Travel"]}]`
   and `Folder topics: [{"folder":1,"topics":["flights"]}]` describe the
   same destination. Keep [0176](0176-organize-by-chat-and-folder-topics.md)'s
   direct-member topic rules. Never send database IDs. Keep one helper run,
   at most 8 KiB for all folder data within 64 KiB for the whole prompt.
3. Accept `{"folders":[{"folder":1,"chats":[1]}]}` for an offered destination
   or a group named by title as before. A title alone matches a top-level
   folder first, otherwise a unique final path component. Reject an ambiguous
   answer rather than guess or make a duplicate. Local grouping by shared
   title words follows the same naming rule for omitted chats or when the
   helper is unavailable or its answer unusable. Skip ambiguous local groups.
4. Under the tree lock, recheck chat eligibility and the visibility, IDs
   and titles of every component against the original selection. If the
   destination changed, leave the chat loose rather than substitute another
   folder, even one with the same path.
5. Keep the stable folders-first order among siblings below pins, including
   [shared rooms](0224-private-folders-for-shared-rooms.md) alongside chats.
   Undo still reverses the last filing and ordering together, once within
   an hour, leaving existing folders intact.

## Alternatives considered

Sending only the last title hides the distinction between branches. Parsing
paths from a title would give punctuation in ordinary names a second meaning.

## Consequences

Parent titles and their relationships can now reach the helper provider.
Long paths leave less space for other destinations and topic hints. Undo
cannot retract that disclosure. No migration is needed.

## Open questions

None yet.
