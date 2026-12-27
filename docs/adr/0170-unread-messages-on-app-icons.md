# 0170 — Unread messages on app icons

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (app icon counts requested; details proposed)
- [0212](0212-windows-desktop-and-screen.md) (proposed) extends the
  live count in items 1 and 2 to the Windows taskbar, without push.

## Context

The user wants to see unread messages on the iOS, Android and macOS app
icons. [Chats](0103-compact-mode-for-the-chat-list.md) counts messages
only while a page lives. A sleeping or closed app may receive a push
without a running page, but not every message produces a push.

## Decision

1. Use the existing per-device notification choice and system permissions
   of [0127](0127-notifications-on-mac-iphone-and-web.md) and
   [0161](0161-android-pairing-and-push.md). Updating the icon never asks
   for permission. Clear the count at zero, on opt-out, on Disconnect and
   when changing servers.
2. The active engine page sends `set_unread_count` the total for accessible,
   unarchived direct chats, group chats and shared rooms. Count each chat
   once, including pinned chats, never adding folder totals. Send the
   absolute total again on resume, even zero. A new page starts at zero;
   neither initial history nor this device's own messages add to the count.
3. While the page sleeps or is closed, estimate locally from delivered
   `reply_finished` pushes authenticated for the current pairing using
   [0130](0130-notification-previews-and-opening-the-chat.md). Never count
   a generic alert, a question or an approval. The page replaces this
   estimate rather than adding it to its own count.
4. Request Apple badge permission with alerts only on explicit enable.
   A local-only Mac can show the live total. On both Apple platforms
   only the signed notification extension with a preview key can update
   the estimate from push.
5. On Android 8 or later, put the
   count on one silent, dismissible “Unread messages” notification on
   its own channel. It opens only the app. Zero removes this notification,
   not the individual alerts. Dismissal loses the estimate until the next
   delivery or page update. The launcher may show a number, a dot or
   neither. Android 7 keeps the existing alerts only.

## Alternatives considered

- Counting only alerts would miss live messages, including those for which
  a timely receipt suppresses push.
- Tracking read positions in the engine would change what unread means on
  reload and across devices. That is a separate decision.

## Consequences

The icon can reveal activity to someone who sees the device. Badge state
needs no chat text or chat identifiers, web storage, history lookup or
change to the engine, gateway or push format. A missed or late push can
leave a temporary undercount or overcount. See the [device checks](../quality.md#app-icon-badges)
and [notification boundaries](../security.md#notifications).

## Open questions

Whether to synchronize read positions across devices remains open under
[0103](0103-compact-mode-for-the-chat-list.md#open-questions).
