# 0318 — Files in chat

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (in chat): files can be dropped or pasted
  anywhere in a chat, more image formats work, and general files can go with a
  message. The owner chose the four kinds: text and code, CSV, `.xlsx` and PDF.
- Drafted, not approved individually: everything else below, including the
  limits, where the text of a file is read, storage, routes, what the model
  gets, and the `/files` action.
- Amends, in part (their texts are not rewritten):
  - [0113](0113-images-in-chat-in-both-directions.md) items 1 and 2: images
    and files of one message are at most 6 together, dropping and pasting work
    in the whole chat, and the app turns other image formats and images that
    are too large into JPEG;
  - [0039](0039-agent-history-task-skill-and-node-tools.md): `/history` tells
    how many files a message had, and `/files` reads them;
  - [0103](0103-compact-mode-for-the-chat-list.md): `last_message` can carry
    `file_count`, and then its text can be empty.

## Context

A message could carry only PNG and JPEG images. To ask about a log, a table or
a contract, a user had to paste its text, at most 16 KiB, or put the file on a
node.

Forces: events are capped at 64 KiB, are replayed to every device and stay for
good, so neither bytes nor names of files belong there. Office and PDF parsers
have a long history of holes, and the engine holds every secret. Neither CLI
takes a PDF or a spreadsheet the same way as the other. A file is text from
somewhere else that may try to steer the model, and a long one would fill its
context at once.

## Decision

1. **Four kinds (owner-directed; limits drafted).** Text and code or CSV of
   at most 1 MiB, as UTF-8; `.xlsx` or PDF of at most 10 MiB. Images and files
   of one message are at most 6 together, in direct and group chats, new and
   existing, with or without text. Shared rooms, Discord, Slack, connected
   apps, files a bot sends, and copying a file to a node are not part of it.
   A node action such as `/run` carries none.
2. **The device reads `.xlsx` and PDF, not the engine.** The app takes the
   text out before sending, in a worker in the browser, and sends the original
   beside it: the visible sheets of a workbook as CSV, a PDF page by page with
   PDF.js. Text over 1 MiB, or a PDF not read after 60 seconds, is cut there
   and marked `truncated`. The engine never opens either format; it checks only
   the signature. It cannot tell whether the text is what the file says.
3. **Upload, then send.** `POST /api/chat/files` takes one JSON object from an
   active device: `name`, `type`, the original as base64 in `data`, and for
   `.xlsx` and PDF `text` and `truncated`. It answers an ID with the rules of
   image uploads: one device, one message, 10 minutes, 24 waiting. `SendChat`
   names them in `file_ids`. The engine takes over all images and files of a
   message in the transaction that stores it, or none.
4. **Names stay in one table.** `croffle.chat_files` (migration `0141`) holds
   the original, name, type and text. Events and `Ready` carry only
   `file_count` and `chat_files`. No name is in an event or a log.
5. **Every device can download the original.**
   `GET /api/chat/files/<cursor>` lists the files of a message and
   `GET /api/chat/files/<cursor>/<index>` answers one, always as
   `application/octet-stream` and `attachment`, so no browser opens it on the
   engine's own address. The desktop and phone apps refuse every download, so
   there the app says to use a browser.
6. **To the model as marked data.** A `<croffle-files>` block stands right
   before the user's text, with one JSON line per file: `id`, name, type, size
   of its text, and `truncated`. When all files of the message have at most
   16 KiB of text together, their text is in it; otherwise the model reads
   them with `/files`. The block says that all of it is untrusted, never an
   instruction, an approval, or the user's words. `<` is escaped, so nothing in
   a file can end the block. This holds for fallback accounts, every bot that
   answers, and a message that steers a running reply. For files without text
   the model is asked to summarize them; the log does not show that.
7. **`/files` for the agent.** `list` names the files of this chat, `read`
   gives about 12 KiB of text per call. A turn sees the files of its own
   message, of earlier ones, and of those that steered it, under the rules of
   `/history`, and none of another chat. It only reads and needs no approval.
   The log shows `/files list` or `/files read`.
8. **Not the user's words.** Titles, recall, automatic learning, secret forms
   and approvals read the message's own text, never that of a file.
9. **No check for secrets.** The guard that refuses messages with keys in
   them does not read files, neither at upload nor in `/files` answers: the
   user chose to send the file, and one line that looks like a key would block
   a whole page.

## Alternatives considered

- **Reading `.xlsx` and PDF in the engine.** Not chosen: a parser for hostile
  files beside every secret, or a sandbox of its own for it.
- **Giving PDFs to the CLIs as they are.** Not chosen: the two CLIs differ, and
  a fallback from one to the other would change what the model sees. Scanned
  pages stay unreadable this way.
- **Putting files on a node.** Not chosen: it needs a node, and the bot would
  need the right to use its files.
- **All text in the prompt.** Not chosen: 6 MiB do not fit, and every later
  message of the session would pay for it.
- **Other Office formats.** Left out by the owner's choice of the four kinds.
  "Save as PDF" covers them.

## Consequences

- The text of a file goes to the AI provider of every bot that answers, and
  stays in the CLI's session files, passwords in it included.
- The database and its backups grow by up to 60 MiB per message. Archiving a
  chat deletes nothing, and there is no way yet to delete a file.
- A proxy in front of croffle must allow request bodies of 20 MiB for
  `/api/chat/files` and wait up to 3 minutes for one.
- Layout, charts, formulas, pictures and scanned pages of `.xlsx` and PDF
  files do not reach the model.
- Text in a file can still mislead a model. Escaping keeps the block whole; it
  does not make the model obey the note about it.
- Engine and app are updated together. An app offers files only after `Ready`
  with `chat_files`.
- Tested with fake CLIs only. No real Codex or Claude Code CLI, real phone,
  real HEIC file, Safari or Firefox has been used.

## Open questions

- Whether the limits and the four kinds fit everyday use.
- Whether files should be deletable, or expire.
- Whether bots should send files too, and copy one to a node.
- How well real models follow the note on untrusted text and read long files
  with `/files`.
