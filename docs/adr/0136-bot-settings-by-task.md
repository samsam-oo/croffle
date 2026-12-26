# 0136 — Bot settings by task

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- Owner direction, 2026-12-24: make a bot's settings simpler by changing
  their structure, not by adding more switches.
- Drafted for this change and not approved by the owner: everything specific
  below, namely the four tabs, their names, what each holds, their
  addresses, one connection at a time, and the permission controls.
- Amends, in part: [0053](0053-approval-settings-per-bot.md) item 7, only
  how a bot's page is laid out. Its text is not rewritten. The approval
  policy per bot, its categories, storage, fallback, and routes stay.
- Does not change [0056](0056-bots-in-the-settings-sidebar.md): the bots stay
  a branch under "Bot settings" in the Settings sidebar.
- Builds on [0132](0132-per-bot-channel-actions-and-file-transfer.md)
  (proposed): the channel controls show and edit its permission rules, whose
  names, defaults, and order of precedence do not change.

## Context

[0053](0053-approval-settings-per-bot.md) gave each bot a page with two
sections, "Model order" and "Approvals". Later ADRs added more to the same
page, such as automatic learning
([0109](0109-automatic-learning-on-by-default-and-set-per-bot.md)) and
"Manage croffle" ([0118](0118-permission-to-manage-croffle-per-bot.md)), and
it became one long list of unrelated settings.

[0132](0132-per-bot-channel-actions-and-file-transfer.md) then gave every bot
its own rules on every Discord and Slack connection. Shown for all bots or
all connections at once, they are too many to take in, and their keys and
wildcards say little to someone who only wants to turn one action off.

Existing links, Settings search, and the browser's Back and Forward have to
keep working, and a new layout must not change what any bot may do.

## Decision

1. **Four tabs on a bot's page**, by what the user came to do:

   | Tab | Holds |
   |---|---|
   | General | "Model order", "Asking", "Automatic learning" |
   | Access | "Approvals", and "Manage croffle" under "Permissions" |
   | Channels | What this bot may do on a Discord or Slack connection |
   | Apps | Connected accounts, connected apps, and the app inbox |

   In "Approvals" the select of each category stands directly below
   "Approval mode", without "Customize approvals" to open first.

2. **One bot on one connection at a time.** The same permission controls are
   in two places:
   - on the bot's Channels tab, `/settings/bot-settings/<bot ID>/channels`,
     for one chosen connection, at first one the bot answers on;
   - in Settings → Channels, on a connection's **Bots** tab, for one chosen
     bot.

   Both edit the same stored rules.

3. **Switches first, rules on demand.** Each action is a switch that shows
   whether it is allowed now. Using a switch writes a rule for that action
   only. "Reset" appears beside a typed action with a rule of its own and
   removes that rule, so that a broader rule or the default applies again.
   Send, React, and Read history are plain grants without rules and have no
   "Reset". Wildcards and rules for single API calls are under "Advanced
   rules", closed at first.

4. **Search, links, and navigation stay.** Settings search and a link to a
   part of the page open the tab that holds it. The bot's own address opens
   General. Choosing a tab changes the address, so a reload keeps the tab and
   Back returns to the one before.

5. **No runtime policy changes.** Grants, stored rules, defaults, approval
   modes, and what the engine checks are the same as before. No migration
   and no new API.

## Alternatives considered

- **One long page with more switches.** Not chosen: the owner asked for a
  simpler structure instead.
- **All connections or all bots in one table.** Not evaluated in depth: it
  grows with every bot and connection.
- **Only the rule list of 0132, without switches.** Not chosen: common
  choices would need its keys and its order of precedence.
- **Channel permissions in one place only.** Not chosen: people start from
  the bot as well as from the connection.

## Consequences

- A bot's page shows fewer settings at a time, but one on another tab takes
  one more step, or a search, to find.
- **A switch that is off can be bypassed through the Platform API.** Turning
  off "Delete messages", for example, does not stop a bot that may still
  delete through a raw API call. To prevent that, "Platform API" has to be
  off too, and a narrower `api.` rule that allows a call still wins over that
  switch. The limits of raw API access in 0132 item 3 still apply.
- A permission decides whether an action is allowed; an approval only decides
  whether an allowed one waits. They are on different tabs, Channels and
  Access, and can be mistaken for each other.
- Not verified: no real Discord or Slack connection was used, and the full
  end-to-end test was not run.

## Open questions

- Whether this ADR is accepted, and whether the tabs, their names, and what
  each holds stay as drafted.
- Whether turning off a typed action should also cover the matching Platform
  API calls. That would change the policy of 0132 and needs its own decision.
