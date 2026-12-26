# 0065 — Steering a running reply with a message sent during it

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the user said (summarized from Korean) it was a
  pity that a message sent during a reply behaved like a queued message
  rather than steering. Only that direction, that such a message reach
  the running reply instead of waiting for it to end, is decided.
  Everything else below (which messages steer, how a refusal or an
  unclear answer is handled, the `ai_steered` event, and how the app
  shows it) is drafted for this change and not approved by the owner.
- Amends, in part:
  [0037](0037-send-during-a-reply-and-paged-history.md) items 2 to 5
  (a matching follow-up joins the running turn instead of waiting
  behind it, and Stop stops what it joined);
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 8
  and 0048 items 1 and 2 (a turn's events gain `ai_steered`, a second
  kind of split point beside `ai_boundary`). Their texts are not
  rewritten.
- Amended in part by:
  [0085](0085-lead-answers-and-may-bring-in-others.md) (proposed), only
  item 6: when the message was logged before the turn that took it in
  started, the app moves it down to where the turn took it in. The rest
  of this ADR stands.
- Amended in part by: [0098](0098-connected-apps-chat-with-the-bot.md)
  (proposed): a connected app's message never steers a running reply, and
  nothing steers the reply to it. The text below is unchanged.
- Builds on: [0003](0003-transport-and-wire-format.md) (new event kinds
  appear without a schema change),
  [0047](0047-chat-explorer-and-group-chats.md), 0063, and 0064 (group
  addressing and batches of concurrent replies).

## Context

Since [0037](0037-send-during-a-reply-and-paged-history.md) a message
sent while a reply runs is stored at once and answered by its own turn
after the running one ends. The AI never sees it while it works, so a
correction such as "use the other file" arrives only after the reply
the user wanted to change is finished. Both pinned CLIs can take more
input into a running turn: Codex's app-server through `turn/steer`,
Claude Code through a further user message with priority `now` on its
stream-json input. A session runs at most one CLI turn per bot at a
time (0037 item 2; a batch of 0064 runs one per addressed member), so
steering must not start a second one for the same bot.

## Decision

1. **Which messages steer (user-directed steering; conditions
   drafted).** A plain chat message sent over the WebSocket is offered
   to the running turn only when all of these hold:
   - the running turn is a turn of the message that was first in the
     session's queue, a message sent over the WebSocket, when this one
     arrived, and this one is right behind it, so nothing waits between
     them and nothing is overtaken. Only that message's turns are ever
     offered the message: it is never retargeted later, so once they
     end first it is a follow-up, even if another turn of its bot runs
     by then (automatic
     turns of [0044](0044-scheduled-reminders-and-prompts.md) and
     [0045](0045-check-back-reminders-and-work-between-bots.md), the
     asked member's turn of
     [0054](0054-one-visible-question-between-group-members.md), and
     sends outside the WebSocket are never steered);
   - the message addresses exactly one bot, and that bot's turn is the
     one running: in a group, the lead or the one member its leading
     mentions name, never `@all` or several members; while a batch of
     0064 runs, a message naming one of its members steers only that
     member's turn;
   - it comes from the device that sent the running turn's message,
     still active, with the same account and model choice
     (`ChatModel`), or none for both;
   - it is not a node action (`/run`, `/read`, `/write`, `/computer`),
     and Stop has not been pressed for the running turn.

   Only one offer is open at a time: a message behind it waits until
   the offer is answered, and is then offered only on the same terms.
   Any other message is a follow-up of 0037,
   first in, first out, and every waiting or offered message counts
   toward the session's limit of 8 until it is accepted.
2. **Stored once, at once (drafted).** The message is stored as its
   `user` event as soon as the engine takes it, as before, and never
   again, whatever happens to the offer.
3. **Accepted (drafted).** When the CLI takes the message, it leaves
   the queue and the engine appends `ai_steered` with the same bot,
   session, and actor as the turn. Its text is `<user cursor>:<offset>`,
   both decimal: the cursor of the message's `user` event and the
   UTF-16 length of the whole streamed reply at that moment, counting
   text the secret guard still holds, as for `ai_boundary`. The turn
   goes on: no second `user` or `ai_started`, nothing is cancelled,
   and it still ends with exactly one `assistant`, `ai_cancelled`, or
   `ai_failed`. Stop stops it with what it took in. The offer counts as
   accepted only once `ai_steered` is committed: when the CLI took the
   message but the marker cannot be committed, the outcome is unclear
   (item 5) and the message is not offered or answered again.
4. **Refused or not delivered (drafted).** When the CLI says no, or the
   message never reached it (for example the turn was already ending),
   it stays in the queue in its place and is answered as a follow-up,
   with `ai_started` naming its `user` cursor as in 0037 item 4.
5. **Unclear (drafted).** When the message was written to the CLI but
   no clear answer came back (the CLI failed or the turn ended
   meanwhile), or the CLI took it but its `ai_steered` could not be
   committed (item 3), it is never offered or answered again
   automatically, so it cannot be answered twice. Nothing more is
   stored for it, the offer does not stop the running turn, and the
   sending socket gets an `error` with
   `unavailable` instead of a silent success; its `user` event may stay
   unanswered.
6. **Shown where it was read (drafted).** The user's message shows at
   once where it was logged, like any message. The app tracks replies
   per session and bot; on an `ai_steered` of the turn's own bot whose
   `user` event is loaded, is plain chat, and addressed that bot, the
   reply text before the offset stays in the message above, shown in
   full, and the text from the offset on continues as a new message
   right below the user's message, revealed as a fresh reply. The turn
   keeps one Stop, its tool steps, and one ending, and there is no
   badge or extra row. A finished turn compacted in memory keeps its
   `ai_steered` and splits its stored text at the same offset, so it
   looks the same after a reload; when the `user` event is not loaded
   (or the marker is malformed or of another bot) nothing moves until
   the earlier page loads. The app adds nothing for an unclear offer
   beyond showing the `error`.
7. **Provider delivery (drafted).** Codex gets `turn/steer` with
   `expectedTurnId` set to the running turn once `turn/start` returned
   it: a result naming that turn is taken, a JSON-RPC error is a
   refusal, anything else is unclear. Claude Code gets, once the turn's
   first prompt runs, a stream-json `user` message with a fresh UUID,
   `"priority":"now"`, and a human origin, with chat turns started with
   `--replay-user-messages`: its `command_lifecycle` `started` (or its
   replay) is taken, `cancelled` before that a refusal, and a failure
   or exit first is unclear. The engine marks the offer as sent right
   before writing it, so after that write it is never retried, except
   that an explicit refusal returns it to the queue (item 4).
   Details are in [ai-engines.md](../ai-engines.md#protocols).
8. **No new storage.** No migration, wire field, or schema change; only
   the event kind `ai_steered`. `/history` and the idle review read the
   steered message as an ordinary user message and the reply as one
   reply.

## Alternatives considered

- Keep queuing every message sent during a reply: rejected by the
  user.
- Cancel the running reply and start a new one with both messages: not
  chosen; it loses the reply's progress and tool work.
- Steer from another device or with another model choice: not chosen;
  it would mix who asked and with which model.
- Steer several group members with one message (`@all` or several
  members named), including several replies of a batch of 0064 at
  once: not chosen; it would mix which bot was asked. A message naming
  one member of a running batch still steers that member's turn
  (item 1).
- Retarget a message to a later turn when the turns of the message
  first in line at its arrival ended first: not chosen; it would read
  the message into a reply it was not sent during, instead of
  answering it in its own place as a follow-up.
- Retry an unclear offer as a follow-up: not chosen; the CLI may have
  read it already, and answering twice is worse than reporting it.

## Consequences

- A correction reaches a running reply, but only under the conditions
  of item 1; otherwise sending during a reply behaves as in 0037.
- One reply can answer several user messages; the stored reply text is
  unchanged and the split points live only in `ai_steered` events.
- With Claude Code, a steer that arrives mid-text cuts that stream; the
  text so far stays, and the CLI answers the steer in a further
  internal turn within the same croffle turn. During a croffle call or
  approval, the call moves to the background and its answer reaches
  the model later, so a Claude Code process may stay open past a
  `result` until it does.
- Claude Code's behavior was checked by the implementers with the
  pinned 2.1.352 against a fake offline API. Neither CLI was run with a
  signed-in account, and the automated tests use fake executables.

## Open questions

- Whether messages from another device, or with another model choice,
  should steer too.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
