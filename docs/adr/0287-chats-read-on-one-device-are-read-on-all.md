# 0287 — Chats read on one device are read on all

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 (summarized from Korean): reading on the iPhone
  should mark the same as read on the Mac.
- Drafted, not approved individually: everything else below.
- Amends [0103](0103-compact-mode-for-the-chat-list.md) item 7 ("devices do
  not share them") and answers the open question of
  [0170](0170-unread-messages-on-app-icons.md) in part.

## Context

[Inbox](0172-personal-inbox.md) read marks are shared by an account's devices.
Unread counts in the chat list are not: each page counts what arrives while it
is open, so a chat read on the iPhone stayed unread on the Mac.

## Decision

1. A device that shows a conversation on a visible page tells the engine how
   far it has read, with `POST /api/chat/read`: the log cursor for a chat, the
   number of messages for a shared room.
2. The engine keeps the furthest position per chat and room for the account.
   It only moves forward, never past what exists.
3. When that covers a new message, the engine appends a `chat_read` event to
   the account's log. It belongs to no session, so it is no chat activity and
   reaches neither history nor the AI. A reconnecting device gets it in order
   after the messages it covers.
4. The other pages drop the messages it covers from their counts. Folder
   totals and the app icon of a running app follow. Messages after the mark
   stay unread.

Other members of a shared room are not told: these are no read receipts.

## Alternatives considered

- **A frame outside the log.** Not chosen: older clients drop a connection
  that sends an unknown frame, and a sleeping phone would miss it.
- **Counting unread messages in the engine.** Not chosen now: it would also
  change what a new page shows. Marks are enough to share reading.
- **Polling the marks.** Not chosen: later, and more requests.

## Consequences

- The log grows by one small event per chat read that had something new. It
  tells the account's devices which device read which chat, and when.
- A page still starts at zero, so two devices can show different counts for
  messages from before one of them was opened.
- A closed or sleeping app keeps its icon count and its delivered alerts until
  it is opened. Reading elsewhere sends no push.

## Open questions

- Whether this ADR is accepted.
- Whether counts should survive a reload, and whether reading should clear
  icons and alerts of closed apps with a silent push.
