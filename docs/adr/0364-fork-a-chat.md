# 0364 — Fork a chat

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): a chat can be
  forked. The owner approved a picture of it: "Fork from here" on a message
  copies up to that message, "Fork this chat" in the menu under the chat's name
  copies all of it. The new chat shows the copy dimmed and a divider "Forked
  from …" that leads back; the original message says how many forks it has. In
  the list a fork stands right below its original, indented. Pressing a chat's
  name opens a menu, with the profile in its first line.
- Drafted for this change and not approved individually: everything else below.
- Amends in part (proposed, their texts unchanged):
  [0047](0047-chat-explorer-and-group-chats.md) and
  [0074](0074-flat-chats-folders-and-a-helper-model.md), how a chat comes to be
  and where it stands in the list;
  [0003](0003-transport-and-wire-format.md), the copied events of a fork are in
  no replay and no live stream.

## Context

To try another direction, the user had to start over in a new chat or go on in
the same one and lose the first direction.

## Decision

1. **A copy, not a link.** The events up to the chosen message are written again
   into the new chat, with their times and tool steps. Whatever names another
   event names its copy. Nothing that later happens to one chat changes the
   other. Left out are the streamed pieces of finished replies, replies and
   background commands that still run, and approvals nobody decided.
2. **A reply is copied whole,** whichever part of it was chosen. The message
   order counts, not the order of the log: what waited behind the chosen message
   is not copied.
3. **Copies are no news.** Each has an `origin` (migration `0167`). They notify
   nobody, count as read, are not learned from again, are not recalled into other
   chats and add no usage. Message search finds them, in the chat they are in.
4. **Devices read them as history** (`POST /api/chat/history`) and never as live
   events, so that a long fork does not flood every connected device.
5. **Pictures and files are shared** with the original event, not stored twice.
6. **What the new chat takes along:** its bots, notes, title and folder. It is not
   pinned. The models are settings of the bots and so the same. Schedules,
   background commands and work of other bots stay with the original. A fork of a
   bot's first chat is named by its first message. The fork of a hidden chat
   ([0360](0360-hidden-chats.md)) is in the list, as the user made it.
7. **The bot starts a new provider session** with the copied conversation, the way
   it does after a lost session
   ([0191](0191-context-compaction-in-direct-chats.md)). It never resumes the
   original's.
8. **Where it is not offered:** chats of a connected app, channel conversations
   and friends' rooms. Group chats with bots have it.
9. **In the list** a fork stands under its original while both are in the same
   section, else at a place of its own with the fork icon. One level of
   indentation, also for a fork of a fork.

## Alternatives considered

- **Newest first with only an icon.** The owner's other picture; not chosen.
- **A chat that points to its original** and reads the first part from there.
  Nothing to copy, but every read would span two chats, and taking messages back
  or deleting a bot in one would change the other.
- **Import events.** Exist already, but have no tool steps or replies to them.
- **The CLIs' own fork.** Claude Code 2.1.358 has `--fork-session`, already used
  for `/compact`. It forks a session only at its end, and only for the account
  that has it; no way to a chosen message was verified for either CLI. Not chosen:
  two ways to start, one of them for one CLI and one case. It would keep the
  prompt cache and the results of tools, so it is worth another look.

## Consequences

- The first turn in a fork writes the prompt cache anew and knows of the copied
  part only what a new session gets: up to about 48 KiB of messages, newest first,
  and the last local summary. The rest it can read with `/history`.
- An account that never answered in the original starts without the copied
  messages, as it does in any chat today.
- A fork of a very long chat holds the log for as long as it copies.
- Forks count toward the limit of 4096 chats.
- Needs a new engine image, which holds the app.
- **Not verified:** a real AI model, a real phone and a screen reader.

## Open questions

- Whether a fork should get a title of its own by itself.
- Whether friends' rooms should have it.
