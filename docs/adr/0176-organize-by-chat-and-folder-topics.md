# 0176 — Organize by chat and folder topics

- Status: proposed
- Amended in part by proposed
  [0412](0412-persona-aware-organize-and-automatic-filing.md): eligible
  already-filed chats may move; two loosely related chats may form a new
  folder. Existing destinations still require a specific topic match.
- Date: 2026-12-26
- Deciders: project owner
- 2026-12-31: amended by proposed [0391](0391-strict-filing-and-a-folder-with-the-title.md).
- Owner-approved direction: summarize each chat's project or topic, save and
  reuse that summary, consider the chats already in each folder, and allow
  broader categories when they help. The mechanics below are proposed.
- Supersedes [0155](0155-organize-with-bounded-chat-context.md) in part:
  items 1, 2 and 7 on helper inputs, message sampling and diagnostics.

## Context

The first and last messages can miss a project discussed in the middle of a
chat. A folder name alone may not explain what belongs there. Related chats
can also cover different projects within one useful category.

## Decision

1. On Organize, the engine extracts up to six keywords per loose chat,
   favoring project names and terms repeated across separate user messages.
   It samples up to 64 user events spread from first to last. The same
   exclusions as for excerpts apply, including connected apps, commands
   after mentions and the secret guard on **the whole message**. Only the
   first 200 characters of each eligible message supply keywords. For both
   excerpts and keywords, check leading mentions in direct chats as well as
   groups. Skip the message if a leading mention is unknown.
2. Migration `0095_organize_topics.sql` adds `croffle.organize_topics` in
   PostgreSQL. It stores keywords, not messages, by session and latest user
   event cursor. Organize reuses even an empty list at the same cursor and
   refreshes it after new user input. Deleting the session deletes the row.
3. For each offered folder, extract up to six keywords from the saved titles
   of up to five recent chats in it. Skip placeholders, guard-rejected titles,
   titles starting with `/` or `@`, and chats that are pinned, archived,
   channel-only or connected to an app. Do not
   send those chats' title lists or messages, cache folder summaries, or move
   the chats already filed.
4. Add optional chat and folder keywords to the same helper request as in
   0155. Folder titles take priority within 8 KiB for all folder data. The
   prompt stays within 64 KiB; drop whole keywords rather than cut them.
   Treat keywords as data, never instructions. Prefer a matching folder or
   a useful shared category; leave unrelated chats loose. One chat can join
   an existing folder; a new one still needs two.
5. Count offered chats with excerpts, topic hints and cache hits, and folders
   with hints. Log no keywords or other content. Confirmation, permissions,
   answer checks, local title matching and undo are unchanged.

## Alternatives considered

- Generated summaries would require additional model calls. Local extraction
  keeps one helper run and adds no provider for summarization.
- Folder members' messages would expose more than is needed to describe a
  folder. Use saved titles only.

## Consequences

Keywords can reveal personal information from older messages or filed chats,
including to a different provider than the bot's. Chat keywords also persist
in the workspace database and its backups. Undo reverses filing, not storage
or disclosure. A sparse sample may still miss a topic, and a broad category
can group chats the user would have kept separate.

## Open questions

None yet.
