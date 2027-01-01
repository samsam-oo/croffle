# 0056 — Bots in the Settings sidebar

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amended in part by [0400](0400-choose-the-bot-first-and-quieter-settings.md)
  (proposed; owner decision 2026-12-31): the bots are listed on the Bot settings
  page again, not in the sidebar.
- Note: on 2026-12-20 the owner corrected, after seeing a screenshot of
  the bots as full cards in the right pane, where the bots of "Bot
  settings" belong (summarized, owner-directed, not drafted defaults):
  they form a branch in the left Settings sidebar under "Bot settings",
  not an intermediate list in the page. The disclosure, entry, focus,
  and phone details below are drafted for this change and not approved
  by the owner.
- Amends, in part: [0053](0053-approval-settings-per-bot.md) item 7,
  only where the bots and the way back to them are placed, and the side
  rail and phone page list of
  [0026](0026-settings-window-and-autosave.md) item 1, which gain this
  one nested branch. Their texts are not rewritten. The policy, its
  categories, storage, fallback, routes, "Model order", "Approvals",
  saving, retries, and refresh stay as in 0053.
- Amended in part by: [0057](0057-archived-chats-in-settings.md)
  (proposed): "Archived chats" is a second nested branch built the same
  way, so "Bot settings" is no longer the only one. The rest of this
  ADR stands.
- Amended in part by: [0061](0061-archived-chats-in-bot-settings.md)
  (proposed): the "Bots" list ends with a "Group chats" entry, a bot's
  page gains "Archived chats" after "Approvals", search gains archived
  chat entries, and "Bot settings" is again the only nested branch.
  The rest of this ADR stands.
- Amended in part by:
  [0074](0074-flat-chats-folders-and-a-helper-model.md) (proposed): the
  branch lists only bots again, without "Group chats", and a bot's page
  has no "Archived chats". The rest of this ADR stands.
- Superseded in part by: [0083](0083-names-instead-of-internal-ids.md)
  (proposed; the owner directed on 2026-12-22 that the app show no
  internal IDs), only in item 1: bots with the same name are numbered
  instead of showing their ID. The rest of this ADR stands.

## Context

[0053](0053-approval-settings-per-bot.md) (proposed) made "Bot
settings" a page listing every bot as a full-width button, with a bot's
page reached from that list and left through "Back to bots". The owner
saw the bots as cards in the right pane and corrected this: the bots
are navigation, so they belong in the left sidebar, nested under "Bot
settings", and choosing one shows that bot's settings directly.

## Decision

1. **A branch under "Bot settings".** In the Settings sections
   navigation, "Bot settings" is a disclosure button with a chevron and
   `aria-expanded`, collapsed when Settings opens. Expanding it shows,
   in the same navigation, a list named "Bots" of indented, compact
   entries, one per bot (also when there is only one) in the order the
   engine lists bots: the bot's avatar and its name, the entry's
   accessible name exactly the bot's name. Bots with the same name are
   told apart by their visible ID and description; long labels are
   truncated. With no bots the branch says "No bots yet.". The arrow
   keys of the sections navigation also move through the entries.
2. **The disclosure only expands.** Expanding or collapsing the branch
   opens no page and chooses no bot; the page shown on the right stays
   until a bot is chosen, and collapsing does not clear it.
3. **Choosing a bot.** On a wide screen, choosing an entry shows on the
   right that bot's page, titled with its name, with "Model order" and
   "Approvals" directly: no list of bots and no "Back to bots" there.
   The branch stays expanded, the chosen entry is the current page
   (`aria-current="page"`), and another entry switches to that bot
   directly. On a phone the branch expands inline in the Settings page
   list, an entry opens the bot's page, and its one "Back to settings"
   returns to the same expanded list with focus on that entry.
4. **Search.** Searching for "Model order" or "Approvals" still opens
   the open chat's bot (else the first) at that section and expands the
   branch, which stays expanded when the search is cleared; searching
   for "Bot settings" itself reveals the branch.

## Alternatives considered

- The list of bots in the page, as drafted in 0053: rejected by the
  owner's correction.
- Opening a bot's page when the branch is expanded: not chosen; the
  disclosure would change the page without a choice.

## Consequences

- The Settings sidebar holds one nested level, only under "Bot
  settings"; other pages stay single entries.
- Not yet verified: the branch with many bots or very long names on
  real devices.

## Open questions

- Whether this ADR is accepted, and whether the disclosure, entries,
  and phone behavior stay as drafted.
