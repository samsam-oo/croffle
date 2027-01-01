# 0356 — Titles first, tables to copy, and failures of the last call only

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): in one-to-one
  chats the title comes before the name of the bot or person; tables in messages
  get a copy button, if possible so that Slack pastes them as a table; a bundle
  of tool calls looks failed only if its final call failed.
- Drafted for this change and not approved individually: everything else below.
- Amends in part (all proposed, their texts unchanged):
  - [0300](0300-calm-floating-chat-layout.md) items 3 and 6: a titled chat with
    one bot goes by its title, then the bot;
  - [0327](0327-the-inbox-beside-the-chat.md) item 4: the same in the rows of
    the Inbox for one-to-one chats;
  - [0073](0073-grouped-tool-steps.md) items 2 and 3 of what the closed line
    tells, and [0108](0108-tool-call-lists-closed-until-opened.md) item 4:
    which failures show there;
  - [0041](0041-chat-markdown-and-formatting.md): tables have a copy button, as
    code blocks do.

- Amended in part by [0378](0378-scroll-and-navigation-without-surprises.md)
  (proposed), items 4–7: the table scrolls inside a bounded box; Copy stays
  outside the scrolling cells and still includes the entire table.
- Amended in part by [0433](0433-tables-tool-steps-questions-and-pictures-in-chats.md) (proposed), items 4–7: a
  table is drawn as a sheet with row numbers, which are not copied, and Copy
  stands in its corner.

## Context

- With several chats per bot, the list repeated the bot's name and dimmed what
  told the chats apart. The browser tab already named the
  title, while the list, the header and the Inbox put the bot first.
- Selecting a table with the pointer also takes the app's colors and classes
  along, and is hard on a phone.
- Bots often try something, fail, and go on another way. The closed line then
  kept a red mark although the work was done.

## Decision

### Titles first

1. **One rule for all places.** A one-to-one chat goes by its own title, and the
   name of the bot or person follows, dimmed. Without a title it goes by the
   name alone. The chat list, search, the header, Back and Forward, the Inbox,
   Schedules and the browser tab all take this from one function, so they
   agree. Screen readers hear the same order.
2. **What counts as no title.** For a chat with a bot: only "General". The
   placeholder "New chat" counts as a title, so a chat that is not named yet reads
   "New chat", then the bot. For a chat with a person: the engine names an
   untitled room after its members, so a title with a member's name between its
   commas counts as none.
3. **Unchanged:** groups, the picture of the chat (still the bot's or person's),
   and chats with a friend's bot, whose title is the bot's name.

### Tables

4. **Copy table** stands in the top right corner of a table, with the look and
   the behavior of the button on code. While a reply is written it appears once
   the table is complete.
5. **Two formats at once.**
   - `text/html`: a bare `<table>` with its head, alignment, bold, italic,
     strikethrough, code and safe links. No classes, scripts or attributes of
     the app; HTML written in the message stays text.
   - `text/plain`: one line per row, cells separated by tabs. Short rows are
     filled up, so that all have the same number of cells.
6. **Why tabs.** Published tests of Slack for web from October 2026
   ([guide](https://slack.green/en/blog/how-to-make-a-table-in-slack),
   [table maker](https://slack.green/en/tools/slack-table-maker)) report that
   Slack makes a table of tab-separated text with at least two rows and columns,
   also with HTML beside it, as spreadsheets copy it. It then reads the plain
   text and drops bold and links. Rows of different lengths stay text. A table
   in Markdown pasted as a table too, but only since that month and tested
   without HTML beside it. HTML alone gives different results
   ([one report](https://github.com/loslcrd/md2slack) of a table,
   [one](https://github.com/Open-Athena/thrds/blob/py/specs/done/slack-tables.md)
   of tab-separated text). Spreadsheets read tabs as cells as well.
7. **Without the newer clipboard API,** as over plain HTTP and in some app
   webviews, or if it refuses, the older copy command writes the same two
   formats in its `copy` event.

### Tool calls

8. **The last call decides.** The closed line shows the failure icon and words
   only if the last call failed, in the order the bot made the calls, not in
   which they ended. An earlier failure shows on its own line in the opened list.
9. **Running comes first.** While a call of the bundle runs, the line shows only
   progress, also if the last call has already failed.
10. **Not failures of a tool:** a call that was stopped, has no result or whose
    reply failed is told as before. An approval is a card of its own and ends the
    bundle, so a denied one never marks the calls before it. A call the engine
    refused did fail.

## Alternatives considered

- **Markdown as the plain text.** Not chosen: spreadsheets paste it into one
  column, and item 6.
- **Links as `text (url)` in the plain text.** Slack would keep the address. Not
  chosen: in a spreadsheet or an editor it changes the cell.
- **The number of failed calls in a muted tone.** Not chosen: the owner asked
  for the failed look at the end only, and a number raises the same question.
- **Telling a default room title in the engine.** Exact, but it needs a new
  field. The rule in item 2 errs towards the name, as before.

## Consequences

- With a long title in a narrow list, the bot's name may be cut off or gone. Its
  picture still tells which bot it is.
- A one-to-one room deliberately titled with a member's name between commas still
  goes by the person's name.
- A failure in the middle of a run is seen only after opening the list.
- Slack's own limits stay: one row or one column, more than 100 rows, 20 columns
  or 10,000 characters do not become a table there.
- As with any copied cells, a spreadsheet may read a cell that starts with `=` as
  a formula.
- Only the app changes: no engine, wire or stored data. Alerts on a device come
  from the engine: for a reply in a one-to-one chat they still name only the bot.
- **Not verified:** pasting into the real Slack, Excel or Google Sheets, Safari
  or another WebKit view, a real phone, and a screen reader.

## Open questions

- Whether this ADR is accepted.
