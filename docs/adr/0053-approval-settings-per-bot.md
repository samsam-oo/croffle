# 0053 — Approval settings per bot

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Partially superseded by [0229](0229-per-bot-approval-defaults.md)
  (proposed): only the environment fallback in item 3 is removed.
- Note: on 2026-12-20 the owner corrected
  [0046](0046-automatic-approval-by-default.md) (summarized,
  owner-directed, not drafted defaults): the approval mode must be
  configurable per bot; the Settings page "Bot AI" becomes "Bot
  settings" with a list of bots, and choosing a bot manages its AI
  model order and its detailed approvals; automatic approval stays the
  default. The policy fields, the setting key, the route, the fallback
  rules, and the page layout below are drafted for this change and not
  approved by the owner.
- Amends, in part: [0046](0046-automatic-approval-by-default.md) items
  1 and 3 to 6 and its "per bot" alternative, and the page "Bot AI" of
  [0026](0026-settings-window-and-autosave.md) item 1, whose "Model
  order" of [0034](0034-ordered-account-and-model-steps.md) item 11
  moves, unchanged, onto each bot's page. Their texts are not
  rewritten; where they say "Bot AI" they mean what is now "Bot
  settings".
- Amended in part by: [0056](0056-bots-in-the-settings-sidebar.md)
  (proposed; the owner's 2026-12-20 correction that the bots belong in
  the left Settings sidebar, not in the page): in item 7 the bots are a
  branch under "Bot settings" in the sidebar, and choosing one shows
  its page directly, without a list of bots or "Back to bots" on the
  right. The rest of this ADR stands.
- Amended in part by: [0062](0062-mcp-servers-assigned-to-bots.md)
  (proposed): the `commands` category of item 1 also gates every agent
  `/mcp call` to an MCP server assigned to the bot, and since the proposed
  [0102](0102-stdio-commands-entered-in-the-app.md) every `/mcp tools` of a
  server entered as a command.
- Amended in part by: [0079](0079-browser-for-bots-on-a-node.md)
  (proposed): the `computer` category of item 1 also gates every agent
  `/browser` action.
- Amended in part by:
  [0104](0104-the-ai-manages-croffle-itself.md) (proposed): the agent's
  `/manage` asks for every request, whatever the categories of item 1 say.
  They keep their meaning for every other action.
- Amended in part by:
  [0109](0109-automatic-learning-on-by-default-and-set-per-bot.md)
  (proposed): the `skills` category of item 1 also decides whether a new
  learned skill may become active by itself (only on Auto), and the bot's
  page of item 7 has one more section, "Automatic learning". Since the
  proposed [0275](0275-learned-and-imported-skills-on-by-default.md) the
  `skills` category decides only `/skill enable` again, not whether a new
  learned skill becomes active.
- Amended in part by:
  [0118](0118-permission-to-manage-croffle-per-bot.md) (proposed): the
  bot's page of item 7 also has a section "Permissions". It decides whether
  the bot may use `/manage` at all, and is not an eighth category.
- Amended in part by:
  [0076](0076-channel-connections-owned-by-one-bot.md) (proposed): the
  `channels` category of item 1 also gates risky `/discord` and `/slack`
  commands, every `/webhook send`, and risky automatic answers in a
  channel.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): item 4's "Group chats are
  unchanged" no longer holds. A typed command in a group follows the
  bot it is addressed to (the lead, or a leading mention), and the
  agent's tools there follow the bot running the turn, as anywhere.
- Amended in part by:
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  (proposed): items 1, 3, 6 and 7 have two more categories, `mcp`, which
  takes over what 0062, 0070 and 0102 put under `commands`, and `mcp_setup`,
  which is `manual` whatever the fallback says and is not set by "Approval
  mode" Auto. The text below is unchanged.
  [0241](0241-approval-mode-for-all-nine-categories.md) (proposed) later
  removes that exception for "Approval mode" Auto, not the Manual default.
- Amended in part by: [0278](0278-notices-between-chats.md) (proposed): the
  `bots` category of item 1 also gates `/notify send` to a chat of another
  bot, not to one of the same bot.

## Context

[0046](0046-automatic-approval-by-default.md) (proposed) made every
approval gate follow one engine-wide `CROFFLE_APPROVAL_MODE`, read at
startup, with no UI, and listed a per-bot choice as not chosen. The
owner wants each bot to have its own approval settings in the app: one
bot may act freely while another asks first, and within a bot, for
example, Computer Use may ask while commands do not. The Settings page
"Bot AI" picks a bot and then shows only its model order, so there is
no place for other per-bot settings.

Forces: existing installations, including ones started with
`CROFFLE_APPROVAL_MODE=manual`, must not silently lose their approvals;
a change must apply without a restart; requests already pending must
never be decided by a setting change; authentication, scopes, the
secret guard, group-chat rules, the automatic-turn limits, and who is
recorded as requester and decider must not change; `GET /api/ai` and
`POST /api/ai/settings` keep their contract.

## Decision

1. **Seven approval categories per bot.** A bot's approval policy is
   one JSON object with exactly these seven fields, each `"auto"` or
   `"manual"`, all required, no others:

   | Field | Gate | UI label |
   |---|---|---|
   | `commands` | risky `/run`, `/read`, and `/write`, typed or sent by the agent | Commands and files |
   | `computer` | every `/computer` action | Computer use |
   | `channels` | risky `/say` and `/react` of the agent | Channel messages |
   | `soul` | the agent's SOUL `edit` and `link` | SOUL changes |
   | `skills` | `/skill enable` | Skills |
   | `schedules` | `/schedule create` and `upgrade` | Schedules |
   | `bots` | `/bots send` and `delegate` | Bot handoffs |

   `manual` is the manual mode of 0046 item 2 for that gate (a pending
   approval any active device decides); `auto` is its auto mode of item
   3 (decided at once, no approval event, card, or push, with the same
   `ai_tool`, `result`, and approved rows bound to the turn's device and
   time). What counts as risky, and every check of 0046 item 4 except
   when the classifier runs (item 4 below), is unchanged.

2. **Stored per bot.** The policy is the setting `bot.<id>.approvals`
   in `croffle.settings`, written through the settings registry like
   other settings: only by an active paired device (not a node), only
   for an existing bot, only in the exact shape above, and with a
   `settings_changed` event (text the key, `bot_id` the bot, the writer
   as actor, never the value) in the same transaction. It is separate
   from `bot.<id>.ai`: saving one never changes or waits on the other.
   No migration writes it; bots start without one.

3. **The environment is only a fallback.** `CROFFLE_APPROVAL_MODE`
   keeps its values, its default `auto`, its refusal of any other value
   (empty included) at startup, and its restart rule, but now applies
   only to a bot with no stored policy, for all seven categories. A
   stored policy always wins. An installation started with `manual`
   therefore keeps asking for every bot until someone saves a bot's
   approvals, and one on the default keeps acting at once.

4. **Read at each decision.** The risk classifier runs again in both
   modes, first, for typed commands and for the agent's node and
   channel requests (0046 item 4 skipped it in auto mode); an action it
   allows takes the allowed route without reading any policy. Every
   action that could be gated (a risky command or channel post, every
   `/computer` action, a SOUL `edit` or `link`, `/skill enable`,
   `/schedule create` or `upgrade`, `/bots send` or `delegate`) reads
   the bot's effective policy afresh at that moment, not when the turn
   starts: a change applies to the next such action, including later
   actions of a turn already running. The bot whose policy applies is
   the bot of the direct chat
   for a typed command, and the bot running the turn for the agent's
   tools, also in scheduled and automatic turns and in a handoff's
   target. Group chats are unchanged: typed actions there stay plain
   chat, and their bots have no tools.

5. **Pending stays pending.** Switching a category to `auto` approves
   nothing: a request already waiting is approved, denied, or expires as
   before. Switching to `manual` affects only later actions.

6. **Dedicated route.** `GET /api/ai/approvals` answers
   `{"bots":[{"bot_id":<id>,"approvals":<policy>},…]}`: every bot, in
   bot ID order, with its effective policy (the stored one, or all seven
   fields at the fallback mode). `POST /api/ai/approvals`
   `{"bot_id":<id>,"approvals":<policy>}` stores the whole policy and
   answers `{"ok":true}`; a missing or extra field, another value, or an
   unknown bot is refused and stores nothing. Both take the device key
   like the other device routes. `GET /api/ai` and
   `POST /api/ai/settings` are unchanged.

7. **"Bot settings" in the app.** The Settings page "Bot AI" is renamed
   "Bot settings" (still under Intelligence). It shows every bot as a
   full-width vertical list, also when there is only one bot; each entry
   is a button named exactly by the bot's name. Choosing one opens that
   bot's page, titled with the bot's name, with "Back to bots" and two
   sections:
   - **Model order**, unchanged from
     [0034](0034-ordered-account-and-model-steps.md) and
     [0036](0036-guided-sign-in-and-models-from-the-clis.md).
   - **Approvals**, with an "Approval mode" select: "Auto" or "Manual"
     sets all seven categories at once, and a mixed policy shows
     "Custom". "Customize approvals" expands one Auto/Manual select per
     category, labeled as in item 1, each changed on its own.

   Opening "Bot settings" (from the rail, again, or after a reload)
   always shows the list; the chosen bot is not remembered. Searching
   Settings for "Model order" or "Approvals" opens the page of the open
   chat's bot (else the first bot) at that section.

   Like the rest of Settings
   ([0026](0026-settings-window-and-autosave.md)) there is no Save:
   each choice posts the bot's whole policy at once, a failure is shown
   on the page with a retry, and other devices refresh on the
   `settings_changed` event.

8. **Tests and demo.** Engine constructors keep the `auto` fallback;
   approval-flow tests choose manual through the fallback or a stored
   policy. The end-to-end demo no longer sets `CROFFLE_APPROVAL_MODE`:
   it runs a risky command at once on the unconfigured bot, then turns
   that bot to Manual in Bot settings before denying and approving
   risky actions.

## Alternatives considered

- Keeping one engine-wide mode (0046 as drafted): rejected by the
  owner's correction.
- Removing `CROFFLE_APPROVAL_MODE`: not chosen; installations that set
  `manual` would silently start acting without approvals.
- Storing the fallback per bot at startup (copying the environment into
  every bot's setting): not chosen; it would make the variable a hidden
  one-time seed and record values nobody chose.
- One `auto`/`manual` switch per bot without categories: not chosen; the
  owner asked for detailed approvals.
- Adding approvals to `bot.<id>.ai`, `GET /api/ai`, or
  `POST /api/ai/settings`: not chosen; it would change their contract and
  tie approvals to the model order's lock and 128 KiB limits.
- Partial updates (`POST` with only the changed field): not chosen; the
  whole policy keeps the stored value always complete.

## Consequences

- Risks of 0046's auto mode now apply per bot and per category; a bot
  without a stored policy follows the engine's fallback, so its
  behavior can still change with a restart under another
  `CROFFLE_APPROVAL_MODE`, while a saved bot's does not.
- A change takes effect within a running turn, so a long turn may mix
  manual and automatic decisions; pending requests stay as they were.
- Any active device can lower or raise any bot's approvals; it is a
  `settings_changed` event, as visible as a model order change.
- Not yet verified: any real Codex or Claude Code turn under a per-bot
  policy.

## Open questions

- Whether this ADR is accepted, and whether the categories, the field
  names, the fallback rule, and the layout stay as drafted.
- Whether new bots should start with a stored policy rather than the
  fallback, and whether categories should be finer (for example per
  node or per channel).
