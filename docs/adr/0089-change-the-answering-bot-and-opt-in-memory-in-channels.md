# 0089 — Changing the answering bot of a channel, and opt-in memory in its answers

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): webhook runs have the bot's tools.
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean):
  - a bot connected to a channel cannot read the owner's memory at
    present; that has to be possible;
  - the bot that receives a channel's events has to be changeable.
- Drafted for this change and not approved by the owner: everything else
  below, namely that memory is off by default and split into two
  settings, that it needs a listed user ID, that it is only read, and what
  a change of the bot keeps, drops, and turns off.
- Supersedes, in part:
  - [0076](0076-channel-connections-owned-by-one-bot.md) item 1, only
    "the owner bot … fixed", for Discord, Slack, and incoming webhooks;
    and item 5, only "without MEMORY and the USER profile", where the
    settings below are on. The run has still no tools and no SOUL.
- Amends, in part:
  - [0060](0060-one-user-profile-shared-by-every-bot.md): USER, meant for
    direct chats, can also reach these answers;
  - [0087](0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)
    item 10: changing the bot removes the messages kept for quoting. The
    recorded events and chats stay.
- The texts of these ADRs are not rewritten beyond a note.
- Superseded in part by:
  [0097](0097-open-defaults-and-live-context-in-channels.md) (proposed,
  owner-directed): items 1 and 2 describe existing connections only. New
  ones start with both settings on, but only for the person whose own
  account was confirmed. The text below is unchanged.
- Superseded in part by:
  [0129](0129-open-memory-and-full-context-by-default.md),
  [0133](0133-explicit-memory-from-channel-turns.md), and
  [0144](0144-discord-learning-without-account-linking.md) (proposed): both
  settings are on for everyone the bot answers unless narrowed, the bot may
  also write its MEMORY from a channel, Discord conversations feed
  automatic learning, and a change of the bot no longer turns memory and
  profile off (item 6). The text below is unchanged.
- Amended in part by:
  [0115](0115-read-older-discord-and-slack-messages.md) (proposed): a
  change of the bot also turns `platform_history` off in all rules (item
  6). The text below is unchanged.

## Context

Under 0076 a connection belongs to one croffle bot for good, and what
people write there is answered without anything the bot knows. Whoever
wants another bot to answer has to remove the connection and enter its
tokens, rooms, people, and rules again. And a user who writes to their own
bot from Discord finds that it knows nothing about them or its work.

The first is only inconvenient. The second was on purpose: other people
write in a channel too, and everybody there reads the answers. croffle
cannot tell which platform account is the owner's; it knows only the IDs
the owner entered.

## Decision

### Memory in answers

1. **Two settings, both off.** The rules of a Discord or Slack connection
   get `memory` (the answering bot's current MEMORY) and `user_profile`
   (the current USER, shared by all bots). They are independent, and a
   room with rules of its own has its own two. Existing connections have
   both off. Webhooks do not have them.

2. **Only for people listed by ID.** The notes are added only when the
   sender's own ID is among the connection's user IDs. Someone admitted
   only by a Discord role gets an answer without them. The settings admit
   nobody; rooms, people, and triggers are checked as before, and a
   message that gets no answer reads nothing.

3. **Read, not used as a tool.** The engine reads the notes when it
   answers and puts them into that one prompt as quoted data, not as
   instructions. The run keeps the limits of 0076 item 5: no tools, no way
   to write or search, no SOUL, no other documents, no app chats, and
   nothing of another bot. An answer changes neither MEMORY nor USER.

4. **The app warns.** The answer goes to everyone who can read that
   conversation, so it can disclose private details. The settings say so.

### Changing the answering bot

5. **Same connection, another bot.** Discord, Slack, and incoming webhook
   connections can be given to another croffle bot by an ordinary save
   from any active device, without entering secrets again. The save names
   the revision it changes, and the bot must exist. The connection keeps
   its ID (so a webhook its address), provider, platform bot, secrets,
   sponsor, rooms, people, rules, and instructions. An outgoing webhook
   keeps its bot; it receives nothing.

6. **Memory is turned off.** Every change of the bot sets `memory` and
   `user_profile` to off, in the general rules and in those of every
   room. The app sends them off, and the engine enforces it. Otherwise
   another bot's MEMORY would reach people for whom it was not meant.

7. **Grants stay exactly as they are,** those of the previous bot
   included. Becoming the answering bot gives no right to send, react, or
   read on its own, and no longer being it takes none away.

8. **The new bot starts afresh.** Conversations the previous bot was
   continuing by itself end, and the messages kept for quoting are
   removed, so neither the old context nor what an answer took from the
   old bot's memory reaches the new one. Messages and webhook events still
   waiting are dropped, not handed over, and an answer in progress is not
   posted. What recognizes a message or an event seen before stays, so
   nothing is answered a second time.

9. **Records stay with the previous bot.** Its hidden chats and events are
   neither moved nor deleted.

No migration is needed: the settings are part of the stored
configuration, and one without them counts as off.

## Alternatives considered

- The bot's normal turn with tools for the owner's ID: not chosen; 0076
  rejected it for shared rooms, and the owner asked about memory.
- One setting for both notes: not chosen; MEMORY is about one bot's work,
  USER about the person, and someone may want to share only one.
- On by default: not chosen; an existing room would suddenly get answers
  from private notes.
- Memory for people with a role: not chosen; the server's administrators,
  not the user, decide who has it.
- Only in direct messages: not evaluated in depth. Leaving the setting off
  in general and on for one room is possible; direct messages follow the
  general rules.
- Handing context and waiting messages over to the new bot: not chosen; it
  would mix what two bots were told.
- Giving the new bot the previous one's grants: not chosen; who may post
  is a decision of its own.

## Consequences

- With a setting on, **every listed person can ask for what is in the
  notes**, not only the owner, and everyone who reads the conversation
  sees the answer. The bot is told to use only what is relevant, which is
  no safeguard. Neither the check for credentials nor "Channel messages"
  on Manual recognizes personal details.
- People with only a role get no notes, but their messages can be quoted
  when a listed person asks, and can try to steer that answer. They also
  see what earlier answers in the same conversation said.
- Turning a setting off stops new reading. What earlier answers contain
  stays on the platform, and can be quoted in croffle for up to 30 days.
- The notes go to the AI vendor of the answering bot, which also gets them
  in the app.
- The bot still cannot remember anything from a channel, nor look up other
  documents there.
- After a change of the bot, people keep talking to the same name on the
  platform, and nothing there tells them. Their messages now go to the new
  bot's AI account and vendor, and its "Channel messages" approval
  applies. Instructions written for the old bot stay and may no longer
  fit.
- A message dropped by the change gets no answer. A webhook's sender was
  told `202` and will not send it again.
- The previous bot can still post there if it has a grant, also from its
  schedules, until the user removes the grant.
- Conversations of the previous bot count toward the limits of 1024 and
  4096 as before. Changing back does not bring its context back.
- Not verified: no real Discord or Slack was used.

## Open questions

- Whether this ADR is accepted, above all off by default and only for
  listed IDs.
- Whether other documents should be readable from a channel, and whether a
  bot may ever remember something said there.
- Whether notes should be limited to direct messages, or to one person of
  a connection's list.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
