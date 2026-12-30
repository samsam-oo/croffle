# 0266 — Typing Vault values on a node's desktop

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): desktop typing in every turn.
- Date: 2026-12-28
- Deciders: project owner (details pending review)
- Owner direction, given in chat: let Vault work with Computer Use as
  plain automatic input, without hiding the screen afterwards. Everything
  else below is a drafted detail, not approved individually.
- Amends [0237](0237-vault-and-secure-forms.md) (proposed) items 2 and 5
  for desktop typing only. The website rules don't change.
- Note, 2026-12-29: [0322](0322-no-alerts-for-sent-private-values.md)
  (proposed) amends item 6. A use shows only in Inbox and Vault activity
  and raises no alert.

## Context

[Secure forms](0237-vault-and-secure-forms.md) only reach web pages in the
original workspace's default browser. A bot working in an app on a
[node's desktop](0058-ai-screen-observation-through-cua-driver.md) can't
use a saved value there. With `/computer` it would have to know the
value and write it in its input. A native app also has no website
origin to match, and an item without an origin can't grant bot access.

## Decision

1. Add a per-item setting, `desktop`, off by default, also for existing
   items. It requires automatic approval and at least one bot. Only with
   it may an item without an origin grant bot access. An item linked to
   a 1Password connection keeps inheriting the connection's current bots
   and automatic approval, now also without an origin. The setting never
   widens website use: secure forms still require the exact origin and all
   their checks.
2. Add two `/secrets` operations. `desktop_items` lists names and fields
   of the items this bot can type, never values, provider references or
   origins. `type_desktop` names one item, one field and optionally a
   node and window. The engine resolves the value and sends it to the
   node. Neither the bot's input nor the tool answer contains it.
3. For `type_desktop`, accept the same callers as for `/secrets`: the
   user's private direct chat or an eligible schedule, with the item named
   in the call.
   Require Computer use on Auto, an unlocked Vault, a current grant with
   the setting on, provider checks for linked items, and the node's
   existing `screen` scope and bot access. Otherwise refuse it. There is
   no approval card. Live 1Password and Dashlane logins don't qualify.
4. Only type. Don't press Enter or Tab, or click. The bot clicks the field
   first with `/computer`. Accept 1 to 2048 bytes without control
   characters, and require a recent look at the screen as for other
   `/computer` input. After authorization return only `typed` or `failed`,
   drop the driver's answer and never retry automatically. `typed` means
   the driver accepted the input. Never type `file` fields: omit them from
   `desktop_items` and refuse one in `type_desktop`.
5. Don't block or mask screenshots or accessibility trees afterwards.
   Document that the bot can read what it typed into a visible field.
6. Record each use in Vault activity with `desktop` in place of the
   origin, and send the existing use alert.

## Alternatives considered

- **Blocking observation after typing.** The owner declined it.
- **Giving the value to the bot.** It would always reach the AI provider
  and the chat's tool events, even for a masked field.
- **An approval card each time.** It would not be automatic input. The
  standing consent is the item's setting instead.
- **Matching a native app's identity.** Not checked. A window can
  impersonate another, so a matching name or title would not prove which
  app receives the value.

## Consequences

- There is no origin check. A wrong or hostile window, or whatever has
  the focus, receives the value.
- A bot, or a page steering it, can type the value into a visible field
  and read it from a screenshot. The AI provider then has it. Treat an
  item with this setting as readable by its bots, and use credentials
  with limited access.
- A bot added to a 1Password connection later can also type the linked
  items that have this setting on.
- Locking Vault stops new typing but can't recall typed values. The
  [protection of browser profiles](0238-vault-lock-and-browser-approvals.md)
  doesn't extend to the node, its apps or their sign-ins.
- The value crosses the link from engine to node. The node and Cua Driver
  see it.
- `typed` proves neither that the right field received the value nor that
  a sign-in worked. `failed` may still have typed something.
- This was not tried with a real Cua Driver, Mac or Windows computer.

See [setup](../../README.md#typing-into-desktop-apps), the
[tool contract](../documents.md#type-into-a-desktop-app) and
[security limits](../security.md#typing-on-a-nodes-desktop).

## Open questions

None yet.
