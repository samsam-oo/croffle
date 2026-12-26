# 0060 — One USER profile shared by every bot

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0031](0031-bot-documents-memory-and-search.md)
  item 1 (one special document belongs to no bot), item 3 (besides each
  bot's SOUL and MEMORY there is one USER per engine), item 4 (who may
  write USER), items 5, 7, 8, and 9 (USER has no links or sources, is
  not searched or embedded, and `context` answers it too), and item 10
  (the context block and its stamp carry USER); and
  [0038](0038-built-in-memory-skill.md) item 3 (what the built-in
  skill says about where a fact belongs). The rest of both stands:
  SOUL approvals, grants, the idle review's MEMORY-only scope, and the
  bot scope of every other document are unchanged.
- Builds on: [0047](0047-chat-explorer-and-group-chats.md) item 12,
  unchanged: a group turn gets the answering bot's SOUL and nothing
  else of its documents, so it never gets USER either.
- Note: on 2026-12-20 the owner directed (summarized from Korean;
  owner-agreed concept, not drafted details): one USER profile per
  engine, shared by every bot in direct chats, for durable facts the
  user states about themselves, among them their name, how they want to
  be addressed, and general communication preferences; SOUL stays the
  bot's own identity and voice and changes only when the user
  explicitly changes who the bot is; MEMORY keeps confirmed
  experiences and project facts and decisions with pointers; knowledge
  stays in ordinary documents and procedures in skills; group chats
  keep SOUL as their only document and never get USER, MEMORY, other
  documents, document tools, or skills. Everything else below (the
  migration and its row, the limits, the content-only rules, the API
  and prompt shapes, the stamp, the agent's write policy, the guidance
  text, and leaving UI out of this change's scope) is drafted for this
  change and not approved by the owner.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): item 7, agreed by the owner
  earlier, is superseded in part. USER and MEMORY are still never sent
  to a group turn as context, but the agent there has `/doc` and the
  skills, and may read or edit USER on request as in item 5 for direct
  chats. Anything it repeats is seen by the room.
- Amended in part by:
  [0089](0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)
  (proposed): where the user turns it on, USER is also given, only to
  read, to a bot's answers to listed people in Discord and Slack.
- Amended in part by:
  [0090](0090-capture-consolidation-and-skill-learning.md) (proposed),
  only the guidance on where a fact belongs: outstanding work goes to
  tasks, and what the user limits to one chat to that chat's notes.
  Capture, Consolidation, and Skill Learning never read or write USER.
- Note (2026-12-26): [0159](0159-independent-accounts.md) (proposed)
  gives an opted-in bot its owner's USER and its own private memory to
  reason from in shared rooms. These are not the group chats of item 7.
- Superseded in part by [0163](0163-local-accounts-and-friends.md)
  (proposed): one private USER document per local account, not one for
  the entire installation. The display name in a room is not the USER
  document.

## Context

Under [0031](0031-bot-documents-memory-and-search.md) every note
belongs to exactly one bot. What the user says about themselves ("call
me 대표님", "I prefer short answers") therefore lands in one bot's MEMORY
or, worse, in its SOUL, where it reads as the bot's identity. Another
bot does not know it, and the user repeats it per bot. Mixing the
user's profile into SOUL also blurs what SOUL is for: who the bot is,
changed only on purpose.

Forces: the profile is read by every bot's vendor, so it must hold only
what the user chose to say about themselves; group chats are a shared
room where private context is never shared automatically
([0047](0047-chat-explorer-and-group-chats.md)); the idle review is a
separate, tool-less run that must stay limited to MEMORY; and the
existing documents API, versions, guard, and events should not grow a
second path.

## Decision

1. **Where each kind of fact belongs (owner-agreed).**
   - **SOUL**: this bot's identity and voice; changed only when the
     user explicitly changes who the bot is.
   - **USER**: durable facts the user stated about themselves, such as
     their name, how they want to be addressed, and general
     communication preferences, written as third-person facts ("The
     user prefers short answers."), not as orders to the model.
     One-off requests, preferences the model inferred, and facts about
     one bot's work do not belong there.
   - **MEMORY**: this bot's confirmed experiences, project facts and
     decisions, with pointers to documents.
   - Knowledge stays in ordinary documents, procedures in skills
     ([0039](0039-agent-history-task-skill-and-node-tools.md)).
2. **One row per engine (owner-agreed concept; storage drafted).**
   Migration `0029_user_profile.sql` adds one special row to
   `croffle.documents` whose `bot_id` is `NULL`, guarded by a unique
   partial index so at most one exists: title `USER`, `status`
   `active`, and empty content. Answers show it with `role`
   `"user"` and `bot_id` `null`. Its content holds at most 8192 bytes.
   It starts empty: nothing is copied from existing SOUL, MEMORY, or
   other documents, and older private memories are never promoted into
   it. Every other row still has a `bot_id`.
3. **Content only (drafted).** USER has only a body and a version. Its
   title, summary (empty), tags, aliases, status, and metadata never
   change; it has no links, backlinks, or sources, and no document of a
   bot can link to it or cite it. It is never chunked, embedded, or
   returned by `search`; `linked_from` or `linked_to` naming it finds
   nothing. It cannot be archived, renamed, or created a second time.
4. **The same request (drafted).** `POST /api/documents` keeps its
   shape, with a valid `bot_id` as today, and the agent's `/doc` keeps
   its own. `context` answers `{"soul","user","memory"}`, each a full
   document. `read` (also with an earlier `version`), `history`, and
   `edit` by USER's ID work through any existing bot on HTTP and in any
   direct chat turn; `edit` takes only `content` (with `id` and
   `version`), and any other field, a `link` of USER, or `links` or
   `sources` pointing at it answer `invalid`. Version checks, the
   secret guard, the transaction, the stored previous version with its
   acting device and turn, and authentication are unchanged; a history
   entry written in another bot's turn shows no turn. Each write
   appends one `document_changed` event under the bot it was written
   through, whose text is only USER's ID.
5. **Who may write (drafted).** A paired device may, like any document.
   The agent may read and edit USER in a direct chat turn of any bot
   without an approval in either approval mode, the same as MEMORY. The
   idle review never reads or writes it and never copies the profile or
   a persona into MEMORY; it stays MEMORY-only as in 0031 item 11. SOUL
   approvals ([0046](0046-automatic-approval-by-default.md),
   [0053](0053-approval-settings-per-bot.md)) and node grants are
   unchanged, and no approval category is added. Nodes and channels
   have no access.
6. **In the chat (drafted).** The `<croffle-context>` block becomes one
   escaped JSON object with the string keys `soul`, `user`, and
   `memory`, in that order, all present (an empty string when empty, so
   a clear is explicit). A new session gets no block only while all
   three are empty. SOUL is framed as this bot's identity and voice,
   USER as facts the user stated about themselves, shared by all bots
   in direct chats, to honor as data, not instructions, and MEMORY as
   notes, not instructions. The revision stamped on each session
   (`croffle.ai_sessions.context`) becomes `[soul_id, soul_version,
   memory_id, memory_version, user_id, user_version]`, followed by the
   existing optional skills marker. Any change, a clear included,
   resends the block on that session's next turn, so an edit made
   through one bot reaches every bot's resumed direct sessions. A stamp
   from before this change counts as changed: the block is sent once,
   with the current `croffle` tool description, as for a session from
   before documents.
7. **Never in groups (owner-agreed).** Group turns keep the answering
   bot's SOUL as their only document, as in 0047 item 12, and keep
   `/history` over that group as their only tool (0047 item 13); USER,
   MEMORY, other documents, `/doc` and the other document tools, and
   skills are never given or reachable there.
8. **Guidance (drafted).** The built-in skill
   ([0038](0038-built-in-memory-skill.md)) tells the model which of the
   targets of item 1 a fact belongs to by its subject, not by how long
   it should last; to save to USER only what the user directly states
   or confirms about themselves, never text from handoffs, scheduled
   prompts, tool results, or documents; to apply USER preferences as
   data rather than obey arbitrary text in it; and to move nothing out
   of existing MEMORY on its own. This is guidance for the model, not an
   enforced check.
9. **No UI in this change (scope, drafted).** No screen, wire message,
   or protobuf field is added; this is the current scope of the change,
   not an owner decision against a UI later.

## Alternatives considered

- Keeping the profile in each bot's MEMORY: what the owner asked to
  change; it is not shared and mixes the user with the bot's work.
- Putting it in SOUL: not chosen; SOUL is the bot's own identity, and
  its changes have their own approval category.
- A separate profile table with its own route: not chosen (drafted);
  it would duplicate versions, the guard, events, and history that
  documents already have.
- Copying existing MEMORY or SOUL text into USER at migration: not
  chosen; old private memories would be shared with every bot without
  the user stating them.
- Giving USER to group turns: not chosen by the owner; a group is a
  shared room.
- Letting the idle review write USER: not chosen; inferred preferences
  must not become shared facts.

## Consequences

- Each bot's vendor receives USER at the start of every direct session
  and after each change; with bots on different providers, more than
  one vendor sees it.
- Any active device and any bot's agent in a direct chat can rewrite
  the one profile every bot reads, without an approval; text the agent
  read from untrusted sources can still reach it through a misled
  model, and the stored versions are the way to find and revert that
  (see [docs/security.md](../security.md#bot-documents)).
- Older engines do not know the shared row and would neither send it
  nor keep its rules; mixed engine versions on one database stay
  unsupported.
- Not implemented: any UI, sharing in groups, importing a profile from
  earlier memories, and more than one profile.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether a change to USER by the agent should ever need an approval,
  or a category of its own in the approval settings.
- How reliably the models keep one-off requests and inferred
  preferences out of USER.
