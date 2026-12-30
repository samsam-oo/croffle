# 0363 — When messages were sent

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): messages show
  their time. Of two pictures the owner chose the one with small times that are
  always there: once under the last of a person's messages in a row, the date in
  the middle when the day changes, the exact time under the pointer, and
  "Sending" or "Not sent · Send again" in their place.
- Drafted for this change and not approved individually: everything else below.
- Amends in part [0052](0052-date-dividers-and-event-times.md) (proposed, its
  text unchanged) items 1 and 6: the time beside a message is no longer its
  arrival on this device, replayed messages show it too, and today's divider
  says "Today".

## Context

Since 0052 the engine records when each event is appended. The app used that only
for the dates and showed the time of day only of what came in while the page was
open. After a reload no message had a time.

Posts in friends' rooms had no time at all, because the format between servers has
none.

## Decision

1. **The engine's time, everywhere.** A message shows when the engine stored it,
   on every device and after a reload. A bot's message shows when its words were
   complete, and nothing while it is written. Tool calls after the last message
   of a row do not take its time away. A message on its way shows the time
   it was sent at, and after a second "Sending".
2. **In the reader's language and time zone,** through the formats of
   [0350](0350-app-languages.md). The exact time has date, weekday and seconds.
3. **Unknown stays blank.** Messages from before event times, imports without a
   time and older posts in rooms show none, and nothing is guessed.
4. **Not sent.** "Send again" stands beside it. Editing it in the message field and
   discarding it are in the message's bar and menu.
5. **Touch.** The menu of a long press has the exact time at its top.
6. **Friends' rooms.** The engine keeps the time of each new post beside the room
   (migration `0166`), not in what servers exchange. A post from another server
   shows when it arrived here. History copied from
   another server has none; someone who joins on the same server sees the times.

## Alternatives considered

- **Times only under the pointer, or by pulling the chat.** The owner's other
  picture; not chosen. The pull would also collide with
  [replying](0362-reply-to-a-message.md).
- **The time a reply began.** Not chosen: with long work before the first word it
  would tell when the question was asked.
- **Times from other servers.** Not chosen: a change of the exchange, and a time
  someone else sets.

## Consequences

- Each run of messages is one small line taller.
- A reply that goes past midnight stands under the day it began, with a time of
  the next one; the exact time tells.
- After another server was out of reach, its posts show when they came in, not
  when they were written.
- Needs a new engine image, which holds the app.
- The bar with buttons of a message that is not the last in a row covers part of
  the next one while the pointer is on it.
- **Not verified:** a real phone and a screen reader.

## Open questions

- Whether this ADR is accepted.
