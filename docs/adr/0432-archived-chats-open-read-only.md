# 0432 — Archived chats open read only

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner
- Owner direction, 2027-01-01, with a confirmed draft (summarized from Korean):
  an archived chat opens in the place of any other chat, drawn with the same
  parts, and is only read there. One large button in place of the message field
  brings it back, after which it goes on as before. Scrolling, copying and
  opening files and pictures work; sending, answering, reacting, taking back and
  approving do not.
- Drafted for this change, not approved individually: what an archived chat
  hides besides, how a link opens it, chats with friends, and items 4 to 6.
- Amends in part (proposed, text unchanged):
  [0057](0057-archived-chats-in-settings.md) — an archived chat no longer has to
  be restored before its conversation can be seen, and its link opens it. The same
  rule where it is repeated: [0074](0074-flat-chats-folders-and-a-helper-model.md),
  [0251](0251-archive-imported-chats.md) item 3 and
  [0384](0384-settings-as-a-wide-screen.md) item 6.

## Context

[0057](0057-archived-chats-in-settings.md) hid the conversation of an archived
chat until it was restored. To look something up, a person had to bring the chat
back, read it, and archive it again.

## Decision

1. **Opening.** A chat in Settings → Archived chats opens when pressed, at the
   matching message if it was found by one. On a wide screen its details show
   while the pointer or the keyboard is on it. Folders keep their details page.
   On a phone the chat slides in like any chat.
2. **Read only.** In place of the message field is **Restore chat**, and below it
   when the chat was archived. Replies, reactions, editing, taking back, forks,
   sending a failed message again, secrets, and the answers to questions and
   approvals are off; the cards still show. Model choice and notifications are
   hidden. In a folder the button says **Restore folder** and names the folder
   that comes back.
3. **States.** While the engine is asked, the button says so and the chat stays
   read only, although the list shows it already. If that fails, the chat stays
   open with **Try again**. Without a connection the button is off.
4. **Back** returns to the archive with its search, filters, page and the chat
   last opened.
5. **Links** to an archived chat or its messages open it read only. It is never
   opened as a stand-in for another chat, and a chat archived while it is open
   is still left. A bot may open one with approval, but not write a draft or
   choose a model in it.
6. **Chats with friends** work the same way. Archived, they hide what waits for
   a decision until they are back.

This is a rule of the web client. The engine answered the history, pictures and
files of an archived chat before and does so unchanged.

## Alternatives considered

- A strip of the message field's height with a small button: shown in the draft;
  the owner chose the large button.
- Keeping Settings open under the chat on a phone, so that the list shows
  through while it is pulled back: not chosen, since every pane would have to
  know of it. An empty page shows through instead.

## Consequences

- The field is higher than the button, so the messages move up a little once the
  chat is back.
- The date comes from `POST /api/chat/archived`, one page of 100 chats. It is
  left out for archived folders, old chats without a date and chats beyond that.
- No change of the engine, its API or the database.

## Open questions

- Whether a folder in the archive should open to the list of its chats.
