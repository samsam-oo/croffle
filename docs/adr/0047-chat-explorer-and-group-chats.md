# 0047 — Chat explorer: several chats per bot, folders, and group chats

- Status: proposed
- Amended in part by [0377](0377-mentions-anywhere-and-multiline-answers.md)
  (proposed, owner clarification 2026-12-31): user-prose mentions, the picker
  and highlighting work at any position; command parsing and AI follow-up
  prefixes retain their existing guards. Historical text below is unchanged.
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part:
  [0016](0016-m2-core-pairing-events-chat-approvals.md) item 2 (one
  session per bot: a bot now has many chats, and a group chat is shared
  by several bots);
  [0027](0027-conversation-first-workspace.md) items 2 and 3 (the
  roster rail becomes the chat explorer, and a chat row, not a bot,
  opens a conversation);
  [0031](0031-bot-documents-memory-and-search.md) items 10 and 11 and
  [0038](0038-built-in-memory-skill.md) (a group turn gets the
  answering bot's SOUL only, without MEMORY or the memory skill, and the
  idle review ignores group chats);
  [0039](0039-agent-history-task-skill-and-node-tools.md) items 1 and 2
  (a group turn may use only `/history`, over that group chat);
  [0029](0029-per-conversation-model-choice.md) and
  [0040](0040-account-and-model-for-this-chat.md) (no model, account,
  effort, or Fast mode choice for a group chat);
  [0023](0023-agent-channel-tools.md) and
  [0044](0044-scheduled-reminders-and-prompts.md) (no channel tools and
  no schedules in a group chat); and
  [0035](0035-screen-with-the-open-conversation.md) items 2 and 4 (the
  screen panel starts over per chat, and "Back to bots" becomes "Back
  to chats"). The rest of each stands; for direct chats nothing
  else in them changes.
- Amended in part by:
  [0103](0103-compact-mode-for-the-chat-list.md) (proposed), only in item
  3: with Compact Mode off a chat's row has a second line with its latest
  message, and in both views a badge counts messages that came in since
  the page was opened. The text below is unchanged.
- Amended in part by:
  [0071](0071-nodes-in-settings-and-a-floating-screen.md) (proposed),
  only where a chat has a screen panel: the screen floats over the open
  chat, still per chat, and in a group chat it opens for whichever
  member uses a screen. The rest of this ADR stands.
- Amended in part by:
  [0085](0085-lead-answers-and-may-bring-in-others.md) (proposed; the
  owner asked on 2026-12-22 that the lead answer at once and be able to
  bring in others without a mention), only item 12: a turn that may
  bring in others also gets short excerpts of the other members' SOUL.
  The lead answers a message without a leading mention, as items 9 and
  10 say. By its item 10 (owner-directed on 2026-12-22) a group chat has
  no account, model, effort, or Fast mode choice, as items 10 and 13
  here already said before 0063 brought it back. The rest of this ADR
  stands.
- Amended in part by [0288](0288-mention-any-of-your-bots-in-any-chat.md) (proposed): a leading mention may also name a bot that is not a member.
- Superseded in part by: [0083](0083-names-instead-of-internal-ids.md)
  (proposed; the owner directed on 2026-12-22 that the app show no
  internal IDs), only in item 10: the draft shows a name, not `@#<id>`,
  also when it is ambiguous. What the engine accepts stands.
- Builds on: [0024](0024-tonal-chat-app-design.md) (tonal direction),
  [0037](0037-send-during-a-reply-and-paged-history.md)
  (one reply at a time per session, the follow-up queue, paged history),
  and [0043](0043-resizable-workspace-panes.md) (the resizable left
  pane).
- Note: on 2026-12-20 the owner directed (summarized; owner-directed,
  not drafted defaults):
  - several conversations with one bot, with each bot in the sidebar
    acting like a folder that opens its list of chats;
  - folders inside folders to organize chats;
  - group chats;
  - a left pane like Visual Studio Code's Explorer, but without the
    Activity Bar: "only the chat part";
  - and, asked which scope should actually work in this change, chose:
    several chats per bot with nested folders, search, pinning,
    archiving, and moving, plus group chats in which a lead bot answers
    by default and an `@` mention names another bot, with a bot's
    private memory never shared into a group automatically; top tabs
    excluded, and real engine and storage changes rather than a visual
    rearrangement of the existing conversations.
  The owner also agreed to archiving instead of deleting a chat, since
  the event log is append-only. Later the same day the owner asked for
  a much simpler folder design: no Move button, menu item, or dialog
  anywhere, with chats and folders dragged directly, naturally on both
  desktop and mobile.
- These directions do not accept this ADR as a whole. Everything else
  below (storage, migration, the API, names and limits, the default
  titles, mention syntax, what a group turn receives and may do, the
  layout details, keyboard and drag behavior) is drafted for this
  change and not approved by the owner.
- Note (2026-12-20): at the owner's request, a chat row (in the tree,
  under "Pinned", and in search results) now shows its live state as a
  colored icon instead of words: a spinning icon while replying or
  running, unless reduced motion is preferred, and a static icon for
  needs approval, failed, and done. The row's accessible name and
  tooltip still say the state in words. The summary on collapsed
  ancestors is unchanged; item 3 otherwise stands.
- Note (2026-12-20): the user asked that typing `@` in a group message
  offer the participants instead of a red error, and that a valid
  leading mention get a soft blue background. Drafted, not
  owner-approved: while a group draft starts, after any whitespace,
  with `@` and the caret is still in that first word, a "Participants"
  list under the field offers the matching members, named as in the
  "Mention" menu. Focus stays in the field; Up and Down move, Enter or
  a click puts that member's mention (item 10) and one space in place
  of the typed word, keeping the rest of the draft, and Escape closes
  the list. Shift+Enter still adds a line, and an Enter that ends an
  input method composition only ends it. A leading `@` that names no
  member is no longer shown as an error: the field has no red state,
  Send stays disabled and Enter sends nothing, and the list reads "No
  matching participants" when nothing matches. A leading mention that
  names exactly one member by the rules of item 9 has a soft blue
  background in the field, in the sent message, and in a reply that
  starts with one (as a question of
  [0054](0054-one-visible-question-between-group-members.md) does); the
  text shows as written. An `@` later in a message, in code, or naming
  no member, and every direct chat, are unchanged, and there is no
  completion in the middle of a message. "Mention a participant" stays.
  The engine is unchanged and still refuses an unknown or ambiguous
  mention (item 9); item 10 otherwise stands.
- Note (2026-12-20): at the user's request, "New group chat" lists the
  bots under a "Search bots" field as one list, each row with the bot's
  avatar, name, and checkbox; choices stay when the search changes,
  and the count of chosen participants shows. "Replies by default"
  (the lead, at first the first chosen bot) and the optional "Chat
  name" (left empty, the chat is named after its participants) sit
  under "Chat options", closed at first. Nothing else in creating a
  group changes (items 1 and 7).
- Amended in part by:
  [0054](0054-one-visible-question-between-group-members.md)
  (proposed; the user asked on 2026-12-20 that a bot in a group can ask
  another member there): the bot answering a user's message may ask one
  other member once, visibly in the room, by starting its finished
  reply with that member's mention and a question, and that member
  then answers as a group turn with nothing more than item 12 gives,
  at most once per user message (items 9 and 12);
  [0055](0055-new-chats-open-at-once-and-the-ai-names-them.md)
  (proposed; the user asked on 2026-12-20 that "New chat" open a chat
  at once and that the AI name it): "New chat" creates and opens a
  direct chat without a form (item 3), its first AI reply may set the
  title once through an agent-only `/chat` action while a rename by
  hand always wins, and the first-message fallback stays (items 5
  and 7); and
  [0057](0057-archived-chats-in-settings.md)
  (proposed; the user asked on 2026-12-20 that archived items move to
  Settings per bot and open only after a restore): the explorer has no
  "Archive" section, and archived chats and folders, with everything
  below an archived folder, leave the tree, "Pinned", and search;
  Settings → "Archived chats" lists them per bot and group chats
  separately, with title, metadata, and "Restore" only, and a chat's
  conversation stays hidden until it is restored (items 3 and 6). The
  rest of this ADR stands.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat, with no separate handling):
  items 10, 12, and 13 no longer limit a group turn. It gets the same
  tools, built-in guidance, active skill index, approvals by the acting
  bot's policy, typed commands (after a leading mention, for that
  member), and account and model choice as a direct turn. What stays
  is item 12's fresh session, SOUL, members, and room transcript, with
  no MEMORY, USER, other documents, or direct chat history given
  automatically, and the idle review still skips groups. The rest of
  this ADR stands.
- Amended in part by:
  [0064](0064-several-group-members-answering-at-once.md) (proposed;
  the owner asked on 2026-12-20 for `@all` and several leading
  mentions, answered concurrently): in item 9 a message may start with
  several mentions, `@all` among them, and every addressed member
  answers it at once, while an unknown or ambiguous mention anywhere in
  the prefix is still refused with `invalid`; in items 10 and 11 such
  a batch is the chat's one current reply, Stop stops all of it, and
  the model picker is replaced while a draft addresses several
  members. Without a mention the lead still answers. The rest of this
  ADR stands.
- Amended in part by:
  [0066](0066-one-chats-list-with-group-chats-as-roots.md) (proposed;
  the owner asked on 2026-12-20 for one "Chats" list of bots and group
  chats in an order set by dragging, and suggested that a group, like a
  bot, hold several chats with depth below it): in items 1 to 4 a group
  becomes a root with a name, fixed members and lead, its own folders,
  and several chats ("General" first), each its own session; one
  "Chats" section replaces the bot rows and the "Group chats" section;
  bots and groups are interleaved in one order kept in the engine; and
  a chat or folder moves only within its own bot or group. Item 7 gains
  `group_id`, `group_title`, `order`, and the `group_chat`, group
  `folder`, `rename` `group`, and `reorder` changes, and migration
  `0032` splits existing group chats and folders into groups. The rest
  of this ADR stands.
- Superseded in part by:
  [0074](0074-flat-chats-folders-and-a-helper-model.md) (proposed; the
  owner asked on 2026-12-22 for a flat list with optional folders):
  item 3's tree of bots, item 4's nested folders scoped to one bot or
  the groups, and the folder rules of items 6 and 7. All chats stand in
  one list, folders have one level and hold any chat, a new chat is a
  draft without a group form, and group chats are named automatically
  too (item 5). The groups 0066 added are gone again: a group chat is
  only a chat with several bots. Chats, group chats, pinning,
  archiving, and moving without a Move button, menu item, or dialog
  stand.

## Context

Until now each bot had exactly one session (`croffle.sessions` held a
unique `bot_id`), and the left pane listed bots, each opening that one
conversation. The owner wants several conversations per bot, folders
within folders, and conversations with several bots at once, arranged
like an editor's file explorer but in the calm tonal style of
[0024](0024-tonal-chat-app-design.md), without the Activity Bar or tabs
of such an editor.

A group chat raises questions a direct chat does not: which bot
answers, what each bot may see, and whether a bot's private context
(MEMORY, documents, skills, tools) leaks into a room other bots and
their outputs share. A bot's documents and tools are scoped to that bot
([0031](0031-bot-documents-memory-and-search.md),
[0039](0039-agent-history-task-skill-and-node-tools.md)); a group must
not widen that scope.

## Decision

1. **Chats (owner-directed; storage drafted).** A **chat** is one real
   engine session with its own event history, used through the same
   socket messages as before. A **direct chat** belongs to one bot; a
   bot has any number of them. Each bot keeps exactly one **primary**
   direct chat, named "General" by migration and for new bots; it is the
   one `GET /api/bots` still lists as the bot's `session_id`, so the
   bot list and its clients keep their shape. A **group chat** has
   2 to 64 distinct existing bots as **members**, fixed when it is
   created, one of them its **lead**.
2. **Storage (drafted).** Migration `0026_chat_explorer.sql` drops the
   unique `bot_id` of `croffle.sessions` and adds `is_primary` (one
   primary direct chat per bot, enforced by a partial unique index;
   existing sessions and those of new bots are primary, every other
   chat not), `members` (empty for a direct chat; the members, lead
   included, for a group), `title` (`General` by default), `folder_id`,
   `pinned`, and `archived`. `bot_id` is the direct chat's bot or the
   group's lead. New table `croffle.chat_folders` holds
   `id`, `bot_id` (`NULL` for group chat folders), `parent_id`, `title`,
   and `archived`.
3. **Explorer in the existing left pane (owner-directed; layout
   drafted).** The left pane, with its brand, controls, and resizing
   ([0043](0043-resizable-workspace-panes.md)), becomes a nested tree in
   the tonal style: no Activity Bar, no tabs, and no new pane. From the
   top: a "Search chats" field, then collapsible sections: "Pinned"
   (only while a chat is pinned; shortcuts, the chat also stays in its
   place), "Group chats" (group folders and group chats, with "New
   group chat" and "New group folder"), the bots (each an expandable
   row whose accessible name starts with the bot's name, holding its
   folders and direct chats, "General" first, with "New chat for
   <Bot>" and "New folder for <Bot>"; "New bot" stays), and "Archive"
   (only while something is archived, collapsed at first). The default
   bot starts expanded with its "General" row. Folders sort by title,
   chats after them by latest activity. Rows are one line: the title
   (first in a chat row's accessible name) and a live state such as
   "Replying" or "Needs approval", also summarized on collapsed
   ancestors; there are no unread counts, and a last-message preview is
   only an accessible description. "Actions for <title>", a right
   click, Shift+F10, or the context-menu key opens a row's menu: for a
   chat Open chat, Rename, Pin or Unpin, and Archive or Restore; for a
   folder New chat, New folder, Rename, and Archive or Restore; for a
   bot Open chat, New chat, New folder, and Copy bot
   name. F2 renames; arrow keys, Home, and End move through the tree,
   Right and Left open, close, or go to a child or the parent. Search
   lists matching chats flat, archived ones included, by title, bot or
   participant names, and folder path. Which rows are open lives in page
   memory; the open chat's ancestors open on their own. A chat row
   opens that chat in the existing conversation pane; on a narrow
   screen the tree is the full-width list and opens the conversation as
   a bot row did before
   ([0027](0027-conversation-first-workspace.md) item 3), with row
   actions always visible on touch screens; the chat's "Back to bots"
   becomes "Back to chats" and returns focus to the chat's row. Screen
   stays with the open conversation
   ([0035](0035-screen-with-the-open-conversation.md)) and starts over
   per chat: opening another chat, of the same bot or not, closes any
   viewer, and a group chat's panel serves its lead.
4. **Folders (owner-directed nesting; rules drafted).** Folders nest up
   to 8 levels. A folder's scope never changes: one bot's folders hold
   only that bot's direct chats and folders, and group chat folders only
   group chats and group chat folders. A chat or folder moves only
   within its scope, to the root of that scope or into a folder of it,
   never into itself or below itself. A chat or folder row is dragged
   with a mouse, or after a long press on a touch screen, onto a folder,
   a bot (its root), or the "Group chats" header (the group root) of the
   same scope; only such valid targets accept it. From the keyboard,
   Ctrl+X or ⌘X on the focused chat or folder picks it up, Ctrl+V or ⌘V
   on a valid target moves it there, and Escape cancels; Enter and tree
   navigation work as before. The engine enforces scope and depth; the
   database also enforces scope with composite foreign keys.
5. **Titles (drafted).** Titles are 1 to 80 characters after trimming,
   without control characters or credential-shaped text (the secret
   guard). A new direct chat defaults to "New chat"; while its title is
   still "New chat" the tree shows the start of its first user message
   instead (since [0055](0055-new-chats-open-at-once-and-the-ai-names-them.md),
   proposed, its first AI reply may name it once). Chats and folders
   can be renamed; the primary chat too.
6. **Pin, archive, and move (owner-directed; mechanics drafted).**
   Pinning only adds a shortcut. Archiving is organizational and only
   hides: it is a flag on one chat or folder, nothing is deleted, and
   an archived chat stays readable and usable, and can be restored.
   Archived items leave the tree for the "Archive" section; while a
   folder is archived, everything below it moves out of sight with it
   without being archived itself, and creating or moving into an
   archived folder is allowed. Moving works only by dragging or the
   keyboard cut and paste of item 4; there is no Move button, menu
   item, or dialog. Any chat, the primary one included, can
   be renamed, moved, pinned, or archived and stays the bot's primary.
   Limits: 4096 chats and 1024 folders per engine (else `limited`).
7. **Tree API (drafted).** `GET /api/chat/tree` returns
   `{"folders":[{"id","bot_id","parent_id","title","archived"}],"chats":[{"id","bot_id","members","title","folder_id","pinned","archived","activity"}]}`
   with every ID and `activity` (the cursor of the chat's latest event,
   or 0) as JSON numbers; it never exposes which chat is primary.
   `POST /api/chat/tree` takes one change and answers `{"id"}`:
   `{"op":"chat","bot_id","members","title","folder_id"}` (for a group,
   `bot_id` is the lead and `members` lists every member; `[]` for a
   direct chat), `{"op":"folder","bot_id","title","parent_id"}`
   (`bot_id` `null` for a group chat folder), `{"op":"rename","kind":
   "chat"|"folder","id","title"}`, `{"op":"move","kind","id",
   "folder_id"}`, `{"op":"pin","id","pinned"}`, and `{"op":"archive",
   "kind","id","archived"}`. Both routes need an active device key
   (`401` without one, `403` for a node key); the body is JSON of at
   most 4 KiB, and a bad title, members list, scope, depth, cycle, or
   unknown ID is `invalid`. Each change appends a `chat_tree` event
   (bot, session, and approval `0`, empty text, the device as actor)
   that tells every device to fetch the tree again; titles never enter
   the event log.
8. **Shared by every device, nothing kept in the browser (drafted).**
   The tree, titles, pins, and archive state live in the engine and are
   the same on every paired device. The app keeps no chat data on the
   device; which rows are expanded and each chat's unsent draft live in
   page memory and end with a reload.
9. **Who answers in a group (owner-directed; syntax drafted).** By
   default the lead answers. A message that starts (after any
   whitespace) with `@Name` followed by whitespace or its end is
   answered by exactly that member, matched case-sensitively by the
   longest exact member name; `@#<id>` names a member by its bot
   number when names are ambiguous. A leading `@` that names no member,
   ties between equally long names, or names a bot outside the group is
   refused with `invalid` and nothing is stored. The text is stored and
   sent as typed, mention included. Only one bot answers a message, and
   bots never call each other on their own. A group's `user` event and
   every event of the reply carry the answering bot's `bot_id`, so the
   log tells the speakers apart.
10. **Group conversation view (drafted).** The header shows the title
    and a "Participants" list with the lead marked "(lead)", and names
    who is replying. "Mention a participant" beside the field opens a
    "Mention" menu (lead first) that puts `@Name ` (or `@#<id> ` when
    a name is ambiguous) at the start of the draft; the field's hint
    says the lead answers otherwise. Replies show the answering bot's
    avatar and name, and a user message shows "To <Bot>". Connect AI
    and the account, model, effort, and Fast mode choice are absent;
    Stop stays.
11. **One room, one reply at a time (drafted).** A group chat is one
    session: its messages share the follow-up queue and the one reply
    at a time of [0037](0037-send-during-a-reply-and-paged-history.md),
    whichever bot answers, and Stop and paged history work as in a
    direct chat. Channel intake keeps using the default bot's primary
    chat.
12. **Group isolation (owner-directed that private memory is not shared
    automatically; mechanics drafted).** Every group turn runs in a
    fresh CLI session that is never stored or resumed, on the answering
    bot's own ordered steps with their fallback. It receives the
    answering bot's name and SOUL as its identity, the participants'
    numbers and names, and a bounded transcript of the room marked as
    untrusted data: up to the 40 newest user messages and finished
    replies before the current message, each named by its speaker and
    clipped to 2000 bytes, at most 24 KiB in all, oldest dropped first.
    It never receives the bot's MEMORY, documents, active skill index,
    or the built-in memory skill, nor any direct chat's history. The
    idle review neither reads nor waits for group chats, so nothing
    from a group reaches MEMORY on its own.
13. **Commands in a group (drafted).** In a group the agent may use
    only `/history`, scoped to that group chat with each result naming
    its speaker. Node actions, channel tools, `/doc`, `/task`,
    `/skill`, `/nodes`, `/schedule`, work between bots and check-back
    reminders ([0045](0045-check-back-reminders-and-work-between-bots.md),
    proposed; their briefs go to a bot's primary chat), and the channel
    helper are refused by the engine, so no approval can arise from a
    group turn. A user's `/run`, `/read`, `/write`, `/computer`, or any
    other slash text in a group is plain chat for the answering AI,
    never a node action or approval. A group chat has no model, account,
    effort, or Fast mode choice for one chat; a message carrying one is
    refused with `invalid`. Direct chats keep everything they had, and
    their `/history` still reads only the current chat.
14. **Rollout (drafted).** Engines from before this change assume one
    session per bot and know nothing of group members, routing, or
    isolation. Before any second chat or group chat is created, every
    older engine writing to the same database must be stopped; a
    rolling upgrade with mixed versions was not tried and must not be
    assumed safe.

## Alternatives considered

- Bots as the only level, one list of chats under each bot, no folders:
  the owner's first sketch, extended by the owner to folders inside
  folders.
- An Activity Bar with separate views (documents and memory, nodes) and
  tabs above the conversation: rejected by the owner for now; only the
  chat part is wanted.
- Rearranging the existing one-chat-per-bot list as a tree without
  engine changes: offered and not chosen by the owner.
- Several chats per bot without group chats: offered and not chosen by
  the owner.
- Deleting chats: not chosen; the event log is append-only and deletion
  needs a retention decision of its own. Archive hides instead.
- Every member answering every group message, or bots calling each
  other: not chosen; it multiplies cost and turns, and needs a loop
  limit. One answer per message, chosen by the lead or a leading
  mention, is the drafted default.
- Giving group turns the answering bot's MEMORY, documents, or tools:
  not chosen; the owner directed that private memory is not shared into
  groups automatically, and a room shared with other bots and their
  outputs is a wider prompt-injection surface.
- Resuming a provider session per bot and group: not chosen; a resumed
  session would carry what the bot saw elsewhere and miss what other
  members said. A fresh session with the room transcript is simpler to
  bound.
- Changing members after creation: not chosen for now; new members
  would see a history written without them in mind. Create a new group
  instead.
- Bot-to-bot delegation and scheduled continuation inside a group: not
  chosen; both stay outside group chats.
- Remembering expanded folders or the open chat on the device: not
  chosen; no chat data is kept in the browser
  ([0007](0007-pairing-and-authentication.md)).

## Consequences

- One bot can hold many separate conversations, and several bots can
  share one, through the same socket, queue, and paged history.
- `GET /api/bots` keeps its shape, so older clients still find each
  bot's primary chat; new chats and groups appear only through
  `GET /api/chat/tree`.
- Group turns cost a fresh CLI session and up to 24 KiB of transcript
  every time; a member remembers nothing between turns beyond the
  transcript and its SOUL.
- SOUL is shared with the other members of a group through what the
  answering bot writes; MEMORY, documents, and skills are not.
- The transcript is untrusted data, and the members' replies in it are
  model output that may quote prompt injection; the drafted defense is
  the missing tools, not a guarantee about the model.
- Schedules, channel tools, node actions, and documents remain features
  of direct chats.
- Archived chats keep their events forever, like every other event.
- Mixed engine versions on one database are not supported for this
  change (item 14).

## Open questions

- Whether bots should ever answer one another in a group, with what
  turn limit.
- Whether group members can change after creation.
- Whether a group may opt in to a member's MEMORY or tools, and how
  that would be approved.
- Deleting chats and their events.
- Whether the transcript bounds suit long rooms.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
