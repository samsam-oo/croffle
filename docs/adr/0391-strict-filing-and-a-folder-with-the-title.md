# 0391 — Strict filing, and a folder with the title

- Status: proposed
- Superseded in part by proposed
  [0412](0412-persona-aware-organize-and-automatic-filing.md): automatic
  filing may create folders and move related eligible chats, manual
  Organize may re-file machine placements, and bounded bot identity hints
  reach the helper. Existing-folder matching remains strict.
- Date: 2026-12-31
- Deciders: project owner
- Owner requirements, from user feedback: Organize puts a chat into an
  existing folder only when the same project, product or topic is clear,
  never for a broad field or one shared word, and otherwise leaves it. The
  request that names a new chat also picks its folder from the existing ones,
  or none, by the same rule and without another model call. An unreadable
  answer still names the chat. Names are untrusted data.
- Drafted: everything else below, including what is dropped.
- Supersedes [0383](0383-first-message-title-and-filing.md) in part: local
  title matching, the recurring-topic folder, "no disclosure" and "not in
  saved order".
- Amends [0176](0176-organize-by-chat-and-folder-topics.md) (broad
  categories), [0211](0211-organize-folders-first.md) (filing rules, not the
  order) and [0225](0225-organize-into-existing-subfolders.md) (a title no
  longer selects an existing folder).

## Context

Organize told the helper to prefer existing folders and, in a last pass, to
join chats of a merely shared field to them. A group it named by title, and
one the engine made from a single shared word, also went into an existing
folder with that name. Folders filled up with unrelated chats.

Filing a new chat did the opposite. It compared the letters of the title
with folder names and a few member titles, so a synonym, another language or
a different wording found nothing. It also skipped every chat with a row in
`chat_order`. A reorder or Organize writes such a row for _every_ listed
chat, so moving any other item while a new chat waited for its title left
that chat unfiled.

## Decision

1. One rule, in the same words, for both requests: an existing folder takes
   a chat only when what is shown of the folder makes clear that both are
   about the same project, product or specific topic. A shared broad field,
   kind of task, language, bot or single word is not enough. When unsure,
   use no existing folder.
2. In Organize the helper selects an existing folder by its number only. One
   chat is still enough. Its groups by project and by broader field are new
   folders of two or more chats. A new group whose title is that of a
   visible folder at any level is dropped, and its chats stay where they
   are. This applies to the engine's own grouping by shared title words as
   well, so that grouping never fills an existing folder. Two groups with
   the same new title in one answer still share the folder made for it.
3. The title request also lists existing folders: numbered paths of visible
   folders, most recently used first, at most 100 and 4 KiB of JSON, without
   archived, catch-all or guard-rejected ones and without database IDs or
   chat titles. No folders are listed for a chat that could not be filed
   anyway. The answer is `{"title":"…","folder":n}` with a number or `null`.
4. Read that answer leniently. A plain one-line answer is a title as
   before. JSON may have text or a code fence around it, and a title is
   taken from JSON that breaks off after it. An unknown number or anything
   else in `folder` means no folder. The title passes the same checks as
   before; without a valid title nothing is stored.
5. File under the tree lock with the title, after checking the IDs, titles,
   parents and visibility of the whole path again. Keep the other conditions
   of 0383: the switch, the original first message, an active device, and a
   chat that is loose, unpinned, visible, not primary, not a connected app's
   and never moved by hand.
6. A row in `chat_order` no longer prevents filing. It does not tell who was
   moved. Moving the chat into or out of a folder and pinning it still win.
7. Automatic filing no longer creates folders and no longer matches words.
   The helper's choice, "none" included, is the only mechanism: a folder
   made from one recurring word would file the chats the helper left out,
   which rule 1 forbids. People and Organize make folders.

Confirmation, limits, new-folder grouping and undo of Organize are unchanged.
There is no migration.

## Alternatives considered

- Keep word matching as a fallback when the helper picks none: not chosen.
  It would overrule a deliberate "none" on weaker evidence.
- File a dropped group into the folder with its title: not chosen. The
  helper was shown that folder and did not select it by number.
- Make a second folder with the same title: not chosen. Namesakes confuse.
- Send keywords of the folders' chats with the title too, as Organize does:
  not chosen. It would send words from other chats with every new chat.
- Mark a chat as placed by hand when it is reordered: not chosen. Organize
  would then skip chats that people only sorted.

## Consequences

With automatic filing on, folder names and their nesting now go to the
helper's provider with each new chat, which may differ from the bot's
provider. Undo cannot take that back. Turning the switch off stops it.
The secret guard is no privacy filter. The request grows by up to 4 KiB.

The engine enforces the numbers, limits and rechecks, but whether a match is
clear is up to the helper. Injected text can at worst choose a wrong
existing folder or a wrong title. A folder whose name says little ("Q3") is
rarely chosen for a new chat. A chat that a person only reorders in the
seconds before its title arrives can still be filed. Without folders nothing
is filed until a person or Organize makes one.

The rules are tested with fake helpers. They have not been tried with a real
model.

## Open questions

- Should the title request also carry folder topic keywords, so that folders
  with opaque names can be chosen?
- Should filing create folders for recurring topics again, by the helper's
  choice?
