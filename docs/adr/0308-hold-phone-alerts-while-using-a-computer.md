# 0308 — Hold phone alerts while using a computer

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29: behave like KakaoTalk. The phone stays quiet
  while the computer is in use, and is alerted after a few minutes without
  input there, 3 by default. Bot pictures in notifications come later and are
  not part of this.
- Drafted, not approved individually: everything else below, including the
  choices 1, 3, 5 and 10, what counts as use and as confirmation, and that
  approvals wait too.
- Supersedes in part [0107](0107-phone-notifications-without-an-account.md):
  in item 6 that other devices do not matter, and in item 10 and the
  alternatives that nothing waits outside memory, only for held alerts.
- Amends in part [0127](0127-notifications-on-mac-iphone-and-web.md) items 3
  and 4 and [0161](0161-android-pairing-and-push.md) item 2: when a phone is
  sent to, and `push_only` for browsers on phones.
- Uses the alert choices of [0172](0172-personal-inbox.md). Read marks
  ([0287](0287-chats-read-on-one-device-are-read-on-all.md)) are unchanged.

## Context

Someone at the computer got every alert twice: there and on the phone. Only
the phone's own focused view kept it quiet.

The engine could not tell whether anybody was at the computer. An open
connection says nothing about it, and neither does a read mark: a chat left
open on a visible page marks itself read with nobody there.

## Decision

1. **Computers report input.** `POST /api/inbox/alerts` takes, with all three
   fields required:

   | Field | Value |
   |---|---|
   | `input_ms_ago` | how long ago this device had real input, 0 to 60000 |
   | `view` | `inbox`, `chat:<ID>` or `room:<ID>` if the input was in the focused page showing it, else `null` |
   | `computer` | `true` only from a computer whose own notifications are on |

   The answer is `{"ok":true}`. A device reports at most about every 15
   seconds and only after new input, but promptly for the first input in a
   view. A phone sends `computer:false`, and only with a view.
2. **In use.** A computer is in use while its last reported input is newer
   than the setting in item 3 and its connection is not gone. When its last
   `/ws` connection closes, it stops counting after 15 seconds. A new
   connection or report clears that. There is no report for quitting.
3. **One setting.** `phone_after` is 1, 3, 5 or 10 minutes, 3 by default. It
   applies to all devices of the workspace, since they belong to one person.
   `GET /api/inbox/alerts` shows it and
   `POST /api/inbox/alerts {"phone_after":5}` changes it.
4. **Phones only.** Alerts wait only for registrations with `push_only`: the
   iPhone and Android apps, and browsers that are not computers, which send
   it with their subscription to `POST /api/notifications/web`. Everything
   else is alerted as before.
5. **Something else must ring.** An alert waits only while another computer
   in use would itself alert for it, by its categories and its choice for the
   chat. A view focused there does not matter for this. If the computer has
   the category off or the chat muted, the phone is alerted at once.
6. **Confirmed means input.** Input on any device, in the chat or in Inbox and
   later than the event, confirms an alert. A confirmed alert is not sent to
   phones. A read mark does not confirm.
7. **Release.** When no computer holds an alert any more, it is sent if it
   still applies. Pairing, registration, choices, focused view, confirmation
   and whether a request still waits are checked again. Replies come as one
   alert per chat, with the newest. Questions, approvals and other Inbox
   alerts stay separate, so that a settled one never hides one that waits.
8. **Holds are in the database** (migration `0136`). They survive a restart
   and take no slot in the engine's queue. Holds older than 24 hours are
   dropped.
9. **Desktop apps see input anywhere.** While the Mac or Windows system had
   keyboard or mouse input within the last 15 seconds, the shell sends the
   event `croffle-input` to the engine's page, about every 15 seconds, also
   while the window is hidden. It says nothing about the app or the keys.
   Input on a locked screen does not count. On a Mac the shell reads the state
   of the hardware, so that input made by programs is not meant to count.

## Alternatives considered

- **Read marks as confirmation.** Not chosen: an open chat would silence the
  phone of someone who has left.
- **An open connection as use.** Not chosen: it stays open on an unattended
  computer. Only its loss counts.
- **Holding in memory.** Not chosen: the queue has 64 places for all devices
  and drops what does not fit, and a restart would lose waits of minutes.
- **Always holding while a computer is in use.** Not chosen: with alerts off
  there, nothing would ring at all.
- **No settle time.** Not chosen: a reload or a short network failure would
  release everything to the phone.
- **Sending approvals at once.** Not chosen, but a drafted choice. The computer
  alerts for them immediately, and the phone follows at most `phone_after`
  minutes after the last input there.
- **One setting per device.** Not chosen: the wait depends on the person, not
  on the phone.

## Consequences

- An alert ignored during steady work at the computer reaches the phone only
  after a break, or not at all after 24 hours.
- A browser sees input only in its own page. With croffle in a background tab
  and work going on in another program, the phone is alerted after
  `phone_after` minutes. The desktop apps don't have this limit. An older one
  counts only input in its own window.
- croffle's own remote control of a computer can look like its user and hold
  phone alerts. Windows counts input made by programs, and on a Mac the node
  posts its input with the hardware state as source.
- A message read on screen without touching anything can still ring on the
  phone once.
- After closing croffle on the computer the phone gets what waited after
  about 15 seconds. After a crash or a lost network it can take longer, until
  the engine notices or the time is up.
- Once released, an alert is retried in memory as before. A restart at that
  moment can lose it.
- The engine learns when a paired computer was last used
  ([security](../security.md#notifications)). The gateway and push services
  learn nothing new except different timing.
- Nothing waits until the engine is updated and the computer has reloaded its
  page.
- Not tried yet on a real Mac or Windows computer, on real phones, or with
  real push services.

## Open questions

- Whether the owner accepts the drafted details, above all that approvals
  wait too.
- Whether 24 hours and the 15 second settle time fit real use.
- Bot pictures in notifications, as later work.
