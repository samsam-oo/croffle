# 0061 — Archived chats inside Bot settings

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the user asked (summarized; asked for, not
  drafted defaults) that "Archived chats" move into "Bot settings".
  Placing "Group chats" as the last entry of the
  "Bot settings" branch, the "Archived chats" section after
  "Approvals", the search entries, and the other details below are
  drafted for this change and not approved by the owner.
- Amends, in part: [0057](0057-archived-chats-in-settings.md) item 1
  and its consequence of two nested branches,
  [0056](0056-bots-in-the-settings-sidebar.md) items 1, 3, and 4 (what
  the "Bots" list holds, what a bot's page shows, and search), and the
  General group of [0026](0026-settings-window-and-autosave.md) item 1
  as amended by 0057. Their texts are not rewritten. Which archived
  items are listed, the rows, "Restore", the explorer rules, and the
  view rule of 0057 items 2 to 6 stay, as do the disclosure, focus,
  phone return, "Model order", and "Approvals" of 0056 and
  [0053](0053-approval-settings-per-bot.md).
- Note: [0066](0066-one-chats-list-with-group-chats-as-roots.md)
  (proposed) merges bots and group chats into one "Chats" list in the
  explorer; in Settings the "Group chats" entry and page stay as
  drafted here, listing the archived chats and folders of every group,
  each located under its group's name.
- Superseded by:
  [0074](0074-flat-chats-folders-and-a-helper-model.md) (proposed) for
  where archived chats are listed: one page, Settings → Other →
  Archived chats, replaces the section on each bot's page and the
  "Group chats" page.

## Context

[0057](0057-archived-chats-in-settings.md) (proposed) added "Archived
chats" to the General group of Settings as a second branch, with an
entry per bot and one for group chats, beside the "Bot settings" branch
of [0056](0056-bots-in-the-settings-sidebar.md) (proposed). The sidebar
then listed every bot twice. The user wants a bot's archived chats
with that bot's other settings, in the one "Bot settings" branch.

## Decision

1. **One branch.** General holds Appearance and Privacy; it has no
   "Archived chats" entry or branch. The "Bot settings" disclosure
   stays as in 0056, and its list, still named "Bots", holds every bot
   once in the engine's order and then one "Group chats" entry with the
   group chat icon. "Group chats" is there also when there are no bots.
   There is no second list of bots and no page nested in another.
2. **A bot's page.** Choosing a bot shows its page, titled with its
   name, with "Model order", "Approvals", and then "Archived chats",
   always shown, listing only that bot's archived direct chats and
   folders as 0057 items 2 to 4 describe, or "No archived chats.".
3. **The "Group chats" page.** Choosing "Group chats" shows a page
   titled "Group chats" whose only section, "Archived chats", lists the
   archived group chats and group chat folders the same way. It has no
   "Model order" or "Approvals", and no bot is chosen.
4. **Search.** "Archived chats" opens the open chat's bot, else the
   first bot, at its "Archived chats" section; "Archived group chats"
   opens "Group chats" at its section. Both expand the branch as 0056
   item 4 does. "Model order", "Approvals", and "Archived chats" are
   left out of the results while there are no bots, and none of them
   ever opens "Group chats"; "Archived group chats" is found also with
   no bots. Search matches setting names and keywords only, never the
   titles of archived items.
5. **Unchanged.** The phone's page list and "Back to settings", the
   keys, focus, and the states of the archive list (loading, empty, not
   connected, a failed restore) stay as in 0056 and 0057. An archived
   chat's conversation, preview, and members are still never shown in
   Settings; "Restore" stays the only action.

## Alternatives considered

- Keeping "Archived chats" as its own branch in General, as drafted in
  0057: replaced at the user's request.
- A "Group chats" entry outside "Bot settings", such as a General page
  of its own: not chosen in this draft; it would keep a second place
  for archived chats outside "Bot settings". Not evaluated in depth.
- Listing group chats under each member bot: not chosen, for the
  reason given in 0057.

## Consequences

- The Settings sidebar again has one nested branch, "Bot settings",
  as 0056 drafted; it now ends with an entry that is not a bot.
- A bot's page grows by one section, so its archived items sit below
  "Model order" and "Approvals" and may need scrolling to reach.
- Not yet verified: the bot's page with many archived items on a phone.

## Open questions

- Whether this ADR is accepted, and whether "Group chats" stays in the
  "Bot settings" branch as drafted.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
