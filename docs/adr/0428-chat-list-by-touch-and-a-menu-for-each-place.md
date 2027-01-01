# 0428 — The chat list by touch, and a menu for each place

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner
- Owner directions, 2027-01-01 (summarized from Korean), with confirmed drafts:
  - What a bot is doing shows at the lower right of the chat's picture, for tools
    and thinking as for background commands, and no longer beside the preview.
  - The "…" button leaves the chat list of a phone. Holding a chat opens its
    menu, and moving on without lifting the finger drags it. "Fork this chat"
    leaves the list's menu; "Pin" stays.
  - A copy button says itself that it copied. No dialog changes its height.
  - A right click offers what fits the place, each place differently, only with
    actions that exist, and nothing on an empty place.
- Drafted details, not individually owner-approved: the dialog that asks for the
  folder, the fields and places the drafts do not show, what a failed copy does,
  and the times.
- Amends [0355](0355-a-menu-on-every-right-click-and-shortcuts-to-change.md)
  items 1 and 2 (what the menu holds), [0366](0366-background-commands-in-the-app.md)
  (the ring also stands for replies) and, for the chat list,
  [0398](0398-chat-on-a-phone-and-quiet-activity.md).

## Context

The list showed a reply and its tools as an icon after the preview, but
background commands as a ring on the picture. On a phone each row gave 44px to a
"…" button whose menu covered the list. Copying added a line of text that moved
the dialog. A right click on an empty place offered new chats and settings, and
one on a link also everything about the message around it.

## Decision

1. **The ring on the picture** is purple while a bot thinks and blue while it uses
   a tool or commands run in the background; a reply goes first. What waits for
   the user, failed or is done stays at the end of the row. This holds for bot,
   group and friend chats, with a preview and in Compact Mode.
2. **Holding a chat or folder** for 0.4 seconds lifts it over the blurred list
   with its menu beside it, as a message. Moving the finger by 8px closes the menu
   and drags the row. Lifting it leaves the menu open. On touch screens the
   actions button stays for screen readers and shows when a keyboard reaches it;
   the context-menu key and Shift+F10 work as before. With a mouse nothing
   changes.
3. **A chat's menu in the list:** rename, move to folder, pin, hide, archive;
   under a finger the pin comes first. "Move to folder" opens a dialog with all
   folders and the place outside them. A press moves the chat at once. "Open chat"
   and the fork are gone; the menu of the chat's name still forks.
4. **A folder's menu:** new chat, rename, organize, archive. "New chat" and
   "Organize" do what their buttons do, for the whole list.
5. **Right click elsewhere:**

   | Place | Menu |
   | --- | --- |
   | Message | react (where reactions exist), reply, copy, copy link, fork, go back to here |
   | A bot's picture or name | new chat, bot settings |
   | Message field | cut, copy, paste, formatting |
   | Link | open, copy address |
   | Picture | view, save, copy |
   | File of a message | save, copy its name |
   | Code, table | copy |
   | Empty place | none, nor the browser's or the app window's |

   A link, a picture, a file, code or a table has this menu alone, without the
   message's. Under a finger a message keeps all of its actions. Chats with
   friends keep who read and reacted, edit and delete. Editing in a bot's chat is
   in the bar below the message. Selected text can still be copied. The apps do
   not save, as their windows refuse downloads. Shift with a right click still
   opens a browser's own menu.
6. **One copy button** (`CopyButton`, `useCopy` in `web/src/ui`). It shows a check
   and "Copied" for 2 seconds, as wide as the wider of its labels, and keeps its
   name for screen readers. When the browser refuses, a note shows over the page
   for 4 seconds and the text is selected where there is a field. It is used for
   the friend address and link, sign-in and invitation links, the AI sign-in code
   and link, the node commands and link, channel addresses and signing secrets,
   and the connected apps' URL. Code blocks and tables use the same logic with
   their icon.

## Alternatives considered

- Swiping a row to the left for its actions: three buttons did not hold them all.
- A note over the page for every copy: farther from what was pressed.
- Cutting the chat for "Move to folder", to be pasted on a folder: a phone has no
  key to paste with.

## Consequences

- No change in the engine, the protocol or the apps.
- The menu of a message gets its row of emoji, also in bot chats, with the change
  for reactions; until then "React" is an entry where it exists.
- A new chat from a folder's menu starts outside the folder, as the button's does.
- Checked in Chromium with touch emulation. Real phones, VoiceOver, TalkBack and
  the app windows are unverified.

## Open questions

- Whether a new chat from a folder's menu goes into that folder.
