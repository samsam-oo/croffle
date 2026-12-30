# 0360 — Hidden chats

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): make hidden
  conversations possible, for example those over MCP or between bots, which
  needn't be seen.
- Drafted for this change and not approved individually: everything else below,
  above all that failures between bots reach the Inbox (item 6), that schedules
  don't bring a hidden chat back (item 9) and that the default is off (item 11).
- Amends in part (all proposed, their texts unchanged):
  - [0045](0045-check-back-reminders-and-work-between-bots.md): bot work can run
    in a chat of its own instead of the target's primary one;
  - [0098](0098-connected-apps-chat-with-the-bot.md): the chat of a connected
    app can start out of the list;
  - [0127](0127-notifications-on-mac-iphone-and-web.md) and
    [0172](0172-personal-inbox.md): replies of hidden chats are in neither;
  - [0278](0278-notices-between-chats.md): a hidden chat gets no notices;
  - [0317](0317-search-message-contents.md): hidden chats are searched.
- Unchanged: [archiving](0057-archived-chats-in-settings.md), and that a schedule
  brings an archived chat back ([0295](0295-schedules-bring-archived-chats-back.md)).

## Context

Chats that apps and bots hold with a bot stand among the user's own. Each reply
there counts as unread, and each reply to an app alerts like one to the user.
Work between bots even runs in the target's primary chat, in the middle of what
the user says to that bot. Archiving doesn't help: an archived chat can't be
opened or searched, still alerts, and stands for something that is over.

## Decision

### What hiding does

1. **A hidden chat goes on out of sight.** It is in no part of the chat list and
   in no unread count or app badge, its replies are neither in the Inbox nor
   alerted (but see item 6), whatever is set for that chat, and Organize leaves it alone. It works,
   learns and is recalled like any other chat.
2. **It is no secret.** Settings → Hidden chats, beside Archived chats, lists
   every one. Search finds its title and messages. It opens from there like any
   chat, also by its address, without being shown first. The chat tree names it
   to every device, and `/manage` to every bot that may use it. Its
   [background commands](0366-background-commands-in-the-app.md) show and stop in
   the chat as anywhere, and Settings → Hidden chats says how many run, since no
   row or folder of the list does.
3. **Private chats only**, direct and group, the primary one too. Folders and
   shared rooms can't be hidden.
4. **Hidden or archived, never both.** Hiding an archived chat takes it out of the
   archive, and archiving a hidden one ends its hiding.

   | | Hidden | Archived |
   |---|---|---|
   | Meant for | what goes on without you | what is over |
   | Opens, is searched | yes | only once restored |
   | Alerts for replies | only for a reminder | yes |
   | A schedule runs in it | stays hidden | comes back |
   | You write in it | comes back | not possible in the app |

5. **Pin, folder, title and place stay** and count again once it is shown. A
   hidden chat in a folder that is then archived stays hidden, open and
   searchable. Shown again, it leaves the archived folder for the top level, or
   it would go from one hidden place to another.

### What still reaches the user

6. **Approvals, questions and failures**, in the Inbox and as alerts, as in any
   chat and under the same settings of the device. In a hidden chat this includes
   failed work of another bot. Elsewhere such a failure is only seen in its chat
   or in the report on it, but nobody looks into a hidden chat, and nothing
   reports a failed `send`. A later reply of that bot in the chat clears it.
   **Reminders** too: the reply to a due reminder is in the Inbox and alerts, for
   being told is all a reminder is for, and one that comes silently is lost. A
   reminder that a bot sets to check on its own work is told as well, since the
   engine can't tell the two apart. The alert needs the device's choice for
   scheduled replies, off by default as anywhere; the Inbox has it in any case.
   The reply to a scheduled prompt is in neither.

### Coming back

7. **The user's own message shows the chat again**, whoever hid it, for a reply is
   then expected. Messages of an app or a bot don't, nor does answering an
   approval or a question.
8. **Afterwards only the user decides.** No later request of an app or a bot
   hides a chat that the user showed.
9. **Schedules leave it hidden**, reminders included. Archiving puts a chat away, and a schedule shows
   it isn't over. Hiding says that the chat may go on unseen. The Schedules page
   still lists its schedules and runs. A chat opened for one run is hidden like
   its home chat.

### Starting hidden

10. **Whoever starts the chat may choose.** `ask` for connected apps takes
    `hidden`, which counts only for the message that starts the connection's
    chat. `/bots send` and `delegate` take `hidden` for the whole request. The
    work then runs in one direct chat of the target for each bot that asks,
    titled "Bot ·" and that bot's name, not in the primary chat. One chat for
    each two bots rather than one for each request: chats are never deleted and a
    workspace lists 4096. The approval card names it.
11. **The default is the user's**: "Hide chats of apps and bots", in Settings →
    Hidden chats, for the account. It is **off**. Then nothing is out of sight
    unless someone asked for it, an upgrade changes nothing, and who never opens
    this page never wonders where a bot worked. Without a choice of the bot, work
    that a hidden chat hands on is hidden too. No `/manage` operation changes the
    default: only the user decides it, on a paired device.
12. **By hand**, Hide in the menu of a chat's row and of its heading, and in a
    group's details, and Show there and in Settings. A bot that may use `/manage`
    can do the same with one chat, as with archiving, when the user asks.

### Engine

13. Migration `0162` adds `hidden` and `peer_bot` to the chats, with a check for
    item 4 and one chat for each two bots. `GET /api/chat/tree` has
    `chats[].hidden`, and `POST` takes `{"op":"hide","id","hidden"}`. `GET` and
    `POST /api/chat/hidden` read and set `{"by_default"}`, stored as the setting
    `chats.hidden`. The usual `chat_tree` and `settings_changed` events tell every
    device. What the routes do is apart from HTTP (`engine/src/chat/hidden.rs`).
14. **Notices** don't go to a hidden chat, where nobody would see what came of
    them; one still unread when the chat is hidden is dropped, as when archiving.
    A hidden chat can send them.

## Alternatives considered

- **Archive with alerts off.** One idea less. Not chosen: an archived chat can't
  be opened or searched, and schedules bring it back.
- **Mute.** Only ends alerts. The chat would still be in the list and counted.
- **Hide only what the user reads.** Hiding the primary chat of a bot for its
  work with others would take the user's own conversation along.
- **A new hidden chat for each request.** Clean, but uses up the places, and the
  target would know nothing of earlier work.
- **On by default for bots and apps.** Closer to the wish at first sight. Not
  chosen, see item 11.
- **Answering a card shows the chat.** Then each approval would undo the hiding.

## Consequences

- Work between bots leaves the primary chat only when hidden. A bot keeps what it
  learned there, but not the conversation, so the first hidden request starts
  without earlier ones.
- An alert or Inbox entry of a hidden chat opens a chat that is not in the list.
- With "Always" set for a chat, hiding it still ends its reply alerts. The choice
  counts again once it is shown.
- Unread replies count at once when a chat is shown again.
- An older app doesn't know the mark: it lists hidden chats, with their unread
  counts. Alerts stay out there too, since the engine decides them.
- Hidden chats count toward the limit of 4096.

## Open questions

- Whether this ADR is accepted.
- Whether a list of only bots' and apps' chats would serve better than hiding.
- Whether shared rooms should be hidden too.
