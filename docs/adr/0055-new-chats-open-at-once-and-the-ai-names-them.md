# 0055 — New chats open at once, and the AI names them

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0047](0047-chat-explorer-and-group-chats.md)
  item 3 (what "New chat" does: it creates and opens a direct chat at
  once, with no form asking for a name), item 5 (the title of a new
  direct chat: its first AI reply may name it once, and a rename by
  hand always wins), and item 7 (a `chat` change titled "New chat" lets
  the AI name the chat, and an agent-only `/chat` action changes the
  tree too). The rest of 0047 stands: group chats are still created
  with their form, the primary "General" chat and every chat with a
  name are never renamed automatically, and chats still titled "New
  chat" are still listed under their first message.
- Builds on: [0039](0039-agent-history-task-skill-and-node-tools.md)
  (the agent tool grammar, checks, fault codes, and logging) and
  [0037](0037-send-during-a-reply-and-paged-history.md) (one reply at a
  time per chat and the follow-up queue).
- Note: on 2026-12-20 the user asked (summarized from Korean) that
  "New chat" create and open a chat directly, without naming it or
  filling in a form, and that the AI choose a fitting title from what
  the chat opens with. Only that is asked; everything below (the flag
  and migration `0028`, which turn may name a chat, the `/chat` grammar
  and faults, and the guidance to the model) is drafted for this change
  and not approved by the owner.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): `/chat` is no longer
  `forbidden` in a group (item 5); a group chat is simply not eligible
  for naming and answers `conflict`.
- Superseded in part by:
  [0074](0074-flat-chats-folders-and-a-helper-model.md) (proposed; the
  owner asked on 2026-12-22 for a light helper model that names chats):
  items 1, 2, and 4 to 6. The `/chat` action and its guidance are
  removed; a separate helper run names a new chat, direct or group,
  from its first message, and "New chat" is a draft that creates nothing
  until that message is sent. Item 3 (the first-message fallback) and
  the rule that a rename by hand always wins stand.

## Context

Under [0047](0047-chat-explorer-and-group-chats.md) a new direct chat
opened a form, "New chat with <Bot>", with an optional "Chat name".
Left empty, the chat was titled "New chat", and the tree listed it
under the start of its first user message, which is often a poor title.
Starting a conversation took a form the user did not want, and naming
it was left to the user or to a cut-off first message.

The AI already reads the opening request and can summarize it in the
user's language, but no agent tool could change a chat's title, and a
title chosen by the model must never overwrite one the user chose.

## Decision

1. **New chat opens at once (user-asked; details drafted).** "New chat
   for <Bot>" and the "New chat" item of a bot's or folder's menu
   create a direct chat titled "New chat" through `POST /api/chat/tree`
   (`{"op":"chat","bot_id","members":[],"title":"New chat",
   "folder_id"}`), in that bot's top level or that folder, without a
   form, and open it with search cleared and the message field ready.
   Another press while one is being created starts no second chat; a
   failure is shown and nothing opens. "New group chat" keeps its form
   with title and members.
2. **Which chats the AI may name (drafted).** Migration
   `0028_chat_title.sql` adds `auto_title` (boolean, `NOT NULL`,
   default `false`, no backfill) to `croffle.sessions`. Only a `chat`
   change with `members` `[]` whose title, after trimming, is exactly
   "New chat" sets it, so only such new direct chats can be named. The
   primary chat, group chats, direct chats created with a name, and
   every chat that existed before the migration keep `false`. Any rename
   of a chat by a device clears it, even a rename to "New chat" itself,
   and so does a successful title from the AI. `GET /api/chat/tree`
   keeps its shape and does not expose the flag.
3. **The first-message fallback stays (drafted).** While a chat's
   title is "New chat", the tree still lists it under the start of its
   first user message, as in 0047 item 5, whether it waits for the AI,
   was never named, existed before this change, or was renamed to "New
   chat" by hand. A title from the AI or a device replaces it.
4. **Only the first reply names the chat, once (drafted).** A title can
   be set only by the chat's first AI turn (its first `ai_started`),
   while that turn runs and `auto_title` is still set, and only once.
   Later turns, follow-ups queued behind the first, a second call, and
   a chat renamed by a device in the meantime cannot. If the first turn
   fails, is stopped, or does not name the chat, it keeps "New chat"
   and the fallback until renamed by hand.
5. **The `/chat` action (drafted).** During such a turn the agent sends
   `/chat {"op":"title","title":"…"}` as the action of its `croffle`
   tool, under the shared rules of
   [0039](0039-agent-history-task-skill-and-node-tools.md): the turn's
   chat is the only scope, the running turn (`conflict`) and its device
   (`unauthorized`) are checked first, and input passes the secret
   guard. The title follows the rename rules (1 to 80 characters after
   trimming, without control characters or credential-shaped text) and
   is stored trimmed; "New chat" in any ASCII letter case is refused.
   Answers: `{"ok":true}`; `invalid` for malformed JSON, another `op`, a
   missing, extra, or unknown field (`bot_id` and `session_id`
   included), or a bad or reserved title; `conflict` when the chat is
   not eligible under items 2 and 4 (named, primary, a later turn, a
   repeat, or renamed by a device); `forbidden` in a group chat. A
   group refusal and a credential-shaped title are refused before
   anything is logged; otherwise the call appends `ai_tool` `/chat
   title`, then, on success, a `chat_tree` event (bot, session, and
   approval `0`, empty text, the turn's device as actor) in the same
   transaction as the title, then `result` `ok`, or `error` with the
   fault code. The title never enters an event or a log. No approval is
   asked in either approval mode. It is not a user command: renaming
   stays the row's Rename.
6. **Guidance only in the first turn (drafted).** Only on the attempts
   of an eligible turn (item 4), the engine adds a short instruction:
   Claude Code after the built-in memory skill in the same
   `--append-system-prompt`, Codex as an extra `additionalContext`
   entry `croffle-chat-title` on `turn/start`. It tells the model to
   name the chat with `/chat title` without asking the user, briefly,
   in the user's language, from the opening request, without secrets
   or personal details, and that the instruction applies to that turn
   only. The user's message and stored events are not changed, no
   extra model call is made, and neither the built-in memory skill, the
   `croffle` tool description, nor its help mentions `/chat`; later,
   resumed, group, and review runs never get it.

## Alternatives considered

- Keeping the naming form: what the user asked to remove.
- A separate model call that titles the chat after the first reply:
  not chosen; it costs another call and another account attempt, while
  the first turn already reads the request.
- Titling from the first message text only: kept as the fallback; it
  cuts the user's words instead of naming the topic.
- Letting the AI rename on later turns or at any time: not chosen; a
  title that keeps changing is hard to find, and the AI could overwrite
  a name the user chose.
- Naming group chats the same way: not chosen; group chats are created
  with a title, and group turns keep only `/history`
  ([0047](0047-chat-explorer-and-group-chats.md) item 13).
- A user `/chat` command: not chosen; Rename already exists, and typed
  slash text has its own meaning in direct chats.

## Consequences

- Starting a conversation takes one press; most new chats get a short
  title during the first reply.
- The title is model output from the user's first message and may
  carry injected text; it is limited to 80 characters, passes the
  secret guard, is shown only as text, and the user can rename it.
- Whether the model names the chat is not guaranteed; a chat it does
  not name keeps the first-message fallback.
- An engine from before migration `0028` ignores the flag and its
  renames do not clear it; mixed engine versions on one database stay
  unsupported, as in 0047 item 14.
- Not verified with any real Codex or Claude Code CLI; how reliably the
  models follow the guidance is unknown.

## Open questions

- Whether the AI may propose a better title later, and how the user
  would accept it.
- Whether naming by the AI should be possible to turn off.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
