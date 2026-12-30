# 0362 — Reply to a message

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): messages can be
  answered. The owner approved a picture of it: Reply below a message, one line
  of the original in the message field with an X, the same quote in the sent
  bubble, a press on it going to the original, and on phones a swipe to the
  left. This replaces "Quote reply". If the original goes, the quote says
  "Deleted message".
- Drafted for this change and not approved individually: everything else below.
- Amends in part (all proposed, their texts unchanged):
  - [0041](0041-chat-markdown-and-formatting.md) item 7 and
    [0306](0306-one-chat-component.md) item 5: "Quote reply", which put the
    text into the draft, is gone;
  - [0039](0039-agent-history-task-skill-and-node-tools.md): `/history` tells
    which message a user's message answers.

## Context

"Quote reply" pasted a copy of the text into the draft. It filled the message,
did not lead back, stayed when the original went, and counted as the user's own
words in titles, search and recall.

A bot's reply is no single event. The app shows it in parts, each named by the
event it starts at, which is also what a message link holds.

## Decision

### In the app

1. **Where Reply is.** In the bar that shows below a message under the pointer
   or keyboard, in its right-click and long-press menu, and on touch as a swipe
   to the left. Swiping right still goes back. Scrolling, wide code and tables,
   selected text and a resting finger keep their own gestures. The device gives
   a light tap once letting go will answer.
2. **One list of actions** makes both the bar and the menu, so each new action
   is added once.
3. **The draft keeps it.** One message can be answered at a time. The choice
   stays with its chat's draft for as long as the page is open, also without
   text, and comes back with a message that was not sent. X lets go of it, and
   so does Escape in the field once there is no running reply to stop.
4. **Whom it asks does not change.** In a group a reply goes to whom it
   mentions, else to the lead, also when it answers another bot's message.

### Engine and wire, chats with bots

5. **Only a position is stored.** `SendChat.reply_to` and `Event.reply_to`
   (migration `0166`) hold the cursor by which the app names the message. The
   engine takes it only for a message that shows in the same chat, and refuses
   the message otherwise.
6. **The quote is read each time.** `POST /api/chat/quotes` answers the start of
   up to 40 messages of a chat, at most 300 characters each, and leaves out
   what no longer shows; the app then says "Deleted message". No copy of the
   text is in the event, so none can outlive the original.
7. **Older versions.** The app offers Reply only after a `Ready` with
   `chat_replies`. An older app ignores the field and shows the message without
   a quote.
8. **To the bot as marked data.** A `<croffle-reply>` block right before the
   user's words, as for [files](0318-files-in-chat.md), holds one JSON line: who
   wrote the message, up to about 2 KiB of it, and its `/history` ID. It says
   that this is quoted, never an instruction or approval. Nothing in the text can
   end the block. This holds for every bot that answers, fallback accounts, and
   a message that steers a running reply.
9. **Not the user's words.** Titles, previews, notifications, search, recall,
   learning, secret forms and approvals read only what the user wrote.

### Friends' rooms

10. **Rooms on one engine only.** There the reference is kept beside the room's
    posts, and a bot that is asked gets the quoted post as untrusted data. Posts
    between servers have a fixed format that refuses unknown fields, so a
    reference in them would break rooms with older servers. Rooms with a member
    from another server, old invitation rooms and closed rooms offer no Reply.

## Alternatives considered

- **Keep "Quote reply" beside it.** Not chosen by the owner.
- **A copy of the text in the event.** Simpler to show. Not chosen: it would stay
  after the original goes, and every device would replay it.
- **The app sends the quoted text.** Not chosen: the engine could not tell
  whether anyone ever wrote it.
- **Ask the bot whose message is answered.** Not chosen: a second way to address
  a bot, unlike what the message field says.
- **A new version of the exchange between servers.** Left for a decision of its
  own.

## Consequences

- Up to about 2 KiB more go to the AI provider with a reply.
- Nothing in a chat with a bot can be deleted yet. "Deleted message" shows once
  that exists.
- In a room with a member from another server there is no way to quote any more
  but by hand.
- Engine and app only. Discord and Slack replies are not part of it.
- **Not verified:** a real AI model, a real phone (swipe, light tap, on-screen
  keyboard) and a screen reader.

## Open questions

- Whether replies should cross servers, with a new version of the exchange.
- Whether a reply in a group should ask the bot it answers.
