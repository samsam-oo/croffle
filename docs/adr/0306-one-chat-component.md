# 0306 — One chat component for people and bots

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-29 (summarized from Korean): merge the chat
  between people and the chat with bots into one component, so that chats
  between people can do the same. The details below are drafted by an agent and
  not approved individually.
- Amends in part: [0041](0041-chat-markdown-and-formatting.md) (proposed),
  where its Markdown and its formatting tools apply, and
  [0294](0294-diagrams-in-messages.md) (proposed), whose open question whether
  chats between people should show Markdown this answers.

## Context

Chats between people grew beside the chat with bots. Both had a log that
follows its end, bubbles, a message field and mention suggestions, partly
shared and partly written twice. People's posts were plain text, so a list, a
code block or a diagram showed as raw marks. No ADR decided that:
[0041](0041-chat-markdown-and-formatting.md) covered chats with bots, and
[0294](0294-diagrams-in-messages.md) only noted it. Fixes to one chat had to be
repeated in the other.

A post in a room comes from another person or their bot, also from another
server ([0210](0210-friends-across-engines.md)). It is no more to be trusted
than what an AI writes.

## Decision

1. **One set of parts.** Every kind of chat uses the same log (opening at the
   end, following it, "Jump to latest", going to a linked message), the same
   message row and bubble, the same Quick actions, and the same message field.
   What only one kind has stays with it and plugs in: history pages, tool
   calls, approvals, questions of the AI, images, commands and models with
   bots; addressing, "Ask through", private briefs and offers in rooms.
2. **What people's posts show.** Posts, questions, bots' answers and the quote
   of a question show Markdown, links and `mermaid` diagrams as messages with
   bots do.
3. **Safety.** The same rules as for any message. HTML and Markdown images
   stay text, links pass the policy of
   [0293](0293-links-that-open-from-the-app.md), diagrams are isolated
   pictures ([0294](0294-diagrams-in-messages.md)), and hidden characters are
   spelled out.
4. **What stays exact.** The review of a private brief, a private request to a
   bot's owner, and the list of questions a bot asked for you show their text
   character by character. Someone decides there about those very words.
5. **Quick actions in rooms.** "Copy message", "Quote reply", and on touch
   "Select text". A quote goes after the draft's mentions, so that it never
   changes whom the message asks. Posts have no address, so there is no "Copy
   message link".
6. **Writing in rooms.** The formatting tools and their shortcuts, the same
   rules for Enter and input methods, and a draft per room, kept while the page
   is open. A message that failed comes back to its room, also when that is no
   longer open. If a mentioned bot leaves meanwhile, its mention names no one
   and the message cannot be sent until that is fixed. Private briefs are never
   kept.
7. **No change on the wire.** The text is sent and stored as typed, within the
   same 4,096 bytes. The engine already allows line breaks and tabs. An older
   app shows the marks as plain text.

## Alternatives considered

- **One component with a switch for each difference.** Not chosen: rooms and
  bot chats differ in what they are, not only in what they show, and each new
  case would add a switch to both.
- **Only show Markdown in rooms and keep the rest apart.** Not chosen: the two
  copies would drift apart again, against the owner's direction.
- **Turn room posts into events of the bot chat's log.** Not chosen: rooms are
  snapshots of their own, partly from other servers, and must not enter a
  workspace's event log ([0159](0159-independent-accounts.md)).

## Consequences

- A change to the log, a message or the field reaches both kinds of chat, and
  must be checked in both.
- Short threads between people now stand at the bottom, by the message field,
  as with bots. Sending also moves softly on wide screens.
- Someone who writes `*` or `#` in a post without meaning Markdown sees it
  formatted, as already in chats with bots.
- **Not included**, as each needs work on the engine and on what servers
  exchange: images in rooms, answers that stream in, approvals, the model of a
  room's bots, times of posts and links to a post.
- Checked in headless Chromium with made-up rooms at 1280 and 390 px, light and
  dark. **Not verified:** real phones, input methods on real devices in rooms,
  a screen reader, and rooms with another real server.

## Open questions

- Whether the project owner accepts the drafted details.
- Whether bots that answer in rooms should be told that Markdown and diagrams
  show there. Their instructions do not mention it.
