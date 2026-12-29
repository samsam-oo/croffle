# 0327 — The Inbox beside the chat

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction, 2026-12-30 (summarized from Korean): from rendered variants
  of the Inbox the owner picked the one where, on wide screens, the Inbox takes
  the chat list's place in the rail and the real chat opens beside it, like
  Slack's Activity.
- Drafted for this change and not approved individually: everything else below,
  above all approving and denying from the list, the new fields of the feed,
  what a reload and leaving the Inbox do, and the exact tones and sizes.
- Supersedes in part [0172](0172-personal-inbox.md) (proposed, its text
  unchanged) item 1: "questions to be answered in place, not approvals".
- Amends in part (all proposed, their texts unchanged):
  - [0172](0172-personal-inbox.md) items 1, 3 and 5: how a row looks, what the
    feed holds, and which view keeps alerts quiet;
  - [0184](0184-inbox-ideas-and-chat-blockers.md): the look of the Ideas row.
    Its place, rules and dialog stay;
  - [0202](0202-mobile-tabs-and-new-chat.md) item 3: **Unread only** is an icon
    button;
  - [0204](0204-mobile-conversation-details.md) item 2: a reload keeps the way
    back to the Inbox;
  - [0218](0218-inbox-bell-count.md): on wide screens the bell also closes the
    Inbox. What it counts stays;
  - [0043](0043-resizable-workspace-panes.md): the least width of the rail while
    the Inbox is in it;
  - [0300](0300-calm-floating-chat-layout.md) item 1: what the rail holds.

## Context

On wide screens the Inbox was a column in the chat pane, beside the chat list.
Opening an item replaced the Inbox by the chat, so going through several items
meant going back each time. The rows named the kind of an item first and who
wrote it second, in one title such as "Launch plan · Maple". The app could
neither show the bot's picture nor say how many messages were unread.

An approval said only "Review the approval request.", as the feed had no more.
Deciding always meant opening the chat.

## Decision

"Wide" means from 64rem up.

1. **In the rail.** On wide screens the Inbox stands in the chat list's place,
   at least 22rem wide. A rail the user made wider keeps its width, and the
   divider changes the same saved width. The pane beside it shows the item's
   real chat with its message field. Until an item is chosen it says so. The
   list, its filter and its place stay while items are chosen, and the open item
   is marked. With **Unread only** on, that item stays listed although it is
   read now. In the chat, the item's message is a tone apart for a moment, not
   ringed as after a copied link.
2. **Back to the chats.** The arrow beside the heading, the bell again and the
   shortcut to search chats return to the chat list, which kept its place and
   open folders. The chat of the open item stays open. From the Inbox alone the
   chat from before opens again.
3. **Where this is kept.** The address stays `/chats/inbox` for the Inbox and
   the chat's own for an item. The browser's history entry also remembers that
   the chat was opened from the Inbox. Back, Forward and a reload therefore show
   the same two panes, a window that gets narrow shows the chat with **Back to
   Inbox**, and one that gets wide shows both. What opens within the chat, such
   as its screen, keeps the Inbox. Another chat, Friends or a new chat brings
   the chat list back. A copied link names only the chat and opens beside the
   chat list.
4. **Rows.** A bot's or person's picture, with a small mark for what is not a
   plain reply. Then who wrote, the chat or room in a muted tone, the time, and
   up to two lines of text. A bot's chat still called "General" is not named, as
   in the chat list. A dot means one unread message, a number several. Wide
   screens and phones have the same rows. Phones keep their flow.
5. **Answers in the list.** What needs attention stands on raised cards with its
   answers: the options of a simple question, Approve and Deny, **Mark
   resolved**, Accept and Decline. While an item's chat is open beside the list,
   the answers that chat offers too are left out of its row.
6. **Approvals.** Approve and Deny appear only below the complete text of the
   action, with hidden characters shown and where it would run. A long one
   scrolls in its box, 8rem high, so that the items after it stay in sight.
   They send the same decision as the card in the chat, and
   the first decision of any device wins. Where the feed gives no action, the
   item only opens its chat. So does a change of croffle itself (`/manage`): its
   card loads the exact request and may ask for a token or a sign-in.
7. **New fields of `GET /api/inbox`.** Nothing that was there changes.
   - `sender`: null, or `kind` (`bot` or `person`), `id` and `name`. Only the
     account's own bots have an ID, and people their account ID unless the
     engine withholds it. Null for vault items and approvals of hidden channel
     chats.
   - `chat`: the title of the chat or room alone, or null.
   - `unread`: how many of the group's `count` are unread, 0 exactly when the
     item is read.
   - `action`: the complete text of a pending approval in a visible chat. Null
     when the secret guard refuses it, when it is longer than 2000 characters,
     or for a channel's chat. It is never shortened, and no alert or log has it.
8. **Older engines.** An app newer than its engine reads the missing fields as
   unknown: a row goes by its title, shows a dot, and an approval opens its
   chat.
9. **Alerts and read marks.** While the Inbox shows, also beside a chat, the
   device stays quiet for everything and the list is checked every 3 seconds.
   Only the chat that is open beside it counts as read.

## Alternatives considered

- **A split view inside the chat pane,** with the chat list still in the rail.
  Rendered. The owner chose the rail.
- **One feed with longer texts,** answered without opening the chat. Rendered,
  not chosen.
- **An address of its own for "this chat, opened from the Inbox".** A copied
  link would then open someone's Inbox instead of the chat.
- **Keeping the mode in the page only.** Back and a reload would show the chat
  list beside a chat that was opened from the Inbox.
- **Reading the command from the app's own log.** It holds only what this page
  loaded, so whether an approval could be decided would have depended on chance.

## Consequences

- An approval can be given without the conversation around it. Its action is
  complete, but why the bot wants it is only in the chat.
- Up to 2000 characters of each pending action travel with every fresh feed to
  the account's own devices, which can already read them in the chat. See
  [security.md](../security.md#personal-inbox).
- On wide screens the chat list and the Inbox no longer show side by side.
- No migration, and no change of the event stream.
- Checked in headless Chromium with sample data, at 1440×900 and 390×844 in
  light and dark. **Not verified:** a run against a real engine with this app,
  Safari or another WebKit view, a real phone, and a screen reader.

## Open questions

- Whether the drafted details are accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
