# 0087 — Typing shown in Discord and Slack, and channel messages kept out of the app

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean):
  - while a bot works on an answer, both Slack and Discord must show that
    it is typing; it did not appear;
  - messages handled through a channel must not be visible in the web app.
- Drafted for this change and not approved by the owner: everything else
  below, namely turning the setting on once for existing connections, how
  Slack shows it, the texts and times, what counts as a channel message,
  and how the app's lists are filtered.
- Supersedes, in part:
  - [0076](0076-channel-connections-owned-by-one-bot.md) item 4 (typing
    as an option that is off, and only on Discord); items 3, 5, 9, and
    10 only where a message, an answer, a failure, or a webhook's result
    is shown in a chat of the app; and item 5 where the app's chats count
    toward the limit of 4096 for new channel conversations. What is stored,
    and what a run may read, stands;
  - [0019](0019-m5-channels-hosted-push-and-telemetry.md) item 3, only
    "the app shows it as untrusted external text".
- Amends, in part:
  - [0074](0074-flat-chats-folders-and-a-helper-model.md) item 1: a
    channel message no longer brings a bot's unused "General" chat into
    the list;
  - [0083](0083-names-instead-of-internal-ids.md) item 7: the titles it
    describes are still stored, but the chats are no longer listed.
- The texts of these ADRs are not rewritten beyond a note.
- Amended in part by:
  [0089](0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)
  (proposed): changing the answering bot of a connection removes its
  messages kept for quoting (item 10). Events and chats stay.
- Superseded in part by:
  [0106](0106-progress-in-slack-and-early-threads-in-discord.md)
  (proposed): Slack threads show steps through `agents.sessions.setStatus`
  and a stream, with items 5 and 6 as fallbacks, and a new Discord thread is
  opened before the typing starts (item 4). The text below is unchanged.

## Context

The typing setting existed only for Discord and was off, so nobody saw it
without looking for it. Configurations are stored in full, so a stored
"off" cannot be told apart from a choice. Slack has no typing indicator
for bots like Discord's. It has a status for threads
([`assistant.threads.setStatus`](https://docs.slack.dev/reference/methods/assistant.threads.setStatus)),
which needs a thread and only the scope `chat:write`.

Under 0076 every channel conversation was also a chat in the app, and
under 0019 the messages of a linked room stood in the default bot's chat.
With busy channels these crowd out the user's own chats.

## Decision

### Typing

1. **On by default.** "Show the bot typing" exists for Discord and Slack
   and is on for new connections. It can be turned off for a connection
   or for a room with rules of its own.

2. **Existing connections are turned on once.** Migration `0051` sets it
   on for every existing Discord and Slack connection and each of its
   rooms with own rules, also where someone had turned it off on purpose.
   Nothing else in them changes. Turning it off afterwards stays.

3. **When.** Only while the bot works on an answer to an accepted message.
   Messages that get no answer, repeated ones, those of people or rooms
   not on the list, and webhooks show nothing.

4. **Discord** shows its own typing indicator where the answer will be,
   renewed about every 7 seconds until the answer is there or the run
   ended. When the answer itself opens a thread, the channel shows it
   until then.

5. **Slack, answer in a thread:** the thread's status, "입력 중…", renewed
   every 90 seconds because Slack drops it after two minutes. Slack clears
   it when the answer arrives; the engine clears it when there is none. If
   it is unclear whether Slack took the status, the engine tries again
   after about 7 seconds.

6. **Slack, answer outside a thread,** or when Slack definitely refuses
   the status: an ordinary message "입력 중…", which the engine then
   replaces with the answer. If there is no answer, the engine deletes
   it. Some answers cannot be made by editing: one with a web address,
   because an edit cannot switch off link previews, and one in a thread
   that is also to be shown in the channel. There the message is deleted
   and the answer posted normally.

7. **Best effort.** A failed indicator never stops an answer. When Slack
   does not say whether "입력 중…" became the answer, the engine deletes
   that message and posts the answer once more only after Slack confirmed
   that it is gone; otherwise the turn failed. Deleting is tried up to
   three times. Every step checks the connection, its sponsor, and the
   room again like any other post. The operations are internal: the agent
   gets no command for them, nor for editing or deleting messages.

### Channel messages stay out of the app

8. **No channel event reaches a client.** Events of kind `channel` are
   never sent over the WebSocket, live or replayed, nor by the chat
   history. That covers everything received, answered, failed, or held
   back in Discord, Slack, and incoming webhooks, and the messages of the
   rooms linked through the environment, Telegram included. It also
   covers events from before this change. The app ignores such an event if
   an older engine sends one.

9. **Chats made only for a channel are not listed** and cannot be opened,
   searched, moved, or organized. They are marked `channel_only` (migration
   `0050`), new ones when they are created and existing ones by the
   migration. A chat in which the user also wrote stays, without its
   channel messages, and a channel message changes no chat's place or
   time of last activity.

10. **Nothing is deleted.** The engine keeps the events, chats, and quoted
    messages as before: it needs them to answer in context, to answer
    once, and for `recent`. This is a rule of what clients are sent, not a
    deletion.

11. **What the user starts in the app stays visible.** When the user asks
    a bot in the app to post to or read from a channel, the request, the
    tool steps, approvals, and the bot's reply stay in that chat as they
    were.

## Alternatives considered

- Keeping an existing "off": not chosen; it is nearly always the earlier
  default, and the owner would still see nothing.
- Only the thread status on Slack: not chosen; answers outside threads
  would show nothing.
- Always answering in a thread on Slack to get the status: not chosen;
  where a bot answers is the user's setting.
- A reaction as the sign on Slack: exists as its own setting, and is not
  a typing indicator.
- `agents.sessions.setStatus`, which Slack recommends instead of the
  method used here: not evaluated in depth.
- Hiding channel messages only in the app: not chosen; the engine would
  still send them to every device.
- Deleting the stored messages: not asked for, and it would break answers
  in context and `recent`.

## Consequences

- **Nothing in the app shows what a channel bot did.** The people in the
  channel see its answers. What nobody else sees is no longer visible
  anywhere in the app: messages recorded while "Answer automatically" is
  off, the reason an answer failed, an answer held back because "Channel
  messages" is Manual, and **the result of an incoming webhook**, which is
  posted nowhere. The run still takes place and uses the owner bot's AI
  account.
- Hidden is not private. The messages stay in PostgreSQL and go to the AI
  vendor as before, and removing a connection leaves its events and chats
  there with no way to see or delete them in the app.
- Hidden chats and the app's chats no longer share a limit. There can be
  1024 channel conversations at a time and 4096 hidden chats, those of
  removed connections included, beside the 4096 chats the app lists. At
  either of the first two no new channel conversation starts, and nothing
  in the app frees a hidden chat.
- An answer from a chat's tool step can still contain channel text, for
  example when the user asks what was said there.
- On Slack outside threads people see, and may be notified of, a message
  "입력 중…" first and its replacement as an edit.
- Removing that message is best effort. It can stay behind when the engine
  stops, when Slack fails, or when the connection changes, is turned off
  or removed, or loses its sponsor or its credentials in between: from
  then on the engine sends nothing for it, not even a deletion. A status
  in a thread then ends by itself within two minutes, and Discord's
  indicator after about ten seconds.
- From such a change on, nothing more of the answer in progress is stored
  either. One posted just before the change is missing from later context.
- "입력 중…" is fixed Korean text, whatever the language of the channel.
- The status depends on a Slack method that Slack calls replaced; if it
  is refused, the message of item 6 takes its place.
- Not verified: no real Discord or Slack was used.

## Open questions

- Whether this ADR is accepted.
- Whether the results of incoming webhooks, and answers that failed or
  were held back, should show up somewhere.
- Whether hidden channel data needs a retention time or a way to delete
  it.
- Whether to move to `agents.sessions.setStatus`, and whether the text
  should follow a language setting.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
