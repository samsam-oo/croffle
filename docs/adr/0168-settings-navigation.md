# 0168 — Settings navigation

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (pending review)
- Amends the navigation in [0026](0026-settings-window-and-autosave.md),
  [0056](0056-bots-in-the-settings-sidebar.md) and
  [0074](0074-flat-chats-folders-and-a-helper-model.md).

- Amended in part by [0378](0378-scroll-and-navigation-without-surprises.md)
  (proposed): desktop Settings and its detail links temporarily replace the
  address without entering workspace history or recent pages. Phone Settings
  remains a tab with navigable detail pages.
- Amended in part by [0400](0400-choose-the-bot-first-and-quieter-settings.md)
  (proposed): item 2 and the ranking in item 3 are gone; the bots are listed on
  the Bot settings page.

## Context

Several small settings each occupy a page, while reaching any bot requires
opening a branch. Listing every bot at once would push other pages out of
view on long rosters.

## Decision

1. Start the sidebar and phone list with General, AI Accounts and
   Integrations, without a group heading. General is the default page;
   it stacks Appearance, Privacy, Notifications and Helper model.
   Integrations stacks MCP servers, Apps and App provider. Phones still
   open the list first.
2. List bots directly under Bots, then show Connections and Other
   (Archived chats). Show up to six recent or frequent bots. “Show more”
   reveals the rest inline; “Show less” collapses the extra entries.
3. Proposed ranking: count each locally loaded user message once by
   cursor for its bot. A chat without such a message contributes its
   latest activity once for the last message’s bot, otherwise its lead.
   Ignore archived chats and folders and bots outside the roster. Give
   the newest 32 contributions 32 points down to 1, sum by bot and keep
   roster order for ties.
4. Keep existing page, item and detail links working. Search links use
   `/settings/general/items/` with `theme`, `reports`, `reply-finished`
   or `helper-model`, and `/settings/integrations/items/` with `mcp`,
   `integrations` (Apps) or `app-provider`.
5. Use the existing “Search settings” box at the top for settings,
   keywords and every bot’s displayed name, including the number that
   distinguishes duplicate names. Bots behind “Show more” are searchable
   without expanding the list. Match words case-insensitively as for
   settings. Show the bot’s avatar and a Bots breadcrumb. Enter on an
   exact name opens that bot directly. Selecting a bot opens
   `/settings/bot-settings/<bot number>`; search terms stay out of URLs.
6. To give the longer pages more room, raise the proposed desktop
   window maximum from 960 × 680 pixels in 0026 to 1120 × 800 pixels.
   Keep the limits of 92% of the viewport width and 88% of its visible
   height. The sidebar width and phone layout stay the same.

## Alternatives considered

Keeping the collapsed branch saves space but hides even the most used bots.

## Consequences

The order can differ between devices as chat history loads. No separate
usage tracking is needed. Bot pages, access rules and saved choices stay
unchanged.

## Open questions

None yet.
