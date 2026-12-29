# 0172 — Personal Inbox

- Status: proposed
- Account choices in Inbox and alerts superseded by
  [0235](0235-use-assigned-app-accounts-by-id.md) (proposed).
- Unread dot in item 1 superseded by [0218](0218-inbox-bell-count.md)
  (proposed).
- Superseded in part by [0327](0327-the-inbox-beside-the-chat.md) (proposed;
  the layout chosen by the owner 2026-12-30): approvals whose complete action
  is known can also be decided in the list (item 1), rows and the feed say who
  wrote, where and how many are unread (items 1 and 3), and on wide screens the
  Inbox stands beside the open chat and keeps alerts quiet there too (item 5).
- Date: 2026-12-26
- Deciders: project owner (direction agreed, details proposed)
- Amends [0127](0127-notifications-on-mac-iphone-and-web.md) items 1 and 2
  and [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  item 6 for alert eligibility, and extends the destinations of
  [0130](0130-notification-previews-and-opening-the-chat.md) item 7.

## Context

A person with several busy bots shouldn't have to open every chat to
find out which one needs an answer. An alert can be missed or switched
off. Seeing a request doesn't mean agreeing to it.

## Decision

1. Put a bell beside Friends. Its number counts pending items, a dot
   indicates unread activity. Open `/chats/inbox` to see pending items
   first, then recent activity by day. Offer All, Needs attention,
   Replies and Requests, each with Unread only. Open the source to review
   or act. Allow simple questions to be answered in place, not approvals.
2. Include finished replies and scheduled results, questions, connected
   account choices, approvals and failures needing attention. Include
   incoming friend requests, direct messages, exact `@username` mentions,
   answers to your public questions and the offers and private requests
   that need your decision under [0159](0159-independent-accounts.md).
   Omit general room chatter, tool progress, exchanges between bots and
   automatic learning. Don't expose channel messages, approval actions or
   private drafts in previews.
3. Derive the list from the account's activity, not from delivered alerts.
   Show seven days of ordinary activity. Group replies by conversation,
   separating scheduled from ordinary results. Show the latest and a
   count. A new occurrence has its own ID so a delayed read can't hide it.
   Keep pending items regardless of age while actionable. A later failure
   replaces the earlier one; mark it handled explicitly or clear it on a
   successful reply by the same bot in that chat for the same kind of work.
4. Share read marks across the account's devices. Opening an item or
   focusing its conversation counts as reading it. Mark all read doesn't
   resolve anything. A decision, cancellation or expiry ends the wait.
   Refresh on events and return to the app, and recheck `GET /api/inbox`
   with its ETag for changes elsewhere.
5. Keep alerts off per device until enabled. Start with important activity
   (requests, questions, choices, approvals, mentions and failures).
   Offer replies and scheduled results separately. Keep both on for
   existing opt-ins. Per chat or room, Default follows the device choices,
   Always includes all eligible activity and Muted suppresses alerts.
   None overrides device opt-out or focus. Suppress alerts for a visible,
   focused conversation on that device; while Inbox has focus, suppress
   all of them and update the list without marking it read.

## Alternatives considered

- Omit activity in the focused chat. Rejected: the user wants to find it
  again without being interrupted.
- Count every unread reply on the bell. This obscures the number of
  decisions still waiting. [App icons](0170-unread-messages-on-app-icons.md)
  and Chats already count unread messages separately.

## Consequences

The list isn't an audit log and the seven-day window doesn't erase chat.
Read marks can outlast an alert or arrive on another device after a delay.
An expired focus report or push already in flight can cause an interruption.
New generic alerts open Inbox without quick actions; rebuild native clients
for that destination. Real-device and live push delivery are unverified.

## Open questions

None yet.
