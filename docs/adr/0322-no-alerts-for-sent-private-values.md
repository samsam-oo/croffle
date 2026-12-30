# 0322 — No alerts for sent private values

- Status: proposed
- Date: 2026-12-29
- Item 2 amended by [0382](0382-security-notifications.md) (proposed):
  Inbox notices and their bell contribution are default-off per workspace.
  Sent values still never alert.
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (in chat): stop the push alert "A bot sent a
  private value".
- Drafted, not approved individually: everything else below, including that
  live notices stop too and that Inbox and its bell stay as they are.
- Amends in part [0238](0238-vault-lock-and-browser-approvals.md) item 6 and
  [0266](0266-typing-vault-values-on-a-nodes-desktop.md) item 6 (both
  proposed): a use is recorded and shown in Inbox, but raises no alert.

## Context

Whenever a bot sent a secure form or typed a saved value on a node's desktop,
every device with **Important activity** on got "A bot sent a private value.
Review Vault activity." With automatic use that came at every sign-in. Nothing
had to be done about it, and it looked like the alerts for requests that wait.

The alert came from the Inbox entry of the use, like those for friends, shared
rooms and failures. A secure form that waits for the user's answer never had an
alert or an Inbox entry: the engine keeps it in memory, and only the open chat
shows it.

## Decision

1. **A sent private value raises no notification on any device**: no Apple
   push, FCM or Web Push, and no live alert or notice in the Mac app, the
   Windows app or an open page. This covers secure forms, automatic or not, and
   desktop typing.
2. **The records stay.** The Inbox entry, its read mark, its part in the count
   on the bell and Vault activity are unchanged.
3. **What needs the user still alerts as before**: questions, approvals,
   failures, mentions, friend requests and shared bot requests or offers.
4. **The engine decides, so an update of the engine is enough.** Its list of
   Inbox items that can alert no longer has these entries, and a client that
   asks for the alert of one gets `400`, as for any other item without one.
5. **Nothing old is sent after the update.** An alert waiting in memory ends
   with the old engine. One withheld for a phone
   ([0308](0308-hold-phone-alerts-while-using-a-computer.md)) is checked
   against the same list before sending and dropped.

## Alternatives considered

- **A category of its own in the notification settings.** Not chosen: the owner
  asked for the alert to stop, not for a choice.
- **Alerting only for automatic use.** Not chosen: automatic use is the most
  frequent, and the user has already allowed it.
- **Dropping the Inbox entry too.** Not chosen: it is the record that is seen
  without opening Settings.

## Consequences

- Somebody who does not open croffle learns of an unexpected use only later,
  from Inbox or Vault activity.
- An alert that was already shown stays in the device's notification history.
- Not tried on real devices.

## Open questions

- Whether the owner accepts the drafted details.
- Whether a secure form that waits for an answer should alert. It never did,
  and this change does not add it.
- Whether the bell should count these entries. When nothing is pending, it
  counts unread Inbox entries ([0218](0218-inbox-bell-count.md)), these
  included.
