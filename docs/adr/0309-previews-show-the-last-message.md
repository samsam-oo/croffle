# 0309 — Previews show the last message

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29: message previews (the chat list, push and so
  on) should show only the last message; now the messages arrive merged
  together.
- Drafted, not approved individually: everything else below, including what
  counts as the last message and what a reply shows that ends with a step or
  with images.
- Amends [0103](0103-compact-mode-for-the-chat-list.md) item 6, only as to
  which text of a reply `last_message` and the app's own line show.
- Clarifies “the final visible reply text” of
  [0130](0130-notification-previews-and-opening-the-chat.md) item 2, also
  used by Inbox ([0172](0172-personal-inbox.md)).

## Context

A bot that works in steps writes one reply, stored as a whole, that the chat
shows as several messages: “Let me check.”, the step, then the answer. The
chat list showed the start of the whole, so “Let me check.” and, where that
was short, the answer run together behind it. A new answer looked like the
old one.

Push, live notices and Inbox already took the last message, with one
mistake: bringing in other members of a group is a step the chat does not
show, yet it split the preview, which then began in the middle of a message.

## Decision

1. **The last message with words.** Every preview of a finished reply shows
   the start of the last message the chat shows of it. A reply splits:
   - at an `ai_boundary` when a step follows before the next boundary or the
     end: a tool call, an approval or question, a sent notice, images, or the
     failure of a call that logged nothing else;
   - at a message sent while the reply was running (`ai_steered`).

   A boundary with no step after it does not split. Neither does bringing in
   members (`/room call`), unless that was refused, which the chat shows.
2. **Nothing after the last step.** A reply that ends with a step or with
   blank text shows its last message with words. Paragraphs of one message
   stay together.
3. **Images.** A reply of images alone shows their caption, or else that there
   are images, as before. With any words, the words are shown, even if images
   came after them.
4. **One rule in the engine.** Push, live notices, Inbox and `last_message`
   in `GET /api/chat/tree` use the same splitting and the same list of
   splitting events. `last_message` keeps its format: one line, at most 120
   characters, Markdown marks included. Its cursor, sender, time and
   `image_count` stay those of the whole reply.
5. **The same in the app.** The chat list reads the replies it holds with the
   rules of the conversation itself, so a line does not change when the app
   takes it from the list instead. Where the app does not hold the start of a
   reply, the list's text wins. A reply still being written shows its current
   last message, as before.
6. **Bounded reading.** The list reads, per chat, only the splitting events
   of the latest reply's turn. For a split reply it then takes only the
   stored part or parts, 16 KiB each, that hold the start of the last
   message.

## Alternatives considered

- **Storing each message as an event of its own.** Not chosen: it would
  change the log, history and search for a matter of display.
- **Removing Markdown in the engine for the list as for push.** Not chosen:
  the app does that for the replies it holds, and doing it twice could treat
  code as marks.
- **Showing images as the last message whenever they come last.** Not chosen
  for now: the words usually say more than “Image”.

## Consequences

- The chat list costs one more small query per load, and a second one only if
  a listed reply is split.
- Alerts already sent are not changed.
- An older engine still lists the start of the whole reply. An older page
  shows that start for the replies it holds.
- No migration and no new event.

## Open questions

- Whether the owner accepts the drafted details, above all words before
  images.
