# 0074 — Flat Chats, optional folders, and a helper model

- Status: proposed
- Amended in part by proposed
  [0412](0412-persona-aware-organize-and-automatic-filing.md): bounded bot
  identity data, re-filing machine placements, automatic new folders and
  independent automatic undo. Existing confirmations and manual-placement
  protection remain.
- Date: 2026-12-22
- Superseded in part by [0211](0211-organize-folders-first.md)
  (proposed): only the restriction to one level of folders.
- Deciders: project owner
- Proposed [0202](0202-mobile-tabs-and-new-chat.md) amends item 4:
  on mobile the draft sits at the bottom instead of in the center.
- Extended by [0163](0163-local-accounts-and-friends.md) (proposed):
  Chats also shows shared rooms, and New chat can address friends.
  The private bot sessions below stay within one account.
- Supersedes, in part:
  - [0066](0066-one-chats-list-with-group-chats-as-roots.md) (bots and
    groups as roots, folders inside a root, the order of roots, and a
    group as an engine record with a name and several chats, with their
    API and storage). Only two of its rules stand: every chat is its own
    session, and `reorder` is a relative change under the tree's lock.
  - [0047](0047-chat-explorer-and-group-chats.md) items 3 and 4 and the
    folder parts of items 6 and 7 (the tree of bots, nested folders, a
    folder scoped to one bot or to the groups).
  - [0055](0055-new-chats-open-at-once-and-the-ai-names-them.md) items 1,
    2, and 4 to 6: a new chat is a draft until its first message, group
    chats are named too, and the agent's `/chat` action with its
    first-turn guidance is removed. Its item 3 (the first-message
    fallback) and its rule that a rename by hand always wins stand.
  - [0057](0057-archived-chats-in-settings.md) and
    [0061](0061-archived-chats-in-bot-settings.md) only for where
    archived chats are listed: one page for all bots and groups replaces
    the section on each bot's page and the "Group chats" page. The view
    rule, restore before opening, stands.
- Amends, in part: [0026](0026-settings-window-and-autosave.md) item 1
  (a new group "Other") and [0056](0056-bots-in-the-settings-sidebar.md)
  (the "Bot settings" branch lists only bots). The texts of all these
  ADRs are not rewritten beyond a note.
- Builds on: [0024](0024-tonal-chat-app-design.md) (tonal direction),
  [0036](0036-guided-sign-in-and-models-from-the-clis.md) (models the
  CLIs report), and [0040](0040-account-and-model-for-this-chat.md)
  (account and model for one chat).
- Note: on 2026-12-22 the owner said (summarized from Korean) that Chats
  is too complicated and folders inside chats a hard idea, that a
  conversation with an AI need not stay in one session, and asked for:
  folders at the top level instead of groups; no folders by default and
  a button that organizes chats automatically with a light model such as
  Luna, which also names chats and can be changed in Settings under
  "Other"; a list that behaves like tabs in the Aside browser; and a new
  chat that starts by choosing whom to write to and typing the message.
  The assistant proposed the following and the owner approved it:
  - one flat list like vertical browser tabs, with bot avatars, search,
    pins, an order and folders by dragging, and `×` that archives
    instead of deleting; no automatic "General" rows;
  - "Organize" only on request, across bots, leaving unrelated chats
    alone, respecting what the user sorted by hand, folders of one
    level, and an undo;
  - a new chat as a draft in the main area with the last used bot
    chosen, several bots making a group chat without a group name or
    form, existing groups offered again as sets of bots (withdrawn, see
    below), the chat created by the first message, and a title made in
    the background;
  - Settings → Other → Helper model, chosen from the models of connected
    accounts, for titles and organizing, and organizing preferably from
    titles only, for cost and privacy.

  Later that day the owner clarified (summarized) that groups do not
  exist outside a conversation, not even in the database: "To" lists
  single bots only, and choosing several simply starts a new,
  independent chat with them, every time. This replaces the offer of
  existing groups above.
- Drafted for this change and not approved by the owner: everything
  else below, namely the storage, the API, limits, eligibility, how long
  an undo works, what Automatic picks, and labels and keys.
- Note (2026-12-22, later): the owner corrected two details of the list.
  A chat is archived with an archive icon instead of the `×` in item 1,
  in the same places and with the same effect. The notice with "Undo"
  (items 1 and 7) floats at the bottom of the chat list, directly above
  "Settings", and stays there while the list scrolls; its `×` only
  dismisses it. The text above and below is unchanged.
- Amended in part by:
  [0085](0085-lead-answers-and-may-bring-in-others.md) item 10
  (proposed; owner-directed on 2026-12-22), only in item 4: a draft with
  several bots has no account and model controls, and adding a second
  bot drops a choice made for the first.
- Superseded in part by:
  [0104](0104-the-ai-manages-croffle-itself.md)
  (proposed), only in items 6 and 7: a bot can name chats and start
  "Organize" again, through `/manage` and with an approval each time. The
  former `/chat` action stays removed.
- Note (2026-12-22, new bots): the user asked that creating a bot
  immediately shows a chat with that bot selected. The page that created
  it opens the draft of item 4 with only the new bot under "To", instead
  of the bot item 4 starts with; text not sent yet stays, and no chat is
  created from it or listed until the first message. The text below is
  unchanged.
- Amended in part by:
  [0087](0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)
  (proposed): channel messages no longer make a "General" chat appear
  (item 1), and chats made only for a channel are not listed.
- Note (2026-12-22, Organize; drafted, not approved by the owner): a user
  reported that Organize answered "Nothing to organize" for a crowded
  list. Items 7 and 10 below keep their text; the draft now differs from
  them as follows:
  - The helper's instructions also accept a shared subject or activity
    that the titles word differently. What it gets is unchanged: only
    saved titles, never a message, the excerpt shown for a "New chat", a
    chat ID, a bot name, or an existing folder.
  - After a valid answer, also an empty one, the engine itself groups the
    offered chats the helper left out, at least two that share a telling
    word, Korean words with particles included. This needs no model.
    Titles that share more such words are grouped first; a single shared
    word counts only in titles mainly about it (at most four telling
    words, or the word comes first). Filler and request words, words of
    one syllable or under three letters, words with digits, and web
    addresses do not count. The helper's folders win and are not changed.
    Chats are never grouped by bot or as leftovers. Such a folder is
    named with up to three of the shared words, without particles, all
    from text the list already shows, and joins an unarchived one of the
    same title as in item 7.
  - For this step in the engine only, a loose chat still titled "New
    chat" is offered under the excerpt the list shows for it. Left out
    are empty ones, excerpts that start with `/` or `@`, and text the
    secret guard refuses. "General" stays out, and nothing of its
    content is read for grouping.
  - The limit of 150 covers both kinds, saved titles first, each kind by
    newest activity. With fewer than two saved titles no model runs and
    no helper account is needed, but the engine still groups.
  - When the helper is needed and has no signed-in account, fails, or
    answers wrongly, the errors stay as below and nothing is filed, not
    even by the engine.
  - A chat whose shown title changed meanwhile stays where it is. The
    undo covers both kinds of folders.
  - When nothing was filed, the notice reads "No related chats found".
- Amended in part by (2026-12-22):
  [0101](0101-new-chat-keeps-the-bots-of-the-open-group.md) (proposed; the
  user asked that a new chat started from a group chat keep all its bots),
  only in item 4: such a draft starts with every bot of the open group
  chat, the lead first, instead of the lead alone. Saved or suggested sets
  of bots remain ruled out, and the text below is unchanged.
- Amended in part by:
  [0103](0103-compact-mode-for-the-chat-list.md) (proposed), only what a
  row in item 1 shows (a second line with Compact Mode off, and an unread
  badge), the optional `last_message` of a chat in item 10, and,
  owner-directed on 2026-12-22, that on mobile also the open chat is
  archived only from "Actions for <title>". The text below is unchanged.
- Amended in part (2026-12-23; proposed
  [0126](0126-chat-list-and-live-viewer-controls.md)): the chat-list top
  actions are Organize, New folder, and Chat list options; search is
  full-width. The first Organize press keeps its icon footprint and shows
  a small confirmation prompt. Escape, an outside press, or blur cancels;
  a separate press runs Organize. The prompt copy is not prescribed. The
  successful Organize "Undo" notice has a bottom progress strip and expires
  after six seconds, paused by hover or focus; the archive notice and
  three-second no-match notice are unchanged (proposed 0126).
  Since 2026-12-24 (owner-directed, note in 0126) the first press instead
  expands the button to the left to show "Organize", without a separate
  prompt or cancel button.
  Since 2026-12-29 (owner-directed, notes in 0126) the archive notice goes
  away by itself too, after 2.5 seconds.
- Note (2026-12-22, Organize again): a user reported that Organize in
  effect still did nothing, and asked for a second press, so that it does
  not start by accident, and for the notice "No related chats found" to
  go away after three seconds. How this is done below is drafted, not
  approved by the owner. Items 7 and 10 and the earlier Organize note
  keep their text; the draft now differs from them as follows:
  - The first press sends nothing and turns the button into "Confirm
    organize"; a separate second press starts Organize. "Cancel
    organize", which stands in for "New folder" meanwhile, Escape, a
    press elsewhere, the focus leaving, or a lost connection cancels. The
    later clicks of a double click and a held Enter do not confirm. This
    is only in the app; the API is unchanged.
  - A notice with "Undo" stays until dismissed or replaced; an earlier
    one is replaced only once a new Organize is confirmed.
  - A helper that has no signed-in account, fails, or answers wrongly no
    longer stops the grouping in the engine. A wrong answer is still
    discarded whole. The helper's error (`conflict`, `limited`, or
    `unavailable`) is answered only when nothing was filed, and 0 only
    when no related chats were found without such an error. A revoked
    device and database errors are reported as before.
  - The helper is told to find every clear recurring topic, also among
    titles that share no word or are different tasks of one project; two
    related chats are enough. What it gets is unchanged.
  - Excerpts and titles that are left out no longer take up places in the
    limit of 150.
  - In the engine's grouping, a single shared word also counts when it is
    one of a title's first two telling words. Two titles that share
    several words are grouped wherever the words stand, also when other
    titles contain one of them.
  - A Korean noun that carries 은 or 는 in every title is recognized unless
    its last syllable could end a verb. A Korean compound of four or more
    syllables counts as its two parts when other offered titles show the
    first part as a word and the second is one too or a filler word.
    Two-letter acronyms in capitals count, except in titles written all
    in capitals. Nothing else is matched by parts of words.
- Superseded in part by:
  [0155](0155-organize-with-bounded-chat-context.md) (proposed; the owner
  approved the direction on 2026-12-24), only in item 7 and the Organize
  notes above: the helper also gets short excerpts of the user's messages,
  bot names, and existing folder titles, "New chat" and used "General" chats
  are offered to it, one chat may join an existing folder, and a repeated
  chat no longer refuses the answer. The text above and below is unchanged.
- Amended in part by [0300](0300-calm-floating-chat-layout.md) (proposed),
  only what the list of item 1 looks like: the row of a chat with one bot
  begins with the bot's name, an open folder is a card, and chats outside
  folders have no heading. The text above and below is unchanged.
- Amended in part by [0432](0432-archived-chats-open-read-only.md) (proposed): an
  archived chat opens read only instead of having to be restored first.

## Context

[0066](0066-one-chats-list-with-group-chats-as-roots.md) made "Chats" a
tree: bots and groups as roots, folders nested up to eight deep inside
one root, chats below them. That mixes a messenger, which is about whom
one talks to, with a file explorer, which is about where things are
kept. With an AI the subject of the work matters more, and starting a
new conversation should cost as little as opening a tab. Related chats
with different bots could not even share a folder.

Titles came from the bot's own first reply through `/chat`
([0055](0055-new-chats-open-at-once-and-the-ai-names-them.md)). That
spent the bot's main model on a chore, depended on the model following
an instruction, and never named group chats. Organizing needs a model
that belongs to no bot at all.

## Decision

1. **One flat list (owner-approved; details drafted).** "Chats" lists
   all chats, direct and group, side by side. A row shows the bot's
   avatar (two overlapping ones for a group chat), the title, the names
   of its bots in a quiet tone, and an icon for a live state. Bots are
   no rows of their own. The list has no visible title (owner-directed
   2026-12-22): one row at its top holds the croffle mark and name with
   the icon buttons "Organize" and "New folder", and below it stand
   "New chat" and "New bot", above "Search chats". "Chats" stays the
   list's accessible name. A pinned chat stands only under "Pinned", at
   the top, and returns to its folder when unpinned.
   - `×` archives a chat at once, without asking, and offers "Undo";
     nothing is deleted. On a touch screen only the open chat's row
     shows `×`; the others archive from "Actions for <title>", which is
     always visible there.
   - Search needs every word to match the title, a bot's or
     participant's name, or the folder's name, and lists the matches
     flat, the most recent first.
   - A bot's automatic primary chat, "General", is hidden until
     something happened in it, including channel messages and work handed
     over by other bots, so that such activity is never out of sight.
2. **Folders (owner-approved; rules drafted).** A folder is optional,
   stands at the top level, never nests, and holds chats of any bots. A
   chat is in at most one folder. Folders are made by hand or by
   Organize. They only sort: a folder changes no chat's bots,
   context, or history. Archiving a folder hides it with its chats,
   pinned ones included; the chats are not archived themselves and
   return with it. Folders start open, and which are closed is page
   memory.
3. **One order (owner-approved; storage drafted).** The engine keeps one
   manual order over all chats and folders, chats inside folders
   included, the same on every device. The app shows it as the pinned
   chats, then loose chats and folders mixed, then each folder's chats
   inside it. Items not placed yet come first, the newest leading. In the
   API, placing an item and moving it into or out of a folder are
   separate changes.
   A row is dragged with a mouse, or after a long press on a touch
   screen, above or below another to order it, or onto a folder to file
   it; a chat dragged into or out of "Pinned" is pinned or unpinned.
   Folders move only among the loose items. From the keyboard, Alt+Up
   and Alt+Down reorder within a section. Ctrl+X or ⌘X picks up a chat,
   and Ctrl+V or ⌘V puts it into the focused folder, below the focused
   chat, or, on the folder it is already in, out of it; Escape cancels.
   As the owner directed in 0047, there is still no Move button, menu
   item, or dialog.
4. **A new chat is a draft (owner-approved; details drafted).** "New
   chat" shows a centered draft in the conversation's place: "To", a
   large message field, and the account and model controls below it. There
   is no name or group form.
   - "To" lists single bots only and starts with the bot of the open chat
     (a group chat's lead), else the bot of the newest activity. Pressing
     a bot makes it the only recipient; "Add" beside it makes a group
     chat, whose first chosen bot leads. There are no saved or suggested
     sets of bots.
   - Nothing is stored until the first message is sent. That creates the
     chat, titled "New chat", and then sends the message into it: one bot
     makes a direct chat, several a group chat. It is always a new chat,
     also when others with the same bots exist.
   - If creating fails, the draft keeps its text, recipients, and model.
     If the chat was created but the message was not taken, that chat
     opens with the text in its field, so trying again creates no second
     chat. When the answer to creating is lost, an empty "New chat" may
     remain.
   - There is one draft per page, in page memory only, and it is lost on
     reload.
   - The app opens on the chat with the newest activity, never an unused
     "General", and on the draft when there is none (on a phone, on the
     list).
5. **A group chat is only a chat (owner-directed); conversations are
   unchanged.** Each chat is its own session with fixed bots and its own
   history. A group chat is one with 2 to 64 members, one of them the
   lead; its bots belong to that chat alone. There is no group behind
   it: no ID, name, or list of its chats, in the app, the API, or the
   database. Chats with the same bots share nothing, and renaming or
   archiving one leaves the others alone. What a bot receives, who
   answers in a group chat, mentions, tools, and approvals do not change
   and do not depend on the list, a folder, or the order.
6. **Titles in the background (owner-approved; mechanics drafted).** A
   chat created as "New chat", direct or group, is marked `auto_title`.
   When its first message is stored, the engine asks the helper model
   (item 8) for a title, once, beside the reply. The reply does not wait
   for it, and stopping the reply does not stop it.
   - The helper gets the opening message, at most 4000 bytes and without
     a group's leading mentions, quoted as data. An opening that is a
     node action (`/run`, `/read`, `/write`, `/computer`) is never sent,
     and its chat stays unnamed.
   - The answer must be one line that passes the title rules (1 to 80
     characters, no control characters or credential-shaped text, not
     "New chat"). It is stored only while the chat is still marked and
     the sending device is active; a rename by hand always wins.
   - A failure is neither retried nor shown. The chat keeps showing the
     start of its first message.
   - The agent's `/chat` action and its guidance are removed. Bots can
     no longer name chats.
7. **Organize (owner-approved; mechanics drafted).** Only the "Organize"
   button starts it; nothing is moved on its own.
   - Offered are chats in no folder that are not pinned, not archived,
     and were never moved by hand, with a title other than "New chat" or
     "General"; a primary chat only once it was used. At most the 150
     most recently active are offered. With fewer than two, no model
     runs.
   - The helper gets fixed instructions and the numbered titles of those
     chats, and nothing else: no message, chat ID, bot name, or existing
     folder.
   - Its answer is checked whole. An unknown or repeated chat or a bad
     title refuses all of it (`unavailable`). Folders with fewer than
     two chats and leftovers such as "Other" or "Misc" are dropped. A
     folder titled like an existing unarchived one, ignoring case, is
     that one.
   - Chats moved, pinned, archived, or renamed meanwhile stay where they
     are; the rest is filed in one step.
   - The last Organize can be undone once, for one hour, whole or not at
     all, with "Undo" in the notice the app shows until it is dismissed
     or replaced. Once one of its chats was moved by hand, or a folder it made
     was renamed, archived, or given another chat, the undo is refused
     (`conflict`) instead of overwriting that. An undo takes the chats
     out again and deletes only the folders Organize itself had made.
8. **Helper model (owner-approved; mechanics drafted).** One account and
   model for the whole engine does both jobs, stored as the setting
   `ai.helper` and chosen in Settings → Other → Helper model.
   - **Automatic**, the default, takes the first signed-in Codex account
     whose CLI reports a Luna model, then every signed-in account in ID
     order with its CLI's default model, moving on only while nothing
     was produced.
   - **A chosen account** runs alone, with the chosen model or its CLI's
     default. While it is signed out, or after it was removed, titles
     and Organize fail until another choice is made. The engine never
     switches to another account by itself.
   - A helper run belongs to no bot: no tools, no SOUL, MEMORY, or USER,
     and no stored provider session. At most three run at once, each for
     at most 80 seconds, waiting included. Answers pass the secret guard.
   - It never answers in a chat and has nothing to do with a bot's model
     order.
9. **Archived chats (drafted).** Settings → Other → Archived chats lists
   the archived folders and all archived chats on one page, with
   title, kind, bots, and folder, and only "Restore". A chat in an
   archived folder is not listed on its own and returns with the folder,
   unless it was archived itself.
10. **API (drafted).** Authentication, the 4 KiB body, and the
    `chat_tree` event stay as in 0047 item 7.
    - `GET /api/chat/tree`: a chat is `{"id","bot_id","members","title",
      "folder_id","pinned","archived","activity"}`, without `group_id`
      and `group_title`; `members` is empty for a direct chat and lists
      every bot, the lead (`bot_id`) included, for a group chat.
      `folders` is `[{"id","title","archived"}]` and `order` is
      `[{"kind":"chat"|"folder","id"}]`, every item once.
      `activity` no longer counts a chat's own creation, so an unused
      primary chat has 0.
    - `POST /api/chat/tree` creates every chat, direct or group, with
      `{"op":"chat","bot_id","members","title","folder_id"}`. Each such
      request makes a new, independent chat, also with the same members
      as before. The app sends the title "New chat" and `folder_id`
      `null`. Other changes:
      `{"op":"folder","title"}`;
      `{"op":"move","kind":"chat","id","folder_id"}`;
      `{"op":"reorder","kind","id","target_kind","target_id","after"}`
      with kinds `chat` and `folder`;
      `{"op":"organize"}`, answering the ID that undoes it, or 0 when
      nothing changed; and `{"op":"undo_organize","id"}`. `rename` and
      `archive` (kinds `chat` and `folder`) and `pin` keep their shapes.
      Moving a folder, the kinds `bot` and `group`, and the former
      `group_chat` are `invalid`. Without a signed-in helper account
      `organize` answers `conflict`. This route may take up to 90
      seconds.
    - `GET` and `POST /api/ai/helper` both answer
      `{"account_id":number|null,"model"}`; `null` with `""` is
      Automatic, and `""` with an account its CLI's default. An unknown
      account or malformed model is `invalid`, an account that is not
      signed in `conflict`. A save appends `settings_changed` with
      `ai.helper`.
11. **Migrations `0039`, `0040`, and `0048` (drafted).**
    `0039_flat_chats.sql` keeps every chat, its bots, group, folder, and
    history, and every folder with its ID and title. Folders move to the
    top level under
    their own titles; equal titles stay separate folders. A folder below
    an archived one becomes archived itself, so nothing hidden comes
    back into view. `croffle.chat_order` replaces `croffle.chat_roots`
    and starts as the old list read from top to bottom. A group's first
    chat that is still titled "General" takes its group's name.
    `placed_by_hand` starts as `false`, also for chats already in
    folders. `0040_chat_organized.sql` adds one table with at most one
    row, the last Organize.

    `0048_independent_chats.sql` removes groups from the database: it
    drops `group_id` and `group_title` from `croffle.sessions` with
    their triggers, check, and index, and adds nothing. Every chat stays
    with its ID, bots, lead, history, folder, order, and flags, and
    chats that shared a group become independent chats with the same
    bots. A group chat still titled "General", first or later, takes its
    group's name, unless that is "General" or "New chat"; every other
    title stays, and group names not taken over are lost.

    As before, every older engine writing to the same database must be
    stopped first; an older app does not understand the new folders,
    order, and group chats and must be reloaded.

## Alternatives considered

- Keep bots and groups as roots and only simplify folders: not chosen;
  the owner found the hierarchy itself too hard.
- Keep groups as records or offer earlier sets of bots under "To":
  rejected by the owner; a group exists only as a conversation.
- Folders nested as before: not chosen; one level is what the proposal
  recommended and the owner approved.
- Organize on its own, on a schedule or after each chat: not chosen; a
  list that rearranges itself is hard to trust.
- Give the helper message text for better folders: not chosen, for cost
  and privacy; titles are enough to try first.
- Keep naming chats in the bot's first reply (0055): replaced; it used
  the bot's main model, depended on that model following an instruction,
  and left out group chats.
- A helper model per bot: not chosen; organizing spans every bot.
- Fall back to another account when the chosen one fails: not chosen;
  it would send text to a vendor or account the user did not pick.
- Delete closed chats: not chosen; the event log is append-only, and
  archiving is what the owner agreed to.

## Consequences

- Starting a chat takes a message and no decisions beyond whom to ask,
  and chats about one subject can stand together whoever answers.
- The list no longer shows which chats belong to one bot; avatars and
  search have to do that.
- Writing to the same several bots again means choosing them again, and
  nothing marks chats with the same bots as related.
- **Privacy.** The opening message of each new chat now also goes to the
  helper's account, and Organize sends the titles of up to 150 chats
  with any bot in one request. That account may belong to another vendor
  than the chat's bot. Automatic may pick any signed-in account. To
  bound this, choose a fixed account under Helper model.
- **Cost.** Every new chat makes one more model call, and each Organize
  one more; both count against the helper account's quota.
- Titles and folder names are model output made from text that may carry
  instructions. They are bounded, checked, shown only as text, and can
  only name a chat or sort chats.
- Folders keep only their own titles in the migration, so two folders
  that were told apart by their parents may now look alike.
- Not verified with a real Codex or Claude Code CLI: how good titles and
  folders are, and whether a real CLI lists Luna, are unknown.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether titles in the background need a setting to turn them off.
- Whether Organize should ever see more than titles, with consent.
- Whether folders that lose their last chat should go away by
  themselves.
