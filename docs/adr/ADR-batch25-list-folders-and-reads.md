# ADR-batch25-list — Folders closed on every device, and fewer reads of the chat list

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner requirements: whether a folder is open or closed is synchronized per
  account in real time, and the chat list of the app no longer stutters.
- Drafted: everything else below.

## Context

Which folders were closed lived in page memory. Each reload opened them all,
and no device knew what another one did.

The chat list is read as a whole. Every tool call and every read mark
announced a change of the list (and of 15 other resources), so a
device read it again and again. Each read replaced every chat with an equal
copy, so every row rendered again, also when nothing had changed. A read
that was still under way was dropped and started over.

## Decision

1. `croffle.chat_folders` has a column `closed`, open by default (migration
   `0193`). The chat tree lists it, and the change
   `{"op":"fold","id":n,"closed":bool}` sets it. As with other changes, a
   `chat_tree` event tells the other devices.
2. Only a folder the user closes or opens by its row or the arrow keys is
   kept. It shows at once and goes back when the engine refuses it.
3. A folder opens on one device alone to show a chat just opened in it, or
   while something is dragged into it. So does a bot's `local` action, which
   is for the open app only, and a press without a connection. Once the
   account's own state agrees, later changes from other devices show again.
4. A chat that is open when the app starts does not open the folder around
   it. The closed folder is marked as holding it, as before.
5. The app keeps the objects of chats, folders, bots, nodes and devices that
   read the same as before, and renders nothing when all of them do.
6. While a read is under way, everything that changes meanwhile is read once
   after it. A change made on the device itself still reads at once.
7. Tool calls, read marks and the state of background commands announce only
   what depends on them, never the chat list.

## Alternatives considered

- Keeping closed folders per device in its storage: not what the owner asked.
- A table of its own for closed folders: `chat_folders` is already separate
  for each account, so a column is enough.
- Leaving rows outside the screen out of the page: not needed unless the
  list still stutters after this.

## Consequences

- Closing a folder adds one `chat_tree` event to the log and has each
  connected device read the list once.
- An older engine refuses `fold`. The app sends it only when the tree tells
  `closed`; otherwise folders fold on that device alone, as before.
- Smoothness on real iPhones and Android phones is not measured yet.

## Open questions

- Whether rows outside the screen must be left out for lists of a thousand
  chats and more.
