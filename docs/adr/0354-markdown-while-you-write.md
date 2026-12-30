# 0354 — Markdown while you write

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): the message
  field should look like Markdown too, with bullets and the like.
- Drafted for this change and not approved individually: everything else
  below, above all what the keys do in a list.
- Amends in part [0298](0298-tab-changes-the-bot-of-a-new-chat.md) (proposed),
  whose text is unchanged: in a list, Tab moves the item instead of changing
  the bot.
- Unchanged: a message is sent and kept as the Markdown that was typed, Enter
  sends, and Shift+Enter breaks the line.

## Context

Messages show Markdown, but the field showed its source, so a list or an open
`**` could only be checked by sending it. The field must stay reliable above
all for Korean and other input methods, whose half-written syllables break
easily in fields that rewrite what they show.

## Decision

1. **The field stays a plain `textarea`.** Text, caret, selection, undo, input
   methods, spelling and screen readers are the browser's own. A layer over it,
   hidden from assistive technology and from presses, draws the same characters
   at the same places, and the field's own ink is transparent meanwhile.
2. **Nothing moves a character.** `-`, `*` and `+` show as a bullet, `[ ]` as a
   checkbox and `>` as a bar, over the width of the mark. Bold is thicker, not
   wider. Headings and code keep the size and font. The other marks stay, in
   gray.
3. **It reads as the message will.** The same parser and rules as for messages,
   so what is no Markdown there doesn't look like it here. One exception: `- `
   under a line of text shows as an item about to be written, though CommonMark
   makes that line a heading.
4. **Where it is not sure, the field shows its own text:** without Markdown, if
   the layer needs another number of lines than the field, with forced
   colors, over 8,000 characters, and in a node command, which is sent as text.
5. **A line break in a list or quote starts the next item**, with the next
   number or an open checkbox. In an empty item it moves a nested one out, and
   ends any other with an empty line, so the next text is not still part of
   the item. Code, commands and numbers over three digits (`2026. 12. 30.`)
   get a plain break.
6. **Tab moves an item under the one before it, and Shift+Tab back out.** On a
   list's first item, Shift+Tab on its top level, and everywhere else, Tab does
   what it did. Escape and then Tab always leaves the field.
7. These changes and the formatting tools are single steps of the browser's
   undo. The tools used to clear it.

It applies wherever the message field is used: private and group chats, new
chats, chats with friends, rooms, and private briefs.

## Alternatives considered

- **An editable page element (`contenteditable`) or an editor library.** Not
  chosen: every change of its content while a syllable is composed risks
  breaking it, undo has to be rebuilt, and a library is large.
- **Hiding the marks, larger headings, a code font.** Not chosen: characters
  would no longer be where the caret is.
- **A preview above the field.** Not chosen: it takes room on a phone and is
  not what was asked for.

## Consequences

- Wrapped lines of an item start at the edge, not under its text.
- On touch keyboards Enter still sends, so a list goes on only where a
  keyboard can break a line.
- Following numbers are not changed when an item is put between them. The
  message counts on from the first number anyway.
- Korean composition was tried in Chromium with its input method interface,
  and the place of every character compared with the field's own in Chromium,
  WebKit and Firefox on Linux. Not verified with a real input method, on a
  Mac, Windows PC, iPhone or Android device, or with a screen reader.

## Open questions

- Whether this ADR is accepted.
