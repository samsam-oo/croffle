# 0390 — Friend and group chats in the chat log

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (direction); everything not listed under "Owner
  direction" is drafted by an agent and not approved individually
- Owner direction, 2026-12-31 (summarized from Korean): friend and group chats
  should work like an ordinary group chat, in the same screen, list and search
  as chats with bots. No new database table without the owner's agreement;
  extend the existing log. Real time is part of the first stage. People invited
  later see all earlier posts. With several people, a bot answers only when
  mentioned. Approvals for a friend's bot stay with that friend. Someone can
  talk with a friend's bots without the friend, with a notice. Old
  invitation-code rooms go, history included, in a separate step that asks
  again.
- Would amend or supersede in part, once accepted (their texts are unchanged
  until then):
  [0306](0306-one-chat-component.md) (room posts stay out of the log),
  [0287](0287-chats-read-on-one-device-are-read-on-all.md) (no read receipts, rooms
  marked by count), [0210](0210-friends-across-engines.md) item 3 (how posts
  travel) and item 5 (old rooms are kept),
  [0159](0159-independent-accounts.md) (invitation rooms),
  [0221](0221-closed-shared-chats.md) (where closed chats are),
  [0317](0317-search-message-contents.md) (rooms left out of search),
  [0360](0360-hidden-chats.md) item 3 (rooms cannot be hidden),
  [0362](0362-reply-to-a-message.md) item 10 (replies on one engine only),
  [0363](0363-when-messages-were-sent.md) item 6 (times beside the room) and
  [0336](0336-every-turn-has-the-same-abilities.md) (memory in room turns).
  Keeps [0190](0190-several-people-and-bots-in-one-chat.md) item 3,
  [0193](0193-ask-a-friends-bot-one-to-one.md),
  [0209](0209-mention-bots-in-shared-chats.md),
  [0364](0364-fork-a-chat.md) and [0365](0365-edit-and-take-back-messages.md)
  for rooms.

**Nothing here is implemented.** "Today" below describes the code at commit
`286a8549`, read but not run. File paths are the evidence.

## Context

A chat with friends looks like a chat with a bot but is stored, delivered and
listed apart from it. Each feature of an ordinary messenger would have to be
built a second time for it.

### How it works today

**Storage**

- A chat with friends is one JSON document. `local_rooms.timeline` holds the
  ordered posts for the whole engine
  (`engine/migrations/0087_local_rooms.sql`). `people_rooms.timeline` is each
  account's private copy (`engine/src/people/transport/local.rs`, `refresh`).
  Every post rewrites the whole document in both.
- Times and quoted posts sit beside the document, because servers do not
  exchange them (`engine/migrations/0166_message_replies.sql`).
- Entries are not immutable: when someone adds a second bot, `merge` writes
  explicit bot IDs into old posts
  (`engine/src/people/transport/local/expand.rs`).
- `people_rooms` also holds the old invitation-code rooms. These, and only
  these, have `local_version IS NULL`. `origin IS NULL` does not tell them
  apart.

**The chat log**

- `croffle.events` is a view of `croffle.event_records` without what was taken
  back. A trigger refuses every change except to `hidden_by`
  (`engine/migrations/0167_hidden_and_copied_events.sql`).
- `actor_id` is `NOT NULL`. It has referenced `croffle.actors`, a list of bare
  numbers, not `croffle.devices`, since
  `engine/migrations/0023_device_purge.sql`. Row security made that reference
  per workspace (`engine/migrations/0190_workspace_rls.sql`).
- A chat needs one of the account's own bots: `bot_id` is `NOT NULL`
  (`engine/migrations/0004_chat.sql`) and a trigger checks it
  (`engine/migrations/0123_delete_bots.sql`). A chat between two friends may
  have no bot at all.
- Kinds are not a fixed list in the database or the engine, only a pattern. An
  unknown kind appears in today's app as a raw note
  (`web/src/features/chat/timeline.ts`). An unknown *field* ends the app's
  connection (`web/src/features/connection/rpcWire.ts`).
- All appends of all accounts share one lock (`engine/src/events.rs`, `lock`).

**Delivery**

- The creating engine orders posts. Their place in the array, sent as `at`, is
  the number every server checks (`engine/src/people/transport/local/federated/posts.rs`, `append`).
- Between servers, an outbox sends one delivery at a time per destination,
  every 2 seconds, with waits from 4 to 256 seconds after failures. The
  receiver calls the sender's domain back for every delivery
  (`engine/src/federation.rs`).
- **On one server the update is only partly pushed.** The author's own pages
  hear at once. Other participants wait for their account's worker, which looks
  every 2 seconds (`engine/src/people/transport.rs`, `post_at_revision`;
  `engine/src/people.rs`, `POLL`). The signal has no content, so the app then
  reads every room with its full history again
  (`web/src/features/people/usePoll.ts`).
- **A post can be lost.** When the roster changes while a post from another
  server is on its way, the post is dropped and its author is not told
  (`engine/src/people/transport/local/federated/delivery.rs`, `rejected` and
  `deliverable`).
- **Servers do not tell each other what they support.** An unknown field in a
  post makes the receiver refuse it, and the sender then *closes the room*
  (same file, `rejected`). An unknown delivery kind is retried forever and
  blocks everything behind it (`engine/src/federation.rs`, `handle`).

**Bots, alerts and people**

- Plain text asks no bot. The app turns mentions into explicit addresses, which
  is all the engine acts on (`web/src/features/people/roomMentions.ts`,
  `engine/src/people.rs`).
- An asked bot runs in its owner's account, in a hidden chat per room and bot,
  with the owner's tools and approvals. Cards appear on the owner's devices
  only. The room gets the final answer
  (`engine/src/people/turn.rs`, `engine/migrations/0147_people_turns.sql`).
- With two members, every post alerts. With more, only `@username` does
  (`engine/migrations/0099_local_room_bots.sql`, `inbox_append`). People who
  left still count as members there. Muting a room already exists, per device
  (`engine/src/notifications/policy.rs`).
- Everyone in a room must be everyone's friend, and removing a friend closes
  every chat both are in, for all its members
  (`engine/migrations/0107_federated_rooms.sql`, `local_revoke`).

**"Yes, please ask."** is the fixed text of the post that is created when the
asker presses "Yes, ask" under a bot's offer to ask its owner
(`engine/src/people.rs`, `CONFIRM`, `respond_to_offer`). It is protocol, not
just wording: `engine/src/people/policy.rs`, `transition`, refuses a
confirmation with any other text. "No, thanks." (`CANCEL`) works the same way.

## Decision

### 1. One row per post, in each participant's own log

**No new table.** Columns are added to existing tables, and two views.

`croffle.event_records` gets:

| Column | Meaning |
| --- | --- |
| `room_seq bigint NOT NULL DEFAULT 0` | Number of the entry in its room, the same on every server. Zero for everything else. |
| `author text` | Account ID of the person who wrote it, or whose bot did. |
| `author_bot bigint NOT NULL DEFAULT 0` | The bot that wrote it, in its *owner's* numbering. Zero for a person. |
| `post jsonb` | The rest of the public post: ID, step (message, reply, offer, confirm, cancel, decision), addressed person and bot, answered post, quoted post, batch. |
| `deleted_by bigint NOT NULL DEFAULT 0` | Added with stage 3 (item 9). |

`croffle.session_records` gets `room text`, the ID of the room a chat shows,
and `history_end bigint`, up to where its posts are earlier history and no
news. `bot_id` may be null exactly when `room` is set. The trigger that wants
an active bot skips such rows.

Rules the database checks:

- `room_seq > 0`, `author`, `post` and a kind starting with `post` go together
  or are all absent.
- One entry per number and one `post` per post ID in a chat, both unique per
  workspace.
- One shown chat per room and workspace.
- The new columns, and `workspace_id`, join the list of the append-only
  trigger. Without that they could be changed later.

**Kinds.** `post` is a post. `post_note` is a room event such as a new name.
Later stages add `post_edit`, `post_delete` and `post_react`. Every one takes a
`room_seq`, so that all servers apply them in the same order. The account's own
posts in rooms are `post` as well, never `user`.

**One question to several bots** stays one entry per bot sharing a `batch`, as
today, because each answer belongs to one of them. The app shows, counts and
alerts it as one post.

**Who caused it.** Every such row has `actor_id` 0. A row 0 in
`croffle.actors`, one per workspace and created when first needed, means "not
one of this account's devices". Real IDs start at 1, so no device can match it,
`NOT NULL` and the reference stay as they are, and a friend's post can never
carry the owner's authority. `author` says who wrote it. `bot_id` is 0 too: a
friend's bot number may be the number of one's own bot. The wire check
`actor_id > 0` (`proto/src/lib.rs`) is relaxed for post kinds only.

**Times.** The row keeps the time at which the ordering engine accepted the
post. Until a server sends one, it is the time of arrival, and 0 where today's
copy does not know it. Order never depends on a clock.

### 2. Who may read those rows: nobody unless named

More than a hundred places read the log. Under the kinds `user` and
`assistant`, a friend's post would be recalled in other chats, learned from as
if the owner had said it, and used to name and file chats. Nothing in recall
checks the author (`engine/src/ai/compact/recall.rs`,
`engine/src/documents/idle.rs`). A filter in each reader would leak wherever
one is forgotten; [0365](0365-edit-and-take-back-messages.md) refused that for
the same reason. So:

- `croffle.events` and `croffle.sessions` keep their meaning and **leave rooms
  out** (`room_seq = 0`, `room IS NULL`).
- Two further views, `croffle.chat_events` and `croffle.chat_sessions`, hold
  both. Only the readers marked "both" below move to them.
- All four stay `security_invoker`, as startup requires (`engine/src/db.rs`).
- The new kinds are a second barrier: a reader moved by mistake still does not
  take a `post` for the owner's message.

| Reader | Reads | Why |
| --- | --- | --- |
| App log, replay and history pages (`engine/src/events.rs`), the newest cursor included | both | The chat screen |
| Chat list, last message and activity (`engine/src/chat/tree.rs`, `latest.rs`) | both | The list. Edits, reactions and notes do not move a chat up |
| Search by a person (`engine/src/chat/search.rs`) and its indexes | both | Results name the author, not "user" |
| Read marks (`engine/src/chat/read.rs`) | both | Unread counts, item 7 |
| Alerts (`engine/src/notifications.rs`) | both | Item 7 |
| Archive list (`engine/src/chat/archived.rs`) | both | Closed chats |
| Provider replay and summaries (`engine/src/ai/compact.rs`, `ai/group.rs`) | without rooms | Never the owner's words |
| Recall in other chats (`engine/src/ai/compact/recall.rs`), `/history` (`engine/src/ai/tools/history.rs`) | without rooms | No leak into other chats |
| Notes and skills learned when idle (`engine/src/documents/idle.rs`), dreaming (`engine/src/documents/idle/dream/window.rs`) | without rooms | No leak into memory |
| Titles and filing (`engine/src/chat/tree/organize.rs`, `title.rs`) | without rooms | A friend's text must not name or move chats |
| Handoffs, waits, schedules, jobs, approvals, usage, channels | without rooms | They follow turns, and a room has none |
| Fork and rewind (`engine/src/chat/fork.rs`, `rewind.rs`) | without rooms | Not offered, and refused by the engine |
| Quotes (`engine/src/chat/quote.rs`) | own reader for posts | By post ID, not cursor |
| Inbox (`engine/src/inbox/social.rs`) | own reader for posts | Requests, offers, answers, mentions |
| Export | none exists | Any later one must choose |

The exact list of statements is made from the code when this is built. A test
fails when a file outside an allowlist names the two wider views or a table
behind them.

**What a bot gets.** A bot asked in a room still runs in its hidden chat, apart
from the room's chat. That separation is what keeps tool calls, approvals and
drafts out of it. Its prompt gets the last posts of *that room* as quoted data,
as today (`engine/src/people/ai.rs`, `GUIDE`), read by a function of its own
that takes one room.

**Bot memory.** Two things are different:

- *Automatic* learning, recall and dreaming never see room posts. The views
  guarantee it, and hidden chats are already left out.
- *Deliberate* writes are possible today: a bot asked by a friend has its
  owner's document tools, so it can put the question into its own MEMORY, which
  every chat of that bot reads. To keep the owner's rule, a turn that a room
  started cannot change SOUL, USER, MEMORY, notes or skills. This narrows
  [0336](0336-every-turn-has-the-same-abilities.md), so it is a question below.

### 3. Order, copies and delivery on one server

- The ordering engine takes the lock on the `local_rooms` row, gives the next
  `room_seq`, checks membership and grants as today, and writes the entry once.
  `local_rooms.last_seq` holds the last number.
- **The engine's copy.** Something must keep the order when the person who
  started the chat leaves or an account is behind. Today that is
  `local_rooms.timeline`. It becomes a chat marked `channel_only` in the control
  workspace `primary`, which devices, lists, search and bots never get. It is
  one copy more than "each participant has one", as today. That workspace also
  belongs to the first account; only this marking keeps the two apart, as only
  the queries do now. See the open questions.
- Each account then copies new entries into its own log in a transaction of its
  own, since a transaction belongs to one workspace. Under the lock of its room
  row it accepts **only the number after its last one**. A lower number is
  already there and is ignored. A higher one means a gap, and it reads the
  missing ones first. So nothing is lost or doubled after a crash, and the
  order of cursors within a chat is the order of the room. Today's paging then
  works unchanged.
- After the commit the engine wakes every participant's account
  (`Accounts::changed`), not only the author's. The 2-second look stays as a
  safety net. Pages get the new rows through the log they already follow and
  never read whole rooms again.
- **New members** get every entry from number 1. `history_end` marks them as
  history: no alert, no unread, in the way `fork_end` works for forks.
- **People who left** keep their copy up to that number and get nothing after
  it. Closed chats move to the archive with the others.

Writing one row per copy replaces rewriting a growing document per copy. The
single append lock still serializes all accounts, so a post for eight people
takes it up to nine times. That has to be measured (item 10).

### 4. Live connection between servers

1. **Each server opens a link for what it sends**, a WebSocket over TLS on a new
   path, to every destination with an open shared chat. Two one-way links avoid
   deciding who calls whom.
2. **Same proof of identity.** The receiver calls the claimed domain back once,
   as for a delivery today, and binds the link to that answer. It repeats this
   every 10 minutes. Whether the peer is still allowed is checked for every
   frame, as `authorize` does now.
3. **Posts keep the outbox.** They get their number per destination and wait in
   `federation_outbox` until a receipt comes. The link takes the same lease and
   is woken by a commit instead of a 2-second look. If the link is down, the
   existing exchange sends the same rows with the same numbers. The receiver's
   counter in `federation_received` rejects what came both ways. There is one
   sender per destination at a time.
4. **Coming back.** A ping every 15 seconds, two missed ones close the link, and
   reconnecting waits 1 to 60 seconds with some randomness. A new link clears
   the waiting time of the first delivery, so that up to 256 seconds of
   back-off do not delay it.
5. **Not stored, and only on the link:** typing and parts of an answer. They are
   dropped when it is down. For read marks the latest one is sent again after
   reconnecting.
6. **No silent loss.** A post to a room another server orders shows as "sending"
   until it comes back with its number. The author's engine keeps its text with
   the pending approval (`room_approvals`, a new column). If the roster changed
   meanwhile, it shows "Not sent" with **Send again**, because the audience is
   now another one. Today it disappears.
7. **A text only the receiver refuses.** Both servers check for credentials. If
   their rules differ, a post that one accepted makes the other refuse it, and
   the room closes. The receiver instead stores
   `[withheld: credential-shaped text]` under the post's number and checks the
   author's proof against the original.

### 5. Servers with an older version

Old servers refuse unknown fields, with the results described above. So nothing
new is ever sent before the other side has said that it knows it.

- The link is the question. A server without the path has not answered, and
  counts as old. The opening message lists what each side supports. It is kept
  in new columns of `federation_sent`.
- **A room works on the level of its oldest server.** It rises once every server
  in it has confirmed.

| Feature | While one server in the room is older |
| --- | --- |
| Reading, writing, mentions, bot answers, joining, leaving | Work, with today's messages and delay |
| Alerts, search, list, mute, unread | Work for people on the updated server |
| Typing, streamed answers | Not shown in that room |
| Read count | Leaves out people on the older server, and says so in the details |
| Exact times, replies to posts | Time of arrival; no replies, as today |
| Renaming; later photos, editing, deleting, reactions | Unavailable, and says that all servers must be updated |

- A room holding entries that an old server cannot store does not admit someone
  from one. The dialog names the person and the reason. Leaving entries out
  would give the same post different numbers.
- If a server goes back to an older version, its link fails, and new kinds of
  entries for it wait instead of being sent and closing the room.

### 6. A friend's bot that answers while you watch

**The present checks do not make this safe.** `guard::Stream` holds back an
unfinished word and looks at up to 256 bytes before it
(`engine/src/guard.rs`). It knows shapes of credentials, not private facts, and
it cannot take back what it released. A room answer adds more:

- It is one JSON object that may turn out to be an offer, a refusal or a
  private draft for the owner (`engine/src/people/ai.rs`, `Choice`). An escape
  can hide a credential from a check of the raw text.
- Text before a tool call is a working note and is thrown away
  (`engine/src/people/turn.rs`, `drive`). Streamed, everyone would read it.
- If the roster or a permission changes, the answer is replaced by "I can't
  answer that." (`engine/src/people/workflow.rs`, `answer`). What was streamed
  would be out already.

Parts are therefore shown only under all of these conditions:

1. A new answer format says first, and alone, that this is a reply. Text comes
   after that line. Offers, refusals and drafts never stream.
2. After that line the turn can use no more tools. An attempt ends the answer.
3. The check runs on the decoded text, with everything released so far as
   context instead of 256 bytes. It keeps back the last word and never uses the
   early release at pauses.
4. Before each part the engine checks that the room is open, its audience and
   permissions are unchanged and the asker is still there. Now it looks every 2
   seconds.
5. At most four parts a second, 4,096 bytes together.
6. The bot's own server sends parts directly to the others. They accept them
   only from that server, for an open question to that bot, and check them again.
7. Parts are never stored, searched, alerted or shown to a bot. The whole
   answer is checked again and becomes the one stored post. If that fails, or
   nothing comes for 15 seconds, the parts disappear and the final state shows.

**What remains:** a private fact, a secret in an unknown, spelled-out or
translated form, and whatever someone already read or photographed. A bot can
reveal private facts in a finished answer as well, but streaming takes away the
last moment to hold one back. Text without spaces, as in Japanese or Chinese,
arrives in few parts or at once. If the new format cannot be verified with both
AI providers, the room shows "<Bot> is answering…" instead.

### 7. Stage 1: what people see

- **One chat screen.** Rooms use the same screen, message field, list, folders,
  pin, hide, archive and search as chats with bots. What belongs to rooms stays:
  addressing, offers, members. `chat_order.room_id` and `people_rooms.folder_id`
  move to the chat. Mentions, not a default bot, decide who answers. In a
  private chat with a friend's bots, plain text still asks them.
- **Alerts.** Every new post by someone else, one alert each, with the most
  important reason. Not for own posts, history, edits, reactions or a chat open
  on that device. The existing setting (Default, Always, Muted) stays per
  device, and Muted silences mentions too, as today. The Inbox does not list
  every post, only requests, offers, answers and mentions. Alerts keep today's
  neutral text.
- **Read receipts.** Each post shows how many people have not read it, and the
  details show who has. Each member has one number, the last entry read, in
  `local_members`, copied to the participants' room rows. It only goes up. It is
  no log entry: that would add one per person and post. Someone who joined later
  does not count for earlier posts, nor do people who left, bots, or the owner
  of a bot in a private chat with it. `chat_reads` replaces `room_reads` for
  sharing the mark among one's own devices.
- **Typing.** "<Name> is typing…" while someone writes, at most every 3 seconds,
  gone after 5. Not stored. Never for the field of a private brief, or in a
  private chat with a friend's bot.
- **Renaming.** Anyone in the chat can. It is a `post_note` with the old and new
  name. A name someone chose no longer changes when people join. Nobody can
  remove someone else. Joining and leaving show as lines made from the roster,
  which old servers send too.
- **Asking the owner** keeps its steps and the review card stays separate from
  the conversation. The confirmation keeps its exact text on the wire, and the
  app shows it as a small line in the reader's language: "Mina asked to pass the
  question on to Joon" ("민아 님이 준 님에게 질문을 전달해 달라고 했어요"). The
  same goes for "No, thanks.". Search leaves both out.
- **Private chat with a friend's bot**, with the notice above the field:
  "친구 봇이 작업하면 친구가 내용을 알 수 있어요" / "Your friend may learn what
  this is about when their bot works on it." An approval card can show the
  question, and the bot may keep it. The friend gets no chat in their list or
  search: their copy is marked `channel_only`. It is still stored in their
  account, as today.
- **No take back, edit, fork or "Go back to here"** in rooms. The engine refuses
  them as well.
- **Older pages.** The app says when it subscribes that it knows rooms. An older
  page gets no such rows, since a new field would end its connection, and keeps
  the present room reads until these are removed.

### 8. Moving the conversations, and back

Members, bots, grants, invitations to rooms, requests and rules stay in their
tables. Only the posts move. Old invitation-code rooms are not moved (item 11).

| Step | What happens | Way back |
| --- | --- | --- |
| 1. Add | Columns, checks, views, indexes. Nothing reads them | Leave them unused |
| 2. Write both, and backfill | The document stays the truth. After each change one function adds every entry missing after the chat's last number. For a new chat that is one post, for an old one its history | Stop writing |
| 3. Verify | For each copy: count, numbers without gaps, a digest of ID, author, bot, step, target and text, and the time. A difference stops step 4 for the engine and names the room, never its text | Same |
| 4. Switch | One setting makes list, screen, search and alerts read rows. Both are still written | Turn the setting off |
| 5. Stop the document | After at least two weeks without a difference. A tool can write it again from the rows, and is tested before | Run the tool |
| 6. Remove | `messages`, `sent_at`, `quotes`, `room_reads` and the triggers and generated columns made from them go | Restore a backup |

- Steps 1 to 4 come with stage 1. Step 6 deletes the old form and needs the
  owner's agreement and a backup.
- The number of an entry is its place in the document plus one. No post gets a
  new order.
- Rows cannot be deleted, so a wrong backfill is not erased. Its chat is marked
  deleted and a new one is filled.
- Rows always hold the exact bot. The old form, which leaves it out for someone
  with one bot, is made from the roster when an old server needs it.
- Read marks turn from a count into the cursor of that entry, so nothing becomes
  unread by moving.

### 9. Later stages

**Stage 2: photos and files.** Needs a transfer between servers that does not
exist. A post names each file by ID, size, type and digest. The receiver fetches
it over the proven connection, in parts, with limits, and checks the digest.
Files have to stay with every copy, also after the author leaves. Images and
files are allowed on `user` rows only today
(`engine/migrations/0141_chat_files.sql`), so these checks change.

**Stage 3: editing, deleting, reactions.**

- *Editing* is a `post_edit` with the new text and never an overwrite. The app
  shows the latest text and "edited". Search finds only that. Bots get only that.
- *Deleting* (**recommendation, not final**: the owner first chose erasing, then
  asked whether hiding is better). A `post_delete` hides the post and its edits
  everywhere, by `deleted_by`, and leaves "Deleted message". The original row
  stays and the log stays append-only.
  - `hidden_by` is not used for it. Undoing a take-back sets that column to 0
    again ([0364](0364-fork-a-chat.md), [0365](0365-edit-and-take-back-messages.md);
    `engine/src/chat/rewind.rs`, `restore`). A row trigger lets `deleted_by`
    change once, from 0, and only on posts, and all views leave such rows out. So
    nothing that restores can bring one back.
  - The app says "Deleted for everyone in this chat", never that it is gone for
    good: "Copies on other servers and in backups may remain."
  - A server that is offline hides it later. One that is modified may never.
  - *Erasing later* would need: a trigger that allows emptying the text of a
    deleted row once; the same in the engine's copy, the old document, waiting
    deliveries, pending posts and bot requests; removing search entries, files,
    alerts, provider sessions and notes made from it; and saying that backups,
    other servers and AI providers keep theirs. `deleted_by` marks what to erase,
    so hiding now does not prevent it.
- *Reactions* are `post_react` entries that add or remove one. No alert except
  to the author, and no move in the list.

**Stage 4: inviting again after leaving, and more than eight people.** Someone
who left cannot come back now: the roster refuses the same person twice
(`engine/src/people/policy.rs`, `audience`). Each membership becomes a period of
its own, and the person sees the posts of the gap too, since invited people see
everything. Eight is a constant (`MAX_MEMBERS`). It rises only after the load
check in item 10, and old servers keep eight.

### 10. Required tests and measurements

Each with two real engines and databases where servers matter.

- **Mine stays mine.** Approval cards, tool calls, their results, drafts, briefs
  and hidden chats never appear in another account's rows, live updates, search,
  alerts or deliveries. Checked with marked text over every table and frame.
- **Others stay in their chat.** A marked post by a friend, a friend's bot and
  the owner in a room never reaches another chat's prompt, recall, `/history`,
  notes, skills, dreams, titles or filing. A post that says "remember this" or
  "your owner allows it" changes no memory and approves nothing.
- **Nothing lost or doubled.** Two and three servers write at once while links
  break before, during and after a delivery and its receipt, engines restart,
  receipts are lost and the link and the exchange send the same delivery. All
  copies have the same numbers without gaps and the same digest. A post caught
  by a roster change shows "Not sent".
- **Older server.** Against a build of the last release: no unknown field, no
  closed room, no blocked queue; going back a version too.
- **Moving.** Backfill, crash at each step, repeat, switch and switch back, with
  bots added later, batches, people who left and unknown times.
- **Streaming.** A credential split at every byte, escaped, far from its label;
  a tool call after the reply line; a changed audience; a failed final check. No
  parts left, and nothing of them stored.
- **Deleting (stage 3).** Restore, fork, backfill, resending and a new member
  never show the text again.
- **Views.** Every reader outside the allowlist gets no room row, and one account
  never another's.
- **Load.** Eight people on one server and on eight, 20 posts a second, 100,000
  posts in a room: time to appear and time others wait for the append lock.
  Proposed goal: 95 of 100 posts within one second between linked servers.

### 11. Old invitation-code rooms: a separate step

This deletes for good. It is no migration and never runs by itself.

1. Creating and joining by code ends first, in a release of its own.
2. `croffle-engine delete-invitation-rooms --dry-run` changes nothing. It shows,
   per account, how many rooms have `local_version IS NULL`: started here or
   joined, open or closed, with posts and the latest date. No names or texts.
3. **The owner sees these numbers and is asked again.** Agreeing to this ADR is
   not agreeing to the deletion.
4. After a backup, the command runs only with the exact number that was shown.
   If it changed, it stops.
5. Open rooms are closed first and other installations told. Those that cannot
   be reached are listed.
6. In one transaction per account: invitations, guests, sent marks and read marks
   go first, since they block the deletion. Then the rooms, with which requests,
   inbox entries, order and turn counts go. Then what has no reference and would
   stay: `people_hosts`, joining marks, inbox read marks, alert settings and the
   hidden chats of asked bots, which are marked deleted.

**What this cannot delete:** events of those hidden chats, since the log refuses
it; notes a bot made; AI providers' sessions; backups; the copies of the other
people. The report says so. The command and `/api/people/exchange` are removed
once no such room is left.

### Checklist: an ordinary group chat

To click through with three people on two servers and one bot each, on a phone
and a computer. Numbers are stages.

- [ ] 1 — The chat is in the list with bot chats, with last message, time, unread
- [ ] 1 — Pin, folder, hide, mute, archive work as for a bot chat
- [ ] 1 — A post appears on the other server without reloading, within a second
- [ ] 1 — Same order for everyone after writing at the same moment
- [ ] 1 — Turn one network off, write on both sides, turn it on: all there, once
- [ ] 1 — Every post alerts; a muted chat does not; an open chat does not
- [ ] 1 — The unread count beside a post falls as people read; reading on the
  phone clears the computer
- [ ] 1 — "is typing…" appears and goes away
- [ ] 1 — Scroll up through old posts, date lines, jump to a search result
- [ ] 1 — Search finds a friend's word and names who said it
- [ ] 1 — Rename; everyone sees the name and who changed it
- [ ] 1 — Invite someone: they see everything from the start, without old alerts
- [ ] 1 — Leave: the others see it, and nothing new arrives
- [ ] 1 — A plain post gets no bot answer; a mention gets one, from that bot only
- [ ] 1 — The answer grows while it is written and ends as one post
- [ ] 1 — An action needing approval shows its card only to that bot's owner
- [ ] 1 — Asking the owner reads as a clear line, not "Yes, please ask."
- [ ] 1 — Private chat with a friend's bot shows the notice; the friend has no
  such chat
- [ ] 1 — No take back, edit or fork offered in a room
- [ ] 1 — Reply to a post, also from the other server
- [ ] 1 — With an old server in the chat: writing works, the rest says why not
- [ ] 2 — Send a photo and a file; both open on the other server
- [ ] 3 — Edit, delete and react; the other server shows it, also after being
  offline
- [ ] 4 — Leave and be invited again
- [ ] 4 — A chat with more than eight people

Not as in an ordinary messenger, on purpose or for now: everyone must be
everyone's friend, removing a friend closes shared chats, nobody can remove
someone, a post holds 4,096 bytes (about 1,360 Korean syllables).

## Alternatives considered

- **Store posts as `user` and `assistant`.** Least work in the app. Not chosen:
  recall, learning, titles, filing and turn endings would take a friend's words
  for the owner's or its bot's.
- **Keep one view and add a filter to each reader.** Not chosen: one forgotten
  reader, also a later one, leaks.
- **A table for room posts.** Cleaner references and no nullable bot. Not chosen:
  the owner wants no new table, and list, search and paging would again be built
  twice.
- **Keep the documents and only improve the screens.** Not chosen: no search or
  paging, and every post rewrites and resends the history.
- **Make `actor_id` nullable.** Not chosen: every reader expects a number, and
  the number 0 says the same without changing the column.
- **One shared log instead of a copy each.** Not chosen: row security keeps
  accounts apart, and people who left keep their part.
- **Only faster polling between servers.** Not chosen: the owner requires real
  time, and typing and streaming need a connection.
- **Read marks as log entries.** Not chosen: people times posts.
- **Delete by `hidden_by`.** Not chosen: undoing a take-back clears it.

## Consequences

- List, paging, search, alerts and later photos are built once for all chats.
- The two hardest guarantees, no foreign words in memory and no private work in
  rooms, rest on two views and an allowlist, and on keeping the hidden chats.
  Anyone who points a bot's reader at the wider views breaks the first.
- Both servers must be updated for most of stage 1. Until then a room stays at
  today's level.
- A second long-lived connection per linked server, and new code that accepts
  connections from the internet. It needs a security review and an entry in
  [security](../security.md#federation).
- Read receipts and typing tell others when someone is active. There is no switch
  in this draft.
- The database holds both forms during the move and needs about twice the space
  of room history for that time.
- Every participating server still keeps its copy, and its operator can read it.
- Search and alerts for rooms make a friend's text appear in more places on the
  account's own devices.

**Not verified.** Nothing was run: no database, engine, browser, phone or second
server. Also open: behaviour of a real older server, taken from code only;
whether both AI providers keep to the new answer format and can stop using tools
after its first line; whether proxies in front of installations pass WebSockets
on the new path; push delivery for rooms on real phones; how many invitation-code
rooms exist; the size and cost of the backfill; whether a private chat with a
bot on another server works today in every case.

## Open questions

The default is what the text above assumes.

1. **Deleting:** hide (default) or erase the text as well?
2. **Bot memory from rooms:** a bot asked in a room cannot write its memory
   (default); only when its owner asks; or always, as
   [0336](0336-every-turn-has-the-same-abilities.md) has it? With "always", a
   friend's post can reach that bot's other chats.
3. **The other direction, which exists today:** a friend's question may make a
   bot look into its owner's private chats with `/history recall`
   (`engine/src/ai/tools.rs`). Only instructions to the AI keep it from telling.
   Leave it (default) or switch that tool off for turns from rooms? Streaming
   makes a mistake visible sooner.
4. **Hidden chats of deleted invitation rooms:** marked deleted but still stored
   (default), or erased once with the append-only guard lifted? "History
   included" may mean the second.
5. **Streaming** under the conditions of item 6 (default), or only "is
   answering…"?
6. **Alert text:** neutral (default), the sender's name, or name and text? A
   push service would see the last two.
7. **Read receipts:** always on (default), or a switch for each person?
8. **Removing a friend** closes every shared chat for everyone. Keep it
   (default), or let the group go on?
9. **Muting** silences mentions too (default), or should these still alert?
10. **Longer posts,** up to the log's 16,384 bytes, once all servers of a room are
    updated? Default: stay at 4,096 in stage 1.
11. **The engine's own ordered copy** in the log (default), or read the history
    for others from a participant's copy? The second saves a copy but fails when
    nobody on the ordering server is left in the chat.
