# 0141 — Stop in place of Send, and with Escape

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24 (summarized from Korean): Escape should stop a
  running reply, and with nothing entered while one runs, the Send button
  should become the Stop button.
- Drafted, not agreed individually: what counts as entered, no Stop button
  beside a draft, and when Escape does not stop a reply.
- Amends, in part:
  [0037](0037-send-during-a-reply-and-paged-history.md) item 1 (Stop beside
  Send instead of replacing it) and item 5 (Escape as a second way to
  stop). Sending during a reply and what a stop covers stay.
- Builds on: [0059](0059-phone-chat-in-the-visible-screen.md) item 4 (focus
  and keyboard stay where they were) and
  [0064](0064-several-group-members-answering-at-once.md) (one stop for a
  whole batch, "Stop all replies").

## Context

Since [0037](0037-send-during-a-reply-and-paged-history.md) Stop appears
beside Send while a reply runs. With an empty field Send can do nothing, so
the row holds a dead button and shifts when Stop comes and goes. Stopping
also needs the pointer, although the hands are usually on the keyboard.

## Decision

1. **One button (user-directed; details drafted).** The composer has one
   main button at its end. It is Stop while a reply runs in the open chat
   and nothing is entered: no text other than spaces and line breaks, and no
   image attached or being added. Otherwise it is Send, under the same rules
   as before, also when the text cannot be sent. Its place and size do not
   change. While several replies run it is labelled "Stop all replies".
2. **Enter never stops.** Stop does not submit the message form, so Enter in
   an empty field does nothing, as before.
3. **Escape stops (user-directed; limits drafted).** Escape without other
   keys stops the reply running in the open chat, or the whole batch, also
   while a draft is entered; the draft and its images stay. It works from
   the message field, from the messages, and with nothing focused.
4. **Escape keeps its other uses.** It does not stop a reply while an input
   method is composing, or when it closes suggestions, formatting tools, a
   menu, or a dialog, or belongs to another control. Holding the key counts
   once. Nothing happens while the app is offline or a stop is already on
   its way.
5. **Same stop as before.** Both use `POST /api/ai/cancel` for the running
   turn. Queued follow-ups stay queued. No engine, route, event, or storage
   change.

## Alternatives considered

- Stop beside Send at all times, as in 0037: replaced by the user's
  direction.
- Stop in place of Send also with a draft: not chosen; it would take away
  sending during a reply, which the owner asked for in 0037.
- Escape clearing the draft: not chosen; text would be lost by accident.

## Consequences

- With a draft entered there is no Stop button. On a touch screen without a
  keyboard, stopping then means sending or clearing the draft first.
- Someone who presses Escape once more than needed to close something may
  stop a reply. What was written so far stays, as with any stop.

## Open questions

- Whether touch screens need a way to stop a reply while a draft is
  entered.
