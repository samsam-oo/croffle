# 0436 — Coding work beside and below the chat

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (direction and confirmed drafts); details drafted
- Amends in part (proposed, text unchanged):
  [0366](0366-background-commands-in-the-app.md) item 10,
  [0367](0367-a-new-browser-view.md) and
  [0401](0401-browser-view-with-a-tab-per-chat.md) item 4 on the row of tabs,
  and [0423](0423-node-coding-workers.md), which had no screens and let only
  the user or the bot's own three answers settle a question.

## Context

The backend of 0423 runs coding sessions on a node, but no client could show
them, approve a command or answer a question. A session can last long, change
30 files and print thousands of lines, and it can belong to several chats.
Background commands had a strip of their own above the message field, and the
window beside the chat had tabs for the browser only.

## Decision

### Owner direction, with drafts confirmed on 2027-01-01

1. **On a phone, one row of chips** above the message field has background
   commands and coding sessions. A chip opens its work as a sheet of half the
   height, which is pulled up to all of it; one session at a time. If a chip
   that needs the user is scrolled out of sight, a yellow shield with the
   number stands at the left end.
2. **On a computer, one row of tabs** in the window beside the chat, which
   scrolls sideways: the screen, browser tabs, sessions and files. A yellow
   number with an arrow leads to a waiting tab out of sight, and "All N" is a
   list with a search.
3. **Approval only in the work**, never in a chip, a tab or the list. The whole
   command stands right above "Approve". Stop takes two presses.
4. **The work shows** its task, its steps, what the bot answered and why,
   questions for the user with the offered options and a field of their own, a
   field for further instructions, its linked chats, and the work of this chat
   or of all.
5. **Long changes and output.** A card has the number of changed files and
   lines, the first 4 files and "Show more". A file opens its first 10 lines in
   place. All of it opens over the full screen on a phone and as a tab on a
   computer. Output is one folded line. A body is read only when opened.
6. What the window and background commands could do before, they still do.

### Drafted for this change, not approved individually

7. **A question may be left to the bot.** `AcpAnswer` takes `delegate:true`
   instead of a text. The bot is woken and told that the user left this one
   question to it, so neither the limit of three answers nor the check for
   protected choices applies to that answer, and it does not count. This never
   holds for an approval.
8. **The engine says that it has this.** `JobsList` carries `"acp":true`. The
   app asks for coding work only after it saw that, because an older engine
   closes the connection over a method it doesn't know. With one, nothing new
   is shown; background commands still have their chips.
9. **Changed files are summed by the engine** over all steps, 100 per page, so
   the card is right although only the latest 40 steps are loaded.
   Edits stand in the card; the timeline only has their number of lines.
10. **Uncut output says how many lines it has.** Output that was cut shows its
    size. A node now keeps the end of long output, where the error stands, not
    its start.
11. **More than 3 tools in a row fold** to one line.
12. **What ended stays as a chip** until it was opened on this device, for at
    most a day. Which were opened is kept in `localStorage`. The apps on
    Apple's systems, Windows and Linux forget that when they end, so a chip can
    come back after a restart until the day is over.
13. **Tabs are the same in every chat; what is in front is kept per chat.** A
    session that waits for the user has a tab whichever chat it is in. Only a
    tab of another chat names its chat.
14. **After a decision on a phone** the next waiting session of the chat
    opens; else the sheet closes. On a computer the tab stays.
15. **Live**: the list and the open session are read again after a change, at
    most once a second, and after a lost connection. Earlier steps that were
    loaded stay. A decision on a request that is no longer the current one is
    refused, and the app shows what is asked now.
16. Text of an agent, file names and output are plain, untrusted text. A
    command never hides a part: other fields of the request stand below it.

## Alternatives considered

- Drafts that were shown and not chosen: the work as a page of its own, a tree
  of files, and a separate strip for background commands.
- The capability in the protobuf `Ready` message: strict older apps refuse
  fields they don't know.
- Summing changed files in the app: it would have to load every step.

## Consequences

- No new table or migration. An older node still works; it keeps the start of
  long output.
- There is no push message or Inbox entry for an approval of a coding session.
  Chips, tabs and the chat list show it while the app is open.
- The node sends only the changed parts of a file, so the app can't say how
  many unchanged lines are between them. It numbers the edits instead.
- Stop is not offered while a session waits for an approval or an answer.
  Denying or answering comes first.
- Not verified with a real Claude Code login, on real phones, in Safari or in
  the native apps.

## Open questions

- Whether an approval that waits should also send a push message.
