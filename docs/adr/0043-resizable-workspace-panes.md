# 0043 — Resizable workspace panes remembered on this device

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0007](0007-pairing-and-authentication.md) (owner
  clarification of 2026-12-19, "Web") and
  [0018](0018-m4-app-client-shell-and-device-credentials.md) item 4, as
  already amended by [0033](0033-remember-theme-on-this-device.md) for the
  theme: the browser may also keep the pane widths. Amends 0033's
  consequence that the end-to-end storage checks allow only the theme
  entry. Amends [0027](0027-conversation-first-workspace.md) item 2 only
  where the conversation is the widest column: a side pane the user
  widens may be wider than it, and the conversation keeps only its
  minimum width. Amends [0014](0014-m1-workspace-and-tooling.md) item 11
  and the [0013](0013-design-system.md#m1-implementation-status) M1
  implementation status only where the inline `style` allowlist is
  empty (item 6). The rest of each stands; their text is unchanged and
  keeps the empty allowlist as history.
- Amended in part by [0327](0327-the-inbox-beside-the-chat.md) (proposed): with
  the Inbox in the bot list's place the rail is at least 22rem wide.
- Builds on: [0027](0027-conversation-first-workspace.md) items 2, 3,
  and 8 (three wide columns, one pane at a time on narrow screens, the
  `workspace-columns` token) and
  [0035](0035-screen-with-the-open-conversation.md) items 3 and 4 (no
  screen panel without a bot); none of their decisions change.
- Amended in part by:
  [0071](0071-nodes-in-settings-and-a-floating-screen.md) (proposed):
  there is no screen panel, so items 1 to 4 and 6 apply to the bot list
  only; "Resize screen panel" and `--workspace-screen` are gone, and a
  `screen` field in an older `croffle.pane-widths` entry is ignored. The
  text below is unchanged.
- Amended in part by:
  [0103](0103-compact-mode-for-the-chat-list.md) (proposed), only that
  `localStorage` may also hold `croffle.compact-chats`.
- Note (2026-12-24): the proposed
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md) amends
  item 4 in the Mac and Windows apps, which keep the width themselves instead
  of in `localStorage`. The text below is unchanged.
- Note (2026-12-29): the proposed
  [0300](0300-calm-floating-chat-layout.md) amends item 3: without a saved
  width the bot list is 17.5rem wide. The limits stand.
- Note (2026-12-30): the proposed [0367](0367-a-new-browser-view.md) adds a
  column for the large screen view beside the chat, with a divider like the bot
  list's and its width in `croffle.screen-width`.
- Note: on 2026-12-20 the user asked that the left and right workspace
  sidebars can be made wider or narrower freely and that the widths are
  remembered like the theme (summarized). The bounds, controls, and
  storage below are drafted for this change and not approved by the
  owner.

## Context

On wide screens the workspace shows the bot list, the conversation, and,
with a bot open, the screen panel
([0027](0027-conversation-first-workspace.md),
[0035](0035-screen-with-the-open-conversation.md)). The side columns
have fixed responsive widths, `clamp(16rem, 21vw, 19rem)` for the bot
list and `clamp(18rem, 24vw, 22rem)` for the screen panel, and cannot be
changed. On the web, the browser keeps only the device key and, since
[0033](0033-remember-theme-on-this-device.md), the theme.

## Decision

1. **Resizable side panes (asked for by the user).** On desktop widths
   (64rem and wider) the bot list and the screen panel each have their
   own divider toward the conversation. Settings, the narrow
   one-pane-at-a-time layout, and the rule of no screen panel without a
   bot do not change.
2. **Controls (drafted).** Each divider is a focusable vertical
   separator named "Resize bot list" or "Resize screen panel" that can
   be dragged. Left and Right move it 16 CSS pixels, Home and End set
   that pane to its narrowest and widest allowed width, and a double
   click resets that pane to its default.
3. **Defaults and limits (drafted).** Without a saved width a pane keeps
   today's responsive default. The bot list is at least 14rem, the
   screen panel at least 17rem, and the conversation at least 23rem;
   each side pane is at most what remains after the other pane as shown
   and the conversation's minimum, so the conversation never collapses.
   When the window is too narrow for the widths, a width the user set
   takes precedence over a default, ties are settled the same way every
   time, and the saved width is kept and used again once the window is
   wide enough.
4. **Storage (drafted).** One `localStorage` entry,
   `croffle.pane-widths`: a JSON object with the optional fields
   `roster` and `screen`, each a positive integer in CSS pixels. Only a
   side the user changed is stored, clamped to its allowed width;
   resetting a side removes its field, and resetting both removes the
   entry. It is written only when the user moves or resets a divider,
   never on load or when the window is resized. A missing or invalid
   entry or field means the default; if storage is refused, the defaults
   apply and a change lasts only for that page load.
5. **Local only (drafted).** Like the theme of
   [0033](0033-remember-theme-on-this-device.md), the widths belong to
   this browser or device: Disconnect, revocation, and pairing again
   leave them in place, and they are never sent to the engine. No
   engine, API, or wire change.
6. **Inline widths (drafted).** The two widths reach the layout through
   the documented allowlist of dynamic numeric CSS variables of
   [0013](0013-design-system.md) item 4: `--workspace-roster` and
   `--workspace-screen`, set only in `PaneColumns.tsx`. No other lint
   rule changes.

## Alternatives considered

- Fixed widths only: not chosen; the user asked for free resizing.
- Typed `attr()` values in CSS instead of inline CSS variables: not
  chosen; some browsers do not support them.
- An engine setting: not chosen; it would apply to every device and
  screen size.
- Widths as a share of the window: not chosen; a pixel width stays as
  set when the window changes size. Not evaluated in depth.
- Pointer-only dragging: not chosen; the dividers must work from the
  keyboard.
- Dragging a pane closed or the conversation narrower than its minimum:
  not chosen; every pane stays usable.

## Consequences

- `localStorage` may hold `croffle.pane-widths` next to `croffle.theme`
  and the device key's fallback entry. It is not a secret: same-origin
  script can read or change it, which reveals or changes only the pane
  widths, and the app reads it only as numbers clamped to the allowed
  widths.
- Like every web storage it is bound to the exact origin; another
  address, port, or scheme starts with the default widths.
- The end-to-end storage checks allow these two entries in
  `localStorage`, `croffle.pane-widths` with only its optional `roster`
  and `screen` fields.

## Open questions

- Whether this ADR is accepted.
- Whether narrow screens or Settings should get resizable panes.
