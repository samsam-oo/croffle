# 0298 — Tab changes the bot of a new chat

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner
- Owner direction in chat, 2026-12-29 (summarized from Korean): in New chat,
  pressing Tab changes the bot.
- Details drafted by an agent, not approved individually: everything else
  below, above all when Tab keeps its usual meaning and how Escape gives it
  back.
- Extends, without changing their texts:
  [0074](0074-flat-chats-folders-and-a-helper-model.md) item 4 and
  [0101](0101-new-chat-keeps-the-bots-of-the-open-group.md) item 1, by
  another way to change "To".
- Unchanged: the recipient list and what starts a chat
  ([0203](0203-new-chat-starts-fresh.md),
  [0208](0208-bots-for-this-chat-only.md)).

## Context

Changing the bot of a new chat takes four steps in a dialog: open "To",
uncheck one bot, check another, and confirm. The message field has the focus
all along, and Tab does little there.

Tab is also how people without a mouse leave a field. A field that keeps it
must offer another way out and say which
([WCAG 2.1.2](https://www.w3.org/WAI/WCAG22/Understanding/no-keyboard-trap.html)).

## Decision

1. **What it does.** In the message field of a private draft to exactly one
   bot, Tab changes "To" to the next of your own bots and Shift+Tab to the
   previous one, around the ends. The order is that of "My bots" in the
   recipient list. Friends and their bots are never chosen this way. A held
   key counts once.
2. **When Tab stays as it is.** With a single bot, several recipients, or
   Ctrl, Alt or Command held; while the message is being sent, or a dialog, a
   menu, suggestions or the formatting tools are open; and in every existing
   chat. An open list of commands still takes Tab to fill one in. While an
   input method composes text, Tab never moves focus: if it finishes the text,
   as with a Korean syllable, the bot then changes once; if the input method
   goes on composing, the key was its own.
3. **What stays.** The text, attached images, caret and focus. The model
   choice belongs to each bot, as when choosing in the recipient list: the
   next bot shows its own, and the earlier one's is there on return.
4. **Address.** It names the new bot in place of the old one, so any number
   of changes is one step for Back. Choosing in the recipient list still adds
   one.
5. **Way out.** Escape in the field gives Tab and Shift+Tab back to moving
   focus until the field is typed in or focused again. Whatever Escape closes
   or cancels comes first and needs a press of its own.
6. **Telling people.** Screen readers hear the new "To", and the field's
   hidden description names both keys. On wide screens "To" has a short
   tooltip. No text is added to the page
   ([0282](0282-less-text-in-the-app.md)).

## Alternatives considered

- **Another key, such as Ctrl or Alt with an arrow.** Not chosen: the owner
  asked for Tab.
- **Tab changes the bot only while the field is empty.** Not chosen: the bot
  is often noticed after writing, and the same key would do two things.
- **`aria-keyshortcuts` on "To".** Not chosen: it would say that Tab presses
  that button, from anywhere.
- **A line under the field.** Not chosen, for
  [0282](0282-less-text-in-the-app.md).

## Consequences

- Leaving the field by keyboard takes Escape first where there are two or
  more bots. In the app only the hidden description says so, and on narrow
  screens nothing visible mentions Tab at all.
- The previous bot of a draft is no longer behind Back after Tab.
- With many bots the recipient list stays quicker.
- No change of the engine or its API.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- How Tab behaves with real input methods, such as Korean on a Mac or on
  Windows. It has not been tried with one.
