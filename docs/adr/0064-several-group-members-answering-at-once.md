# 0064 — Several group members, or all, answering one message at once

- Status: proposed
- Amended in part by [0377](0377-mentions-anywhere-and-multiline-answers.md)
  (proposed, owner clarification 2026-12-31): user-prose addressing and the
  picker work at any position; direct-chat mentions are references, not
  guest calls. Commands and AI follow-ups retain leading-only parsing.
  Historical text below is unchanged.
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the owner found group chats too passive and asked
  (summarized from Korean) for `@all` and for several mentions at the
  start of one message. Offered sequential or concurrent replies, the
  owner chose real concurrent replies. Asked what a message without a
  mention should do, the owner was unsure; the drafted answer keeps the
  lead as the default and lets the lead bring others in itself when the
  user's request naturally calls for them, as people in a room would,
  without announcing rules. Everything else below (syntax, refusals,
  storage, stopping, the follow-up wave, the model choice, typed
  commands, and the app) is drafted for this change and not approved by
  the owner.
- Amends, in part:
  [0047](0047-chat-explorer-and-group-chats.md) items 9, 10, and 11
  (several members may answer one message, at the same time);
  [0054](0054-one-visible-question-between-group-members.md) items 1
  to 3 (a reply may ask several members at once, still one wave);
  [0037](0037-send-during-a-reply-and-paged-history.md) items 2 and 5
  (one batch of concurrent replies counts as the one reply of a chat,
  and Stop stops the whole batch); and
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) items 3 and 4
  (a typed command or a model choice needs exactly one addressed bot).
  Their texts are not rewritten. Direct chats are unchanged.
- Amended in part by:
  [0085](0085-lead-answers-and-may-bring-in-others.md) (proposed; the
  owner asked on 2026-12-22 that the lead answer at once and be able to
  bring in others without a mention), only items 7 and 8: the reply's
  turn may also call members with `/room call`, they join those its
  leading mentions name in the one follow-up wave, and the guidance
  prefers a call. Its item 10 also amends items 10 and 11 here (the
  owner directed on 2026-12-22 that a group chat offer no model choice):
  a single addressed member no longer keeps a choice either, every
  group message carrying one is refused with `invalid`, and nothing
  stands in the picker's place. The rest of this ADR stands.
- Amended in part by [0288](0288-mention-any-of-your-bots-in-any-chat.md) (proposed), item 1: a leading mention may also name a bot that is not a member, and works in direct chats.
- Note (2026-12-22, before the owner's direction on model choice above):
  the user asked that only the account and model
  choice stand under the message field, in existing and new chats. The
  "To …" line and "Each bot answers with its own saved model." of item
  11 are gone; with several addressees nothing stands there. The hint
  for a typed command shows above the field. Who answers, and with which
  model, does not change; item 11 otherwise stands.

## Context

A group chat answered every message with exactly one bot, the lead or
the one member a leading mention named, and a reply could ask one
other member once ([0054](0054-one-visible-question-between-group-members.md)).
Asking a whole room meant one message per bot, and the room felt like
a queue of separate direct chats. The owner wants a room where several
members can be addressed and answer at the same time.

The limits of [0047](0047-chat-explorer-and-group-chats.md) item 12 and
[0063](0063-group-chat-bots-with-direct-chat-tools.md) still hold: each
turn is a fresh session with the room transcript as untrusted data and
nothing private injected, and bots must not loop on each other.

## Decision

1. **Leading mentions (owner-directed `@all` and several mentions;
   syntax drafted).** After any leading whitespace, a group message may
   start with one or more whitespace-separated mentions, each followed
   by whitespace or the end: `@Name` (case-sensitive, the longest exact
   member name), `@#<id>`, and `@all`, exactly in lowercase, for every
   member. `@all` is reserved: a member named `all`, or whose name
   starts with `all` and a space, is reached only by `@#<id>`, and a
   duplicated name still needs `@#<id>`. Mentions are deduplicated in
   order of first mention; `@all` expands to the whole group, lead
   first, and together with other mentions adds no one twice. The text
   after the last mention is what every addressed member is asked.
   Without a leading mention the lead answers, as before.
2. **Refused before anything is stored (drafted).** A leading mention
   that names no member, or two members alike, anywhere in the prefix
   refuses the whole message with `invalid`; nothing is stored or
   started. An `@` after the first other word is plain text and routes
   nothing.
3. **One message, concurrent replies (owner-directed concurrency;
   mechanics drafted).** When more than one member is addressed, one
   `user` event is stored as typed under the first addressed bot's
   `bot_id`, and in the same transaction one `ai_started` per
   addressed member, under its own `bot_id`, whose text is that user
   event's decimal cursor (as a queued message of 0037 item 4). Every
   addressed member then answers at once, one live turn per member,
   never two for the same bot in a session. Each is a group turn of
   [0063](0063-group-chat-bots-with-direct-chat-tools.md) on that
   bot's own steps, with the transcript up to the user's message, so
   members of one batch do not see each other's replies. Their
   streamed text, tool steps, approval requests, and endings already
   carry the session and the bot, so the app tells them apart.
4. **One batch per chat (drafted).** The batch is the chat's one
   current reply ([0037](0037-send-during-a-reply-and-paged-history.md)):
   it holds the session's single lease and one of the chat's 8 queue
   places, and messages sent meanwhile queue in order and run after the
   whole batch ends; none is lost.
   Each turn has its own time limit and ending: one failing, expiring,
   or ending early does not end the others.
5. **Storage (drafted).** Migration `0031` adds
   `sessions.parallel_turns bigint[] NOT NULL DEFAULT '{}'`, the
   `ai_started` cursors of the batch's other live turns besides
   `sessions.ai_turn`. A turn is live while
   `ai_turn = turn OR turn = ANY(parallel_turns)`. A turn that ends
   removes itself; when the `ai_turn` turn ends first, the first
   remaining one takes its place. No event kind or wire field is
   added. The `ai_started` events of members asked by a reply (item 7)
   name the same `user` event and are appended together after the
   asking reply ends. The engine decides a follow-up while running,
   never from stored events, so a `user` event under another bot's
   `bot_id` no longer marks an asked member's turn
   ([0054](0054-one-visible-question-between-group-members.md) item 4).
6. **Stop stops the batch (drafted).** Stop on any reply of a batch
   sets the session's one cancellation flag and so stops every turn of
   that batch; queued messages stay queued.
7. **One follow-up wave (drafted).** Only the reply of a message that
   addressed a single member may ask others, as in
   [0054](0054-one-visible-question-between-group-members.md), but now
   it may name several, or `@all`, by the same rules, followed by a
   nonblank question; the replying bot itself is skipped, and a reply
   whose prefix names no member or is ambiguous is ordinary text. The
   asked members answer concurrently as one batch, started in one
   transaction like item 3. No reply of a batch, whether the user
   addressed several members or a reply asked them, ever asks anyone
   further, so a message leads to at most two waves and cannot loop.
8. **Inviting others without a mention (owner unsure; drafted).** The
   group guidance tells the bot that answers a message alone, the lead
   by default, to bring other members in with its own
   leading mentions when the user's request naturally calls for them,
   such as asking for opinions or for someone's expertise, not only on
   an explicit command, and to do it as a person would, without
   explaining these rules.
9. **No duplicated typed actions (drafted).** A typed node command
   (`/run`, `/read`, and the others) after mentions that address more
   than one member is refused with `invalid` instead of running once
   per bot; the app shows a hint to address one member. With exactly
   one addressed member (after deduplication, for example `@A @#<A's
   id>`) the command is that member's, as in 0063 item 3.
10. **Each bot's own AI (drafted).** A batch uses each member's own
    saved model order; one account, model, effort, or Fast mode choice
    is never shared across bots. A message addressing several members
    with a model choice is refused with `invalid`, and the app replaces
    the model picker while the draft addresses several members. A
    single addressed member keeps the choice of 0063 item 4.
11. **In the app (drafted).** Typing `@` at the start of a group
    message, or after earlier leading mentions, lists the matching
    members not yet mentioned, then "Everyone (@all)" while the typed
    word is a start of `all`; the "Mention" menu ends with the same
    entry, adds a pick after the existing mentions, and "Everyone"
    replaces them. Each leading mention, `@all` included, has its own
    soft blue background in the field, the sent message, and replies.
    The line under the field reads "To Ann" for one addressee and
    "To Ann, Bob, Cy" for several. With several, the model picker is
    replaced by "Each bot answers with its own saved model.", no choice
    is sent, and a typed command cannot be sent, with the hint "A
    command goes to one participant. Mention only one." The header
    names everyone replying ("Ann and Bob are replying"), and the stop
    button reads "Stop all replies" while more than one reply is open.
    Phones show the same, in the existing row under the field.
12. **What stays the same.** No automatic memory: MEMORY, USER, other
    documents, and direct chat history are still never given to a group
    turn. Each turn keeps its own tools, its own approval policy, and
    its own approval requests. Nothing is relayed privately between the
    members of a batch.

## Alternatives considered

- Sequential replies through the queue: offered; the owner chose
  concurrent replies.
- Several members answering every unmentioned message: not chosen; the
  owner was unsure, and the lead with natural invitations keeps rooms
  quiet by default.
- Running a typed command once per addressed bot: rejected as a
  duplicated node action.
- One model override for every addressed bot: rejected; bots have
  different providers and steps.
- A batch table or new events: not chosen; one array beside the
  existing turn cursor is enough.

## Consequences

- A group can run up to its member count (at most 64) of CLI turns at
  once, each with its own cost, provider rate limits, and node actions;
  approvals from several bots can be pending together.
- Members of one batch answer without seeing each other's replies;
  only the follow-up wave sees the asking reply.
- Stop cannot stop one reply of a batch alone.
- Not verified with any real Codex or Claude Code CLI; whether models
  invite others naturally, and how providers handle concurrent turns
  from one engine, is unknown.

## Open questions

- Whether a group should be able to opt out of `@all`, or limit how
  many members answer at once.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
