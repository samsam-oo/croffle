# 0267 — Show sent chat messages before the engine confirms them

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-28: show a chat message as soon
  as it is sent, as an exception for sending chat messages only. Everything
  else below is a drafted default, not approved individually.
- Amends in part:
  - [0018](0018-m4-app-client-shell-and-device-credentials.md) (proposed),
    item 3, "Actions are shown when the engine confirms them": only for
    sending chat messages;
  - [0037](0037-send-during-a-reply-and-paged-history.md) (proposed),
    item 3: the sending device shows a message before its `user` event.

## Context

The message field emptied at once, but the message only appeared when its
`user` event came back. On a slow connection it seemed to be gone for a
moment. In a new chat it was missing until the chat had been created.

The protocol gives a sent message no ID. Its event doesn't say which send it
came from, and a refusal carries only a code.

## Decision

1. **Chat messages only.** Show a sent message at once at the end of its
   chat, on the sending device. Approvals, deletes, renames, archiving and
   other actions don't fall under this exception.
2. **Same bubble.** When the event arrives, it takes over that bubble. The
   text isn't shown twice and no motion plays again.
3. **Matching without a wire ID.** Match a `user` event of this device with
   the oldest message on its way that has the same chat, exact text and
   number of images. The protocol doesn't change.
4. **Sending.** After 1 second without an event, show "Sending…" in place
   of the time.
5. **Not sent.** Mark a message as "Not sent", with the reason, when the
   engine refused it or when a new connection doesn't bring its event. A
   refusal counts only if nothing else sent could have caused it. Otherwise
   the general error shows in the banner at the top and the message stays on
   its way. A possible node command keeps waiting while a reply is open, since
   the engine stores it only when its turn comes.

   Report a message that failed in one place, where the user can see it:
   - on the message itself, without a banner, while its chat is on screen;
   - with "A message was not sent" at the edge of the log, beside "Jump to
     latest", if that chat is open but the message is out of view;
   - in the top banner, naming the chat, while that chat isn't on screen.
     Opening the chat or dismissing the banner ends it.
6. **The user decides.** "Retry" sends the message again as the newest one,
   with its images uploaded again. "Edit" puts text and images back in the
   message field, before any draft. "Discard" removes the message from
   view. Nothing is resent automatically. If the event of a message marked
   "Not sent" still arrives, the message counts as sent.
7. **Memory only.** Keep these messages in the page's memory, never in
   browser storage. Disconnecting or losing the pairing clears them.
8. **Images.** In an existing chat, images are uploaded first and stay in the
   message field meanwhile. The message shows once they are uploaded.
9. **New chat.** Show the first message, images included, while its chat is
   being created. If that fails, the draft returns to the field with the
   error.
10. **Shared rooms.** Show a post at once too. If it can't be sent, remove it
    and return its text to the field. There is no "Not sent" state there.

## Alternatives considered

- **Waiting for the engine, as before.** Every message is confirmed when it
  shows, but each send feels as slow as the connection.
- **An ID per message in the protocol.** Matching would be exact, also for
  refusals, and the engine could recognize a repeated send. It needs a change
  to the protocol and the engine. It remains an option.
- **Resending automatically after a reconnect.** The engine may already have
  the message, and a turn can run tools with side effects.
- **Keeping unsent messages in browser storage.** Chat text isn't stored on
  the device ([0018](0018-m4-app-client-shell-and-device-credentials.md)
  items 3 and 4).

## Consequences

- A message on screen is no longer proof that the engine has it. In the
  first second it looks sent; only screen readers hear that it is still
  being sent.
- **"Retry" can run a turn twice.** After a lost connection, "Not sent" means
  not confirmed. If the engine got the first copy after all, the bot answers
  both and may repeat tool calls. The bubble gives the lost connection as the
  reason, but doesn't mention this risk.
- **A reload loses messages that aren't confirmed.** So does closing the page,
  also when the system ends the app in the background. A message the engine
  had stored returns with the history; any other is gone without notice.
- Other devices see a message only once the engine has stored it.
- The banner names one chat at a time, the one whose message failed last.
  Dismissing it covers every failed message so far. Another error already in
  the banner comes first.
- A node command that never reached the engine can stay on "Sending…" if a
  reply was open at the reconnect, until another reconnect.
- Checked with a fake engine in Chromium. Shared rooms and group chats were
  only tested without a browser. Not verified: a real engine, real phones,
  Safari and the native apps.

## Open questions

- Whether the project owner accepts the drafted defaults
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether a message ID in the protocol should make retries safe.
