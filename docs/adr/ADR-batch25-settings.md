# ADR-batch25-settings — Choosing the bot first, and quieter Settings pages

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner decisions: Bot settings gets a step for choosing the bot, as a list
  with a search, and the shortcuts to bots at the bottom of the sidebar go; the
  theme is chosen from newly drawn pictures of the app, with System cut
  diagonally; the introductory and repeated sentences added in 1.0.3 go; the
  usage and crash report choice stays one per account and says so; Dashlane
  loses its own button in the Vault.
- Drafted, not approved individually: what a row of the list shows, its order,
  what a search opens, the way back on each width, and the pictures' colors.
- Amends in part [0384](0384-settings-as-a-wide-screen.md) item 2 and
  [0168](0168-settings-navigation.md) items 2, 3 and 5. Reverses the direction
  of 2026-12-20 in [0056](0056-bots-in-the-settings-sidebar.md), bots in the
  sidebar instead of a list on the right.
- The number is given when the branches are merged.

## Context

Bot settings opened on the bot of the open chat, or the first one, so a user
could change a bot without having chosen it. The sidebar held four recent bots
and a menu of all bots, and the page a second menu. Many pages began with a
sentence that repeated their title. The theme pictures mixed full-size avatars
into a small drawing, and System did not show that it follows the device.

## Decision

1. **The list is the page.** `/settings/bot-settings` lists every bot in the
   order of the roster, with the first model step's provider and account and
   the number of channels it answers on. The search matches all of that. No
   bot is chosen for the user. The menus of bots in the sidebar and on the page
   are gone, and with them the ranking of recent bots.
2. **One step back at a time.** “All bots” leads from a bot to the list and to
   the row it was opened from. On phones the list stays under the bot's page,
   which slides over it, and Back and the edge swipe lead to the list first,
   then to Settings. Deleting a bot, or a link to one that is gone, leads to
   the list.
3. **Links and searches skip the list.** `/settings/bot-settings/<bot number>`
   and its parts stay as they are. Searching for a bot opens it. Searching for
   a setting of a bot opens it for the open chat's bot, else the first.
   Searching for “Bot settings” opens the list.
4. **Text only where it says something new.** Pages have no introductory
   sentence. Texts that state a result or a risk stay, such as what the reports
   contain and what deleting a bot removes.
5. **Pictures of the theme.** Each is one drawing made with the tokens of its
   theme, so it follows them. System shows both, cut diagonally. The wallpaper
   mixes existing avatar colors; there are no new tokens.
6. **Vault.** Only 1Password has a connect button of its own. Dashlane is
   chosen under “Add provider”, like the others.

## Alternatives considered

- Cards instead of rows: faces are easier to find, but the page gets long with
  many bots and a card has room for less.
- The list beside the bot's settings: the quickest way between bots, but a
  third column leaves little room for the settings.
- The theme without pictures: shorter, but the result shows only after
  choosing.

## Consequences

- Another bot is one more press away than with the menus.
- Opening the list reads the AI settings and the channels.
- Only the web client changes; an engine deployment delivers it.
- Edge swipes and slides are not tried on a real device.

## Open questions

None yet.
