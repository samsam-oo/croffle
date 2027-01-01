# 0444 — Choose chats with `#` in messages and question cards

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (items 28 and 28b: `#` suggests the chats there are,
  the same popup for `@` and `#` in forms, no new look); details drafted here
- Client side of [0418](0418-explicit-chat-mentions-and-form-references.md),
  which defines the stored text and who may read what.

## Context

0418 stores `#[42:Title]`. Nobody should see or write that, and the same words
typed by someone who chose nothing must stay words, also in a friend's chat.

## Decision

- **Offer.** `#` lists the other chats by title, the latest first, at most 30,
  in the list `@` uses. Left out are this chat, hidden and archived ones, those
  of connected apps and a bot's unused first chat. Titles match anywhere, also
  while a Korean syllable is being written. `# ` and `##` stay headings; a `#`
  after a letter, a digit, `/`, `&` or `@`, and in a command, offers nothing.
- **Draft.** A field shows `#Title`, highlighted like `@Name`; a second chat of
  the same title is `#Title (2)`. It means that chat because it was chosen on
  this page, which remembers it until the page or the account goes. Only then
  is it sent with its ID. An `@` in a title addresses nobody.
- **Where.** Messages to bots, groups and friends, the first message of a new
  chat, the quick window, and editing a message or a post. In question cards
  and the Inbox's inline answer: text, long text, place and "Something else".
  There `@` names bots too. Enter takes a suggestion and never sends a card.
  Cards of a group offer `@` alone, as its bot could not read a chat.
- **Shown.** A message shows `#Title` as it was chosen, highlighted, as a link
  that opens the chat. It is no link where the user has no such chat, and never
  in what a friend, or a bot among friends, wrote: their IDs are not ours.
  Previews, quotes, copies and search results show `#Title` as well.

## Alternatives considered

- The stored form in the field: it shows an ID and is easy to break.
- Every `#Title` typed by hand as a mention: a hashtag to friends could then
  send the ID of a private chat of that title.
- Remembering choices across reloads: unsent drafts do not outlive the page
  either.

## Consequences

To friends the message itself has the title and the number of the chat, so a
title is as public as the rest of the message. The length of an answer counts
what is sent. Push notifications are written by the engine and still show the
stored form.

Not offered where no bot resolves it: a private brief, which is reviewed
character by character, schedules, instructions, skills and personality.

## Open questions

- Whether the engine should write titles in push notifications.
