# 0083 — Names instead of internal IDs in the app

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22: while redesigning Settings → Nodes the
  owner said there is no need to show the ID ("굳이 ID를 알려줄 필요없어"),
  and then that this goes for every feature ("모든 기능에서 다 포함되는
  이야기임").
- Drafted for this change and not approved by the owner: everything else
  below, namely which IDs still appear, the numbers for equal names, the
  words for something without a name, and how mentions are shown.
- Supersedes, in part, only where the app shows an ID:
  - [0042](0042-device-list-details.md) item 11 (a device shown by its
    kind and ID, and the ID in its details);
  - [0047](0047-chat-explorer-and-group-chats.md) item 10 (`@#<id>` put
    into the draft for an ambiguous name);
  - [0056](0056-bots-in-the-settings-sidebar.md) item 1 and
    [0057](0057-archived-chats-in-settings.md) item 1 (bots with the same
    name told apart by their ID);
  - [0071](0071-nodes-in-settings-and-a-floating-screen.md) item 1 (node
    names shown with their ID);
  - [0072](0072-node-names.md) items 1 and 3 ("Node <id>" for a node
    without a name, and the number beside a name).
- Amended in part by:
  [0087](0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)
  (proposed): the chats of item 7 keep their titles but are no longer
  listed in the app.

## Context

The numbers croffle gives its bots, devices, nodes, and other records
appeared in many places: as the name of something unnamed, beside equal
names, in details, and in messages. They mean nothing to the user, who
has names, addresses, and times to go by. The engine, its API, and the
operator commands need them.

## Decision

1. **No internal IDs in the app (owner-directed).** The app does not show
   an ID that croffle made up for its own records: not in text, tooltips,
   errors, or the names read by a screen reader. This holds for every
   feature. The IDs keep identifying things inside the app and in page
   addresses. Drafted along with it: the IDs that Discord, Slack, and
   webhooks give a message, a delivery, or a sender are not shown in chat
   either.
2. **What stands there instead (drafted).** The name, else what is known
   about the thing, such as a node's host name or a device's app and
   system, else plain words such as "Unnamed node" or "another device".
3. **Equal names (drafted).** Where a list has equal names, they are
   numbered in list order, "Helper (1)" and "Helper (2)". The number
   belongs to the list, is stored nowhere, and is no ID. Details such as
   an address or the time of pairing help too.
4. **Mentions (drafted).** The app offers and shows participants by these
   names, and turns a pick into the mention the engine knows only when
   the message is sent. `@#<id>` still works for whoever types it.
5. **What still appears (drafted).** IDs that the user needs or wrote:
   those of other services that Settings asks for (such as a channel, a
   user, or an OAuth client ID), a custom model ID, the text of messages
   and files, and the exact command or arguments of an approval request.
   The words croffle puts around them use names: "on Studio", or "Message
   from bot Helper" without the number the engine stores there.
6. **What does not change.** The API, the wire format, storage, logs, the
   agent's tools, `croffle-engine`, and `croffle-node` keep their IDs.
   The one exception in storage is the title in item 7.
7. **Titles of channel chats (drafted).** The engine titles a new chat
   from Discord or Slack with the connection's name, the kind of
   conversation, and a number, such as "Team · Thread 2", instead of the
   platform's channel, thread, or user ID. The number counts the
   conversations of that connection, whatever their kind; unlike the
   numbers in item 3 it is stored as part of the title. Existing titles
   are not changed: nothing stored tells one croffle made from one the
   user chose. Channel rules, stored conversations, and the agent's
   commands still use the platform's IDs.

## Alternatives considered

- Showing the ID only for equal names, as before: not chosen; the owner
  sees no need for it, and a small number does the same.
- Showing the ID only in the details of a device or node: not chosen, for
  the same reason.
- Hiding IDs in commands and approval requests as well: rejected; the
  user must see exactly what is approved.

## Consequences

- Chats that hold only channel messages are not listed in the app
  ([0087](0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md),
  proposed), so the titles of item 7 are not seen there. An older channel
  chat that stays listed because the user also wrote in it can show a
  platform ID in its title until the user renames it.
- The number behind an equal name can change when the list does, for
  example after one of them is removed or renamed. A name of its own is
  the lasting way to tell two things apart.
- The app no longer tells which number a node or device has for typed
  commands such as `/run@2` or for `croffle-engine revoke` and `grant`.
  `croffle-node pair` prints a node's number, and `croffle-engine devices`
  lists the numbers of all active devices and nodes, without names.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether typed node commands should take a node's name.
- Whether `croffle-engine devices` should print names.
