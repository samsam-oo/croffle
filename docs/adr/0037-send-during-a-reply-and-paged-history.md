# 0037 — Send during a reply and paged chat history

- Status: proposed
- Amended in part by [0419](0419-engine-updates.md) (proposed):
  restart recovery for queued direct messages.
- Date: 2026-12-20
- Deciders: project owner
- Amends: [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  item 8 (the `ai_started` text) and item 9 (a send while a reply
  runs), and [0016](0016-m2-core-pairing-events-chat-approvals.md)
  item 5 (what a socket starting at cursor 0 receives). The rest of both
  stands.
- Note: on 2026-12-20 the owner directed three things (summarized):
  after showing the composer's "Wait for the reply to finish before
  sending.", the ability to send messages in the middle of a reply;
  infinite scroll that loads earlier history near the top, so the first
  load costs the server and the client less memory; and a message field
  that messages below it do not move. Only these directions are
  decided. The
  queue, its order and limits, Stop on the active reply only, the
  `ai_started` link, the behavior across an engine restart, the
  initial replay, the history route, its page size, and the client's
  window are drafted for this change and not approved by the owner.
- Amended in part by:
  [0054](0054-one-visible-question-between-group-members.md)
  (proposed), only in group chats: when the bot answering a user's
  message asks another member, that member's turn appends `ai_started`
  naming the user's `user` event like a queued message (item 4), but
  with its own `bot_id`, also when the first turn answered at once. The
  rest of this ADR stands.
- Amended in part by:
  [0064](0064-several-group-members-answering-at-once.md)
  (proposed), only in group chats: a message addressing several
  members starts one `ai_started` per member in one transaction, all
  naming the same `user` event, and they run at once as one batch under
  the session's single lease (items 2 and 4); later messages queue
  until the whole batch ends, and Stop stops every reply of the batch
  (item 5).
- Amended in part by:
  [0065](0065-steering-a-running-reply.md) (proposed; the user asked on
  2026-12-20 that a message sent during a reply steer it), only items 2
  to 5: a plain WebSocket chat message right behind the running turn of
  the one bot it addresses, from the same device with the same model
  choice, may join that turn instead of waiting behind it, with
  `ai_steered` and no `ai_started` of its own, and Stop stops what it
  joined. Every other message still queues as below.
- Amended in part by [0127](0127-notifications-on-mac-iphone-and-web.md)
  (proposed): the cursor-zero snapshot in item 7 can also include an older
  assignment trigger and the latest image event of a still-running turn.
- Amended in part by: [0141](0141-stop-in-place-of-send-and-with-escape.md)
  (proposed; user direction, 2026-12-24): in item 1, Stop takes the place of
  Send while nothing is entered instead of sitting beside it, and in item 5
  Escape stops the reply too. The text below is unchanged.
- Amended in part by: [0267](0267-show-sent-messages-at-once.md)
  (proposed), only item 3 on the sending device: a message shows there as
  soon as it is sent, before its `user` event. When the engine stores it
  is unchanged.
- Amended in part by:
  [0268](0268-smooth-following-pane-slides-and-exits.md) (proposed), only
  item 9: a chat opens on its latest loaded rows and the earlier loaded
  ones join in steps. The window, its pages and their requests are
  unchanged.

- Amended in part by
  [0378](0378-scroll-and-navigation-without-surprises.md) (proposed), item 9:
  prefetching an older page, keeping the visible message anchored, and joining
  older rows without restarting the opening animation. The route and page size
  are unchanged.

## Context

[0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 9 runs
one AI turn at a time per session under a database lease, and a send
while a reply ran got `conflict`, so the app disabled sending until the
reply ended. Two CLI processes in one session cannot run at once: both
would resume the same CLI thread or session.

A new socket started at cursor 0 replayed the whole event log of the
engine, every bot's, before `Ready`, and the app kept at most 5000
events in memory, dropping the oldest. A long-lived engine made the
first load slow and heavy in server and client memory, and dropped
messages could not be loaded again.

## Decision

### Sending during a reply

1. **Send at once (owner-directed).** The composer sends while a reply
   streams. There is no wait hint and no draft held back by the app;
   while a reply runs, Stop sits beside Send instead of replacing it.
2. **One queue per session, first in, first out (drafted).** The engine
   accepts a follow-up for a busy session over the WebSocket and keeps
   it in an in-process queue for that session, shared by every device.
   Follow-ups are answered one after another, each as its own turn, in
   the order they arrived; the running reply is not interrupted, and no
   two CLIs run for one session. Other bots' sessions are independent.
   A session holds at most 8 messages sent over the WebSocket at once,
   the running one included and across all devices; a ninth gets
   `limited` and nothing is stored. The per-connection limit of 8
   stays. Follow-ups keep running when the sending socket closes. Sends
   outside the WebSocket keep the lease and get `conflict` while a turn
   runs; a queued message that reaches its turn while such a lease is
   held gets `conflict` too.
3. **Shown at once (drafted).** A plain chat follow-up is stored as its
   `user` event when it is accepted, after the earlier message's `user`
   and `ai_started`, before the running reply ends, so every device
   sees it once, in place, between the running reply's events. A node
   action (`/run`, `/read`, `/write`, `/computer`) waits in the same
   order and is stored only when it is reached, through the usual risk
   and approval checks.
4. **Linked start (drafted).** A message sent while no earlier message
   of its session is unfinished appends `user` and then `ai_started`
   with empty text, as before. A turn that answers an already stored
   follow-up appends no second `user`; its `ai_started` text is the
   decimal cursor of that earlier `user` event, in the same session,
   for the same bot, and with the same actor. No wire schema changes.
5. **Stop stops the active reply only (drafted).** `POST
   /api/ai/cancel` and the "Stop" button still cancel only the running
   turn; queued follow-ups stay queued and are answered next.
6. **Unanswered follow-ups (drafted).** The queue lives only in the
   engine's memory. After an engine restart, a follow-up that had not
   started is dropped and its stored `user` event stays without an
   answer; nothing reissues it. The same happens when the sending
   device is revoked before its turn starts (the sender, if still
   connected, gets `unauthorized`) or when the turn gets `conflict`;
   the next follow-up proceeds.

### Paged chat history

7. **Recent start (drafted).** A socket that authenticates with cursor
   0 receives the most recent 100 events of the engine, across all
   sessions, then `Ready`. When they are older than those 100, it also
   receives, first, the `ai_started` of each session's running turn (so
   Stop works) and the `approval_requested` of the 40 newest pending
   approvals (so a decision is not hidden); nothing else. A cursor
   above 0 resumes after it as before.
8. **History route (drafted).** `POST /api/chat/history` with an
   active device key and `{"session_id","before"}` or
   `{"session_id","after"}` (a cursor, exclusive) returns
   `{"events":[…],"more":…}`: the nearest events of that session in
   that direction, at most 40, oldest first, each with the fields of
   the wire `Event` in snake_case; `more` says whether further events
   exist beyond them. It only reads. Migration `0020_chat_history.sql`
   adds indexes for it and for the pending approvals of item 7.
9. **Scroll up for earlier messages (owner-directed; details
   drafted).** When the reader nears the top of the loaded
   conversation, the app fetches the earlier page and keeps the
   visible messages where they were. The open conversation keeps a
   bounded window of events: pages far from the reader are dropped,
   and scrolling back toward the newest messages loads them again with
   `after`. Nothing is stored on the device; chat stays in memory only.
10. **A steady composer (owner-directed; layout drafted).** Messages
    and notes never move the composer: its feedback (errors and hints)
    is shown above the field, out of the layout flow, instead of
    pushing the field up or down.

## Alternatives considered

- Keep refusing a send while a reply runs: rejected by the owner.
- Interrupt the running reply with the new message: not chosen; the
  owner asked to send, not to stop, and Stop already exists.
- Hold follow-ups in the app until the reply ends: not chosen; other
  devices would not see them, and they would be lost when the page
  closes.
- A persistent queue in PostgreSQL that resumes after a restart: not
  chosen for now; it would answer messages long after they were sent.
- History pages over the WebSocket: not chosen; a separate read-only
  route keeps the socket protocol and wire schema unchanged.
- Keep every loaded page in memory: not chosen; a long scroll would
  grow without bound.

## Consequences

- A conversation may show several `user` events before their replies.
  Clients that pair a reply with its message read the `ai_started`
  text; the existing timeline already handles a `user` event between a
  turn's events.
- A follow-up accepted shortly before an engine restart, or whose
  device was revoked before its turn, is never answered; the user sends
  it again.
- A new device starts with recent events only; older ones of a
  conversation arrive as the reader scrolls up, one request per page.
- Not verified with a real Codex or Claude Code CLI; the automated tests
  use fake executables.

## Open questions

- Whether queued follow-ups should be resumed after a restart, edited,
  or cancelled before they start.
- Whether Stop should also offer to drop the queued follow-ups.
- Whether other lists (approvals, channel messages) need their own
  history beyond the initial replay.
