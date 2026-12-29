# 0103 — Compact Mode for the chat list

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the user asked for a second way to show the chat
  list and approved it as a feature (summarized): a menu button right of
  "Search chats" with one switch, "Compact Mode". On, the default, keeps
  the list as it is. Off shows larger avatars, the title and time, and
  below them one line of the latest message with a badge for unread
  messages.
- Note (2026-12-22, later): the owner directed that on mobile, in both
  views, a chat is archived only from its actions menu, without an archive
  button on any row, the open chat's included (item 8).
- Note (2026-12-29): with proposed [0318](0318-files-in-chat.md)
  `last_message` can carry `file_count`, and then its text can be empty.
- Drafted for this change and not approved by the owner: everything else
  below, namely where the choice is stored, what the line may show, the
  new tree field, and what counts as unread and for how long.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0047](0047-chat-explorer-and-group-chats.md) item 3, only that rows
    are always one line, that there are no unread counts, and that the
    latest message is only an accessible description;
  - [0074](0074-flat-chats-folders-and-a-helper-model.md) items 1 and 10,
    only what a row shows, that on a touch screen the open chat's row has
    its own button to archive it, and the fields of a chat in
    `GET /api/chat/tree`;
  - [0007](0007-pairing-and-authentication.md) (owner clarification of
    2026-12-19, "Web") and
    [0018](0018-m4-app-client-shell-and-device-credentials.md) item 4, as
    already amended by [0033](0033-remember-theme-on-this-device.md) and
    [0043](0043-resizable-workspace-panes.md): the browser may also keep
    this choice, and the end-to-end storage checks allow its entry.
- Builds on: [0037](0037-send-during-a-reply-and-paged-history.md) (a new
- Amended in part (2026-12-23; proposed
  [0126](0126-chat-list-and-live-viewer-controls.md)): search is full-width,
  with "Organize", "New folder", and "Chat list options" as ordered actions
  above it. Item 1's former right-of-search placement is superseded.
  socket gets the latest 100 events) and
  [0052](0052-date-dividers-and-event-times.md) (event times).
- Amended in part (2026-12-29; proposed
  [0309](0309-previews-show-the-last-message.md)): in item 6, `text` and the
  app's own line are the start of a reply's last message, not of the whole
  reply.
- Note (2026-12-24): the proposed
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md) amends
  item 4 in the Mac and Windows apps, which keep the choice themselves instead
  of in `localStorage`. The text below is unchanged.

- Proposed [0200](0200-mobile-messenger-navigation.md) amends items 2
  and 4: narrow browsers default to previews and both explicit choices
  are remembered.
- Superseded in part by [0300](0300-calm-floating-chat-layout.md) (proposed;
  owner-approved on 2026-12-29 that previews are the default at every width):
  item 2's default. Amends where the switch is on wide screens (item 1) and
  what a row with a preview shows (item 3): the bot's name first, the message
  without Markdown marks, and no time on wide screens.

## Context

The flat list of [0074](0074-flat-chats-folders-and-a-helper-model.md)
shows one line per chat: small avatars, the title, its bots, and a live
state. That fits many chats, but does not say what was last written, when,
or whether something new came in, as messengers do.

The app has only part of the log. A new socket starts with the latest 100
events of the whole engine, so for a quieter chat the app knows no message
until that chat is opened. The app also keeps no chat data on the device,
and the engine does not record what a device has read.

## Decision

1. **One switch (user-approved; label of the button drafted).** "Chat list
   options", the menu button beside full-width search, opens a small panel
   with the switch "Compact Mode". A change applies at once. There is no
   separate name for the other view.
2. **On, the default (user-approved).** A chat stays one line, as before.
3. **Off (user-approved; details drafted).** A chat's row has larger
   avatars, two overlapping ones for a group chat. The first line holds the
   title and the time of the latest message: the time of day for today,
   "Yesterday", or a date. The second line holds the start of that
   message, cut to one line. It begins with who wrote it, except for a
   bot's reply in a direct chat. A finished reply counts as one message,
   also when tool steps split it in the chat: the line shows the start of
   the whole reply, not of the part after the last step, and the time is
   when the reply was finished, not when it began. When several bots of a
   group answer at once, the reply finished last is the latest, whichever
   began first. A chat without a message says "No messages
   yet", and an unknown time is left out. The bots' names no longer show in
   the row; they stay in its accessible name and the title's tooltip.
   Folders, order, pins, live states, actions, selection, dragging, and
   keys are the same in both views.
4. **Kept on this device (drafted).** One `localStorage` entry,
   `croffle.compact-chats`, with the value `false` while Compact Mode is
   off; turning it on removes the entry. Any other value means on. If
   storage is refused, the choice lasts for that page load. Like the theme
   it stays through Disconnect and is never sent to the engine.
5. **What the line may show (drafted).** Only a message of the user or a
   bot, as plain text with hidden characters spelled out, as in the chat. A
   typed node command appears as a fixed label without its arguments, a
   failed reply as "Reply failed", and one stopped before its first word as
   "Reply stopped". Tool steps, approvals, and channel messages never
   appear. The line is also part of the row's accessible description, in
   both views.
6. **Latest message in the tree (drafted).** A chat in
   `GET /api/chat/tree` may have `last_message`:
   `{"cursor","kind","bot_id","actor_id","created_at_ms","text"}`, with
   `kind` `user` or `assistant`, `actor_id` 0 when there is none, and
   `text` the start of the message or whole reply on one line, at most 120
   characters. For a reply, `cursor` and `created_at_ms` are those of its
   final `assistant` event, and `text` starts at its first stored part that
   is not blank; the newest `cursor` decides which message is the latest. A
   typed node command is cut after its verb and node, such as
   `/run@2`, so its path, arguments, and contents are not in the field. The
   field is absent without such a message. The app reads the events it holds
   by the same rules, and what it holds wins. It uses the field only for a
   chat without a message among those events, or when the field has the same
   `cursor` as the latest reply and the first parts of that reply are not
   among them. The request stays one for the whole list. There is no
   migration and no new event.
7. **Unread since the page was opened (user-approved badge; meaning
   drafted).** In both views a badge counts the messages that came into a
   chat while it was not on the screen, also because the page was in the
   background: each finished reply of a bot once, and each message sent
   from another device. Messages that come in after a lost connection
   returns count too. Not counted are messages from this device, tool
   steps, a reply still being written or one that failed or was stopped,
   and anything that was there when the page was opened. Seeing the chat
   clears its count. The counts live in page memory only: a reload starts
   at none, and devices do not share them.
8. **Archiving on mobile (owner-directed; bounds drafted).** On a screen
   narrower than 64rem, or with a touch pointer, no row has an archive
   button of its own, in either view: "Archive" stands in "Actions for
   <title>", whose button is always visible on touch. With a mouse on a
   wider screen the archive button still shows on hover and focus.
   Archiving itself and "Undo" do not change.

## Alternatives considered

- Two named views, such as "Basic" and "Compact": not chosen; the user
  asked for one switch.
- The expanded view as default: not chosen; the user asked to keep the list
  as it is.
- An engine setting for the view: not chosen; it would apply to every
  screen size, like the theme and the widths.
- Fetching each quiet chat's history for its line: not chosen; one request
  per chat for text most users never read.
- Keeping the latest messages or counts in the browser: not chosen; no chat
  data is stored on the device.
- Unread counts kept by the engine and shared by devices: not chosen for
  now; it needs a read position per device and chat, and a rule for what
  existing history counts as.

## Consequences

- With Compact Mode off, the start of each chat's latest message is visible
  in the list to anyone who sees the screen. The engine sends it to every
  paired device in either view; those devices could read the chats before.
- A badge is not a complete record: messages that arrive while no page is
  open are never counted.
- `localStorage` may hold `croffle.compact-chats` next to `croffle.theme`,
  `croffle.pane-widths`, and the device key's fallback entry. It is not a
  secret and says nothing about any chat. Another address, port, or scheme
  starts with Compact Mode on.
- An app without this change ignores `last_message`. With an engine that
  does not send it, a quiet chat shows no message until its events are
  loaded.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether unread messages should be kept by the engine, to survive a reload
  and be the same on every device.
