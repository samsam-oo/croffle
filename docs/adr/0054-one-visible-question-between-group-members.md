# 0054 — One visible question between group chat members

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0047](0047-chat-explorer-and-group-chats.md)
  item 9 (only one bot answers a message and bots never call each other:
  the bot answering a user's message may now ask one other member once,
  in the room) and item 12 (what that member's turn receives), and
  [0037](0037-send-during-a-reply-and-paged-history.md) item 4 (a
  linked `ai_started` names a `user` event of the same bot: the asked
  member's turn names the user's message to another bot). The rest of
  both stands; direct chats do not change.
- Builds on: [0037](0037-send-during-a-reply-and-paged-history.md)
  (one reply at a time per session and the linked `ai_started`) and
  [0047](0047-chat-explorer-and-group-chats.md) (mentions, the room
  transcript, and group isolation).
- Note: on 2026-12-20, in a group chat, the user asked the answering
  bot to find out from another member what that member does; the bot
  said it could not ask, and the user answered that it could simply ask
  itself, since this is a group chat. That request, that a bot can ask
  another member in the room, is the user's. Everything below (how the
  question is marked, its limits, what is stored, and what the asked
  member receives) is drafted for this change and not approved by the
  owner.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): in item 5 the asked member's
  turn has the same tools and approvals as any turn, under its own
  policy; the question stays untrusted transcript that grants nothing,
  and the asked member's reply still never asks further. `/bots`
  handoffs from a group are now possible and stay separate from this
  visible question.
- Amended in part by:
  [0064](0064-several-group-members-answering-at-once.md) (proposed;
  the owner asked on 2026-12-20 for `@all` and several mentions with
  concurrent replies): in items 1 to 3 a reply to a message that
  addressed one member may ask several members, or `@all`, with the
  replying bot skipped, and they answer concurrently as one batch; the
  lead may also invite them when the user's request naturally calls
  for it. Replies of a batch, whether the user or a reply addressed
  several members, never ask further, so there is still one wave. In
  item 4, an `ai_started` naming a `user` event under another bot's
  `bot_id` no longer marks an asked member's turn, since the members
  of a batch share one `user` event; the engine decides a question
  while running the first turn, not from stored events.
- Amended in part by:
  [0085](0085-lead-answers-and-may-bring-in-others.md) (proposed; the
  owner asked on 2026-12-22 that the lead answer at once and be able to
  bring in others without a mention): in items 1 to 3 the turn that
  alone answers the user's message may also call members with the
  agent's `/room call`, which the guidance prefers to a leading mention;
  called and mentioned members answer once each in the same single wave
  after the reply. In item 5 a called member is told that it was brought
  in to add its own part, not that it was asked a question. The rest
  stands, and a leading mention with a question works as before.

## Context

In [0047](0047-chat-explorer-and-group-chats.md) item 9 one bot answers
each message, and bots never call each other on their own; the only way
to reach another member was for the user to send a new message starting
with its mention. Asked to put a question to another member, the
answering bot therefore refused and left it to the user, although the
other member sits in the same room. 0047 left open whether bots should
ever answer one another in a group, and with what turn limit.

A group shares one room transcript, sent to each answering bot's
vendor, while each member's MEMORY, documents, skills, and tools stay
out of the group ([0047](0047-chat-explorer-and-group-chats.md) items
12 and 13). A question between members must not open another path
around that, and must not let members call each other without end.

## Decision

1. **The first bot asks in the room (drafted).** A group turn's
   instructions tell the answering bot that, when the user wants
   another member asked or answering, it asks that member itself by
   starting its reply with that member's `@Name` or `@#<id>`, followed
   by whitespace and a real question. It does not refuse, tell the user
   to mention the member, or answer in that member's name, and it does
   not start a reply with a mention for any other reason, such as
   quoting the transcript. No pattern in the user's text decides this;
   the user's message is routed as in 0047 item 9.
2. **What counts as a question (drafted).** Only the stored reply of a
   group turn that answered a user's message, at once or from the
   queue, and finished with `assistant` is checked. After leading
   whitespace it must start with a mention resolved by the rules of
   0047 item 9 (`@Name` matched case-sensitively by the longest exact
   member name, or `@#<id>`), naming exactly one member other than the
   replying bot, followed by whitespace and then text that is not
   blank. Anything else, such as a mention of the replying bot itself,
   of no member, of an ambiguous name, or with nothing after it, or a
   mention later in the reply, is ordinary text: the reply stands, it
   is never an error, and nothing follows. Failed and cancelled turns,
   automatic turns, and every direct chat never lead to a question.
3. **One answer, then stop (drafted).** A question starts exactly one
   more turn, in the same group chat, for the member it names: at most
   one per user message. The asked member's reply never starts another
   turn, whatever it begins with, so an exchange is at most two turns
   and cannot loop. The turn goes through the room's usual one reply at
   a time ([0037](0037-send-during-a-reply-and-paged-history.md)) on
   behalf of the device that sent the user's message. Stop cancels it
   like any running reply; like a queued follow-up, it is not run once
   that device is revoked and not resumed after an engine restart.
4. **Stored like a queued message (drafted).** No event kind, `user`
   event, wire field, or migration is added. The asked member's turn
   appends `ai_started` whose text is the decimal cursor of the user's
   original `user` event, exactly like a queued message in 0037 item 4,
   even when the first turn answered at once; its own events carry the
   asked member's `bot_id`, which differs from that `user` event's. A
   non-empty `ai_started` text naming a `user` event of the same
   session with a different `bot_id` than the answering bot's is how
   the engine recognizes this turn. The app shows the user's message
   followed by both replies, each with its own speaker.
5. **What the asked member receives (drafted).** The turn is a group
   turn like any other: a fresh CLI session on the member's own steps,
   its name and SOUL, the participants, the bounded room transcript
   marked as untrusted data, and only `/history` over that group
   ([0047](0047-chat-explorer-and-group-chats.md) items 12 and 13),
   never MEMORY, documents, skills, the memory skill, a provider
   session, or any direct chat's history. Its prompt is the user's
   original message as typed, and the transcript ends with the first
   bot's reply, so the question is its newest entry. Its instructions,
   apart from the transcript, say that another member asked it in the
   room about the user's request, that it answers as itself, and that
   it does not ask anyone further. Nothing is passed privately: no
   handoff ([0045](0045-check-back-reminders-and-work-between-bots.md)),
   no direct chat, no other chat.

## Alternatives considered

- Leaving it to the user to send a new message with a mention: what
  0047 allowed, and what the user rejected here.
- Recognizing requests such as "ask X" in the user's text with
  patterns: not chosen; such phrasing varies by language and context,
  while the answering model already reads the request.
- `/bots` handoffs from a group: not chosen; their briefs and results
  go to the bots' primary direct chats, outside the room, which 0047
  item 13 keeps out of groups.
- Storing the question as a new `user` event or a new event kind: not
  chosen; the user did not write it, the first bot's reply already
  holds it, and the existing queued-message link needs no wire change.
- Free conversation between members, several asked members, or asking
  back: not chosen; each needs a turn limit and a cost decision. One
  question per user message bounds the exchange.

## Consequences

- One user message in a group can cost two turns, possibly on two
  vendors and accounts.
- The question is model output and may carry injected text from the
  room; the asked member receives it only as untrusted transcript and
  has no more than any group turn has.
- Whether a question is asked depends on the model starting its reply
  with an exact mention; a reply that only names a member in passing
  asks nothing.
- Clients keep the wire shape; a reply's speaker still comes from its
  events' `bot_id`.
- Not verified with any real Codex or Claude Code CLI; whether models
  follow the instruction reliably is unknown.

## Open questions

- Whether a member may ask back, ask several members, or continue an
  exchange, and with what limit.
- Whether a group should be able to turn questions between members
  off.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
