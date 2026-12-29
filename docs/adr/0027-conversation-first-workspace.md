# 0027 — Conversation-first workspace

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Supersedes, in part: [0024](0024-tonal-chat-app-design.md) item 2, where
  the `sidebar` role also covers a top bar. There is no top bar; `sidebar`
  is the roster rail. The rest of 0024 stands.
- Superseded in part by: [0028](0028-quiet-connection-and-status.md)
  (proposed), only where item 2 puts the connection state at the top of
  the rail and shows a connection problem as a strip; a connected app
  shows no connection state, and a progress strip marks connecting and
  reconnecting. The rest of this ADR stands.
- Superseded in part by: [0035](0035-screen-with-the-open-conversation.md)
  (proposed), only the "Screen" entry in the list in item 3 and a screen
  panel without an open bot in item 2; Screen opens from the open
  conversation, and the preview in item 7 belongs to that conversation.
  The rest of this ADR stands.
- Superseded in part by: [0050](0050-white-light-theme.md) (proposed),
  only the warm light tones in item 6; light is white with neutral
  grays. Amended in part by 0050 in item 5: the light `avatar-paper` is
  neutral, so the avatar paper now follows the theme; the inks and the
  dark paper do not change. The rest of this ADR stands.
- Note (2026-12-20, later): at the user's request the Devices control
  in item 2's foot of the rail was removed as redundant with Settings →
  Devices ([0026](0026-settings-window-and-autosave.md)); the foot
  holds Settings, the theme switch, and Disconnect set apart. The text
  below is unchanged.
- Builds on: [0013](0013-design-system.md) (tokens and lint),
  [0024](0024-tonal-chat-app-design.md) (tonal direction),
  [0025](0025-m7-ai-sign-in-from-chat.md) (Connect AI in chat), and
  [0026](0026-settings-window-and-autosave.md) (Settings); none of their
  other decisions change.
- Note: on 2026-12-20 the project owner directed (summarized;
  owner-directed, not drafted defaults):
  - a more premium chat design, inspired by messengers (item 1);
  - no Help pages; they are unnecessary (item 4).
- These directions do not accept this ADR as a whole. The layout, the
  mobile navigation, the avatars, the theme tones, the screen panel, and
  the named tokens are implementation defaults drafted for this change.
- Amended in part by: [0047](0047-chat-explorer-and-group-chats.md)
  (proposed), only where items 2 and 3 have the rail list bots and a bot
  open its chat: the rail holds the chat explorer (bots with their
  folders and chats, and group chats), and a chat row opens its
  conversation, also on a narrow screen. The rest of this ADR stands.
- Superseded in part by:
  [0071](0071-nodes-in-settings-and-a-floating-screen.md) (proposed),
  only the screen panel as a column or pane and its nodes and grants in
  items 2, 3, 7, and 8: the wide workspace has two columns, the screen
  floats over the chat, and nodes are managed in Settings. The standby
  artwork, and showing a live view only on request or while a bot
  really uses the screen, stand. The rest of this ADR stands.
- Amended in part by [0126](0126-chat-list-and-live-viewer-controls.md)
  (proposed), item 7 only in the standby artwork: the former moiré pattern
  is removed in favor of the plain `bg-monitor` surface. Its text, icons,
  and state remain; the rest of item 7 and this ADR stand.
- Amended in part by [0173](0173-focus-when-switching-chats.md)
  (proposed): in item 3, switching chats with a mouse focuses the message
  box instead of the back arrow when the user can write.
- Amended in part by
  [0268](0268-smooth-following-pane-slides-and-exits.md) (proposed): in
  item 3, two panes show while one slides over the other.
- Superseded in part by [0300](0300-calm-floating-chat-layout.md)
  (proposed): the brand at the top of the rail (item 2), the landscape
  avatars (item 5) and the tone values (item 6). That the same name always
  gives the same avatar, and the rest of this ADR, stand.

## Context

The app had a full-width top bar above the roster, the chat, and the
screen panel, holding the brand, the connection state, and the app
actions. It also had a Help dialog, a command help toggle in the composer,
and a tutorial in an empty conversation. The owner asked for a more
premium, messenger-like chat and said the Help pages are unnecessary.

## Decision

1. **Direction (owner-directed).** The conversation comes first, like a
   messenger, within the calm tonal direction of
   [0024](0024-tonal-chat-app-design.md).
2. **No top bar (drafted).** Wide screens show three columns told apart
   by tone: the roster rail, the conversation (the widest), and the screen
   panel. The rail holds the brand and the connection state at its top,
   then pending decisions and the roster, and at its foot the app
   controls: Devices, Settings, the theme switch, and Disconnect set
   apart. A connection problem shows as a strip across the whole
   workspace until it clears.
3. **Mobile (drafted).** Narrow screens show one pane at a time. The rail
   is the list and keeps every app control. A bot opens its chat, and a
   "Screen" entry in the list opens the screen panel; both have a back
   arrow ("Back to bots") to the list. Panes stay mounted, so a chat keeps
   its draft and scroll position, and focus moves to the back arrow and
   returns to the row or entry that opened the pane.
4. **No help pages (owner-directed; removals drafted).** The Help dialog,
   the composer's command help toggle, and the empty-conversation
   tutorial are removed. Commands still work as before. The app keeps
   explaining what needs a decision or went wrong: consent questions,
   errors, inline approvals, and the first-run Connect AI card and hint of
   [0025](0025-m7-ai-sign-in-from-chat.md).
5. **Bot avatars (drafted).** Each bot has a round avatar: a small
   landscape scene printed in one ink on paper, chosen deterministically
   from the bot's name, so the same name always gives the same avatar.
   Avatars are decorative; the name stays text. Their colors are fixed and
   the same in both themes: `avatar-paper` and the inks `avatar-pine`,
   `avatar-clay`, `avatar-blue`, `avatar-plum`, and `avatar-ochre`, each
   at least 4.7:1 on the paper.
6. **Tones and thread (drafted).** Light (main) is warm: a porcelain
   canvas, a stone rail, and charcoal ink; dark is a deep slate whose
   higher layers are lighter. The roles of
   [0024](0024-tonal-chat-app-design.md) stay; only their values change.
   Messages from one sender group quietly, and tool calls, approvals, and
   message actions are compact.
7. **Screen panel (drafted).** The panel shows the node's screen first,
   then the paired nodes and their grants. An idle screen shows standby
   artwork, a monitor with a moiré pattern; it marks that nothing is
   shown and never imitates a live screen. The live view appears only
   after Preview, the view-only preview of
   [0018](0018-m4-app-client-shell-and-device-credentials.md).
8. **Named tokens (drafted).** `web/src/tokens.css` gains, for these
   uses only: `workspace-columns` (the three wide columns),
   `pairing-width` (at most 26rem, for the pairing page and the empty
   Connect AI state), `monitor` and `monitor-foreground` (the standby
   artwork), and the avatar colors of item 5. The generic scales and the
   lint rules of [0013](0013-design-system.md) are not changed.

## Alternatives considered

- Keep the top bar: not chosen; it is chrome above the conversation.
- Keep the Help dialog and the command help: rejected by the owner.
- A bottom tab bar on mobile: not evaluated in depth; the list already
  holds the screen entry and the controls.
- Initials or letter avatars: not chosen; generated scenes are more
  distinct at small sizes and need no user upload.
- A blank or dimmed screen when idle: not evaluated in depth; the
  artwork marks the idle state without looking like a live screen.

## Consequences

- Commands are no longer listed in the app; they are learned from errors,
  approvals, and outside documentation.
- Renaming a bot changes its avatar.
- The avatar and monitor colors do not follow the theme.
- No engine, wire, or API change; 0024 and this ADR stay proposed.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether commands need any in-app discovery without a help page.
- Whether an avatar should survive a rename.
