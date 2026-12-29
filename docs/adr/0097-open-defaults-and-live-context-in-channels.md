# 0097 — Open defaults for Discord and Slack, and answers that follow the channel

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean):
  - the defaults of a channel are too closed; new connections should start
    open, with "all users" and "all channels" as check boxes or switches;
  - a bot should notice what else happens in the channel while it works,
    for example an alert from Sentry that is resolved in the meantime;
  - of a design shown for this, "change Slack and Discord like that": all
    channels, all people, and direct messages on, with lists of exceptions;
    the answering defaults of item 2; reading other bots, webhooks, edits,
    and new messages during an answer as switches of their own, on, and
    answering other bots off; memory and profile on but only for "Only me",
    after the owner's own Discord or Slack account is confirmed, with
    public channels allowed separately; tools and nodes kept apart from
    talking; a short form for adding a channel; and existing connections
    left as they are.
- Drafted for this change and not approved by the owner: everything else
  below, namely the limit per person, how an account is confirmed, how an
  answer takes in new messages and how often, how bots and webhooks are
  told apart, the limits, the storage, and the field names.
- Supersedes, in part, for Discord and Slack connections only:
  - [0076](0076-channel-connections-owned-by-one-bot.md) item 2, only that
    a new connection starts closed and that other platform bots are never
    answered; item 3, only the defaults (receive only, mentions only, 30
    minutes, nothing kept) and that a reply to the bot does nothing in a
    thread set to go on after a mention; item 5, only that messages of
    other bots and messages that arrive during a run are left out; and
    item 6, only that every message waits in one queue;
  - [0089](0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)
    items 1 and 2, only that memory and profile start off and go to
    everyone listed by ID. Existing connections keep that.
- The texts of these ADRs are not rewritten beyond a note.
- Amended in part by: [0332](0332-channel-send-and-limit-defaults.md) (proposed), only that grants start empty (item 1) and the limits per minute with their defaults (items 2 and 3). The text below is unchanged.
- Superseded in part by:
  [0106](0106-progress-in-slack-and-early-threads-in-discord.md)
  (proposed), only that an answer has no tool at all (items 5 and 8): in
  Slack, with `live_updates`, it may read its own conversation again. The
  text below is unchanged.
- Superseded in part by:
  [0115](0115-read-older-discord-and-slack-messages.md) (proposed), only
  that an answer knows nothing but what the engine received, and has no
  tool (items 4, 5, and 8): where the user turns that on, it may read older
  messages of its own conversation from the platform. The text below is
  unchanged.
- Superseded in part by:
  [0122](0122-older-messages-readable-in-new-connections.md) (proposed,
  owner-directed), only that the grants of bots start empty (item 1): in a
  new connection the answering bot may read older messages. It still
  cannot write first. The text below is unchanged.
- Superseded in part by:
  [0129](0129-open-memory-and-full-context-by-default.md) (proposed): the
  notes are for everyone the bot answers by default, and answers may use the
  bot's app tools. The text below is unchanged.
- Superseded in part by:
  [0144](0144-discord-learning-without-account-linking.md) (proposed,
  owner-directed): confirming one's own account (item 7) and the scope
  `owner` (item 6) are gone, and changing the answering bot keeps memory and
  profile as configured. The text below is unchanged.

## Context

Under 0076 a new connection answers nobody until the user has found and
pasted channel and user IDs, chosen triggers, and turned answers on.
Someone who installs a bot in their own workspace has already decided to
let people talk to it, so the first experience is a bot that says nothing.

The bot is also blind to much of a room. Alerts from Sentry, GitHub, or a
CI service come from platform bots and webhooks, which 0076 drops so that
bots do not answer each other. Edits, which such services use to mark an
alert as resolved, are dropped too. And a message that arrives while an
answer is written waits behind it, so the answer can be out of date when
it is posted.

Opening up has costs: more people can spend the owner's AI account, more
of a room's text goes to an AI vendor, and notes about the owner must not
reach whoever happens to be in the room.

## Decision

Open for talking, selective in answering, conservative with private data
and actions.

### 1. Everyone and everywhere, as an explicit choice

A Discord or Slack connection has two switches, **all channels**
(`all_rooms`) and **all people** (`all_users`).

| Switch | On | Off |
|---|---|---|
| All channels | Every channel the platform bot can use, except those in `blocked_rooms` | Only `rooms` |
| All people | Everyone who can write there, except `blocked_users` and, on Discord, `blocked_roles` | Only `users` and, on Discord, `roles` |

- The allowed and the blocked lists are separate. Changing a switch never
  turns one into the other, and the list not in use is kept.
- **An empty list never means everyone.** Only the switch does. A stored
  configuration without it counts as off.
- An ID must have the platform's own form. A thread follows its channel.
- A direct message still needs the "direct messages" switch and an allowed
  person. Discord does not report roles there: a listed role does not let
  anyone in, and a blocked one keeps nobody out. A direct message is never
  a "channel": neither "all channels" nor a bot's **send** or **read**
  reaches one.
- Any channel the connection may use can have rules of its own, also one
  that is not listed.
- Bots with **send**, **react**, or **read** can use every channel the
  connection may use. Those grants stay separate and start empty, so
  opening a connection gives no bot the right to write first.

### 2. Defaults of a new connection

| Setting | Before | New connections |
|---|---|---|
| Answers | Off (receive only) | On |
| Channels, people | Listed ones | All |
| Direct messages | Off | On |
| Mentions of the bot | On | On |
| Replies to the bot | Off | On |
| Every message | Off | Off |
| In threads | A mention every time | By itself after a mention |
| For how long in a thread | 30 minutes | 1 hour |
| Where to answer | Where it was asked | Discord: where it was asked. Slack: in a thread |
| Earlier messages given to the bot | 10 | 30 |
| Other messages kept | No | 1 hour |
| Bot typing | On | On |
| Per person and minute | No limit | 5 |

A reply to the bot, where replies count, is now also answered in a thread
that goes on after a mention. It answers that one message and starts
nothing, so without a mention the thread is not followed. This applies to
existing connections that have both settings.

The app sends these when it creates a connection. The engine's own
defaults, for a field that is missing, stay the closed ones. **Existing
connections do not change**: there is no migration that opens them, and
each switch can be turned on by hand.

### 3. A limit per person

`user_rate` is how many answers one person can cause per minute, 0 for no
limit of their own. It comes on top of the limit of the connection (20 per
minute by default), so that one person cannot use up everybody's share.
A message over either limit gets no answer and becomes context. Messages
that are only read do not count toward either.

### 4. Reading is separate from answering

Rules get five more switches. The first four are on for new connections,
the last is off; all are off where they are missing.

| Rule | What it does |
|---|---|
| `read_bots` | Messages of other platform bots, such as Sentry or GitHub, can become context |
| `read_webhooks` | The same for messages posted through a webhook of the platform |
| `read_edits` | An edit replaces the text the engine kept of that message |
| `live_updates` | What arrives while an answer is written is taken into it (item 5) |
| `answer_bots` | Another bot, or a webhook, that is read and mentions this one gets an answer |

- Such messages count only in an allowed channel, never in a direct
  message, and never from a blocked ID. While the people are listed, the
  bot's own ID must be listed as well.
- They are quoted as untrusted text like everything else from outside.
  They start nothing, unless `answer_bots` is on and the message mentions
  the bot without being a reply to it. Such an answer is not followed up.
- Bots are answered only while less than half of the connection's limit is
  used, and each at most 5 times a minute where no limit per person is set.
- This connection's own posts are never read or answered. A bot of another
  croffle connection on this engine is read like any other bot, but never
  answered, whatever the switches.
- An edit never starts an answer and never repeats one. Only the author's
  own edit of a message the engine still has counts.
- Of a bot or webhook, the text in attachments, embeds, and blocks is read
  too, where alerts put it. Files and images are not read.
- Discord marks webhooks. Slack marks only its older "Incoming WebHooks"
  integration; the webhooks of an app, Sentry's included, look like its
  other posts and count as a bot there.

### 5. Answers that take in what just happened

Context is stored when it arrives, beside the queue of messages waiting
for an answer, so that chatter cannot push a question out of it. Half of
the queue is kept for people who address the bot directly, and one person
can have at most twice as many messages waiting as answers per minute.

With `live_updates`, the engine looks for new messages and edits of the
same context while an answer is written, an edit of the question included.
If there are any, it stops and writes the answer anew with them, at most
once, and posts only the last one. What arrives during that second run is
not taken in, so that a busy channel still gets its answer at a bounded
cost. The run stays isolated and has no tools, as in 0076
item 5: new messages inform it as untrusted text and are not requests to
it. A message that asks for an answer of its own gets one afterwards.

Context stays within one place: a thread, or the channel for a message
outside threads. When the answer to a channel message opens a thread, the
alerts in that channel still count. What other people asked the bot in the
channel, and its answers to them, belong to conversations of their own and
stay out, as before. Nothing is taken from another channel or a direct
message. What was stored counts only while the rules and lists would still
let it in.

### 6. Memory and profile only for a confirmed person

Memory and profile of 0089 are on for new connections, but with a scope:

| `memory_scope` | Whose messages get an answer that may use the notes |
|---|---|
| `owner` (new connections) | Only the person whose account was confirmed; nobody before that |
| `selected` | The people in `memory_users`, by ID |
| `all` | Everyone who gets an answer |
| `listed` | Everyone in `users`, in the channels in `rooms` and in direct messages: what 0089 did, kept for existing connections only |

- **Who may talk never decides who gets the notes.** Turning on "all
  people" changes no scope.
- For the first three, the notes are used only in direct messages until
  `memory_in_rooms` allows them in channels, where everyone reads the
  answer.
- A bot or a webhook never gets an answer that uses them.
- The app asks before `selected` or `all` is used.
- Changing the answering bot turns both off, as before.

### 7. Confirming one's own account

An ID typed into Settings proves nothing. So:

1. In Settings the user enters their own Discord or Slack user ID and gets
   a line `croffle link <code>`, valid for 5 minutes and once. The code is
   128 random bits, of which the engine keeps only a SHA-256. It stops
   working when a newer one is made, when the connection is changed or
   turned off, or when the device that asked for it is revoked.
2. They send exactly that line to the platform bot as a direct message
   from that account.
3. The engine compares code, connection, and sender, and records the
   account as the connection's **linked account**.

This proves that whoever controls the paired device also controls the
account. The engine takes the message before any rule, also while direct
messages are off, and never stores it in a conversation, answers it, or
gives it to an AI, valid or not. The linked account is shown in Settings,
can be removed there at any time, and cannot be set through the
connection's configuration. It gives nothing but the notes of item 6: no
tools, no nodes, and no approval.

Migration `0057` adds what limits, edits, and other bots need to the inbox
and the kept messages, and `0059` the linked accounts and pending codes.
Neither changes a connection's configuration.

### 8. What does not change

A person on Discord or Slack still cannot make the bot act: no tools, no
nodes, no files, and no other bots. Channel messages stay out of the app
([0087](0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)).
Webhook connections and the rooms linked through the environment keep
their rules.

## Alternatives considered

- **Opening existing connections as well.** Not chosen: their lists are
  decisions someone made, and an empty one was explained as "nobody".
- **An empty list, or `*`, for everyone.** Not chosen: clearing the last
  entry would open the bot to all.
- **One list with a switch between "allow" and "block".** Not chosen:
  the same names would mean the opposite after one click.
- **Answering every message by default.** Not chosen: a bot that talks
  into every conversation is loud and expensive.
- **Handing new messages to the running AI, as in the app**
  ([0065](0065-steering-a-running-reply.md)). Not chosen: a channel run has
  no lasting session, and steering would let any bystander direct the
  answer to somebody else.
- **Trusting the ID that is typed in as "me",** or signing in with Discord
  or Slack. The first is a typing error away from giving notes to a
  stranger; the second needs a public address and an OAuth app, which many
  setups do not have.
- **Tools for the confirmed account.** Not part of this change; 0076 leaves
  it open.

## Consequences

- **Anyone who can reach the platform bot can spend the owner's AI
  account**, up to the limits per person and connection. Several accounts
  get past the limit per person; only the one of the connection bounds the
  total.
- On Discord a bot is public at first: whoever has its client ID can add
  it to a server of their own, and "all channels" and "all people" then
  cover that server as well. croffle has no list of servers. The setup
  guide says to turn **Public Bot** off.
- On Slack, "all people" includes guests, and people of other organizations
  in channels shared with them.
- More is stored and sent. Whatever is written in the allowed channels is
  kept for an hour by default, and up to 30 messages of the place go to the
  AI vendor of the answering bot with each question. Nobody in the room is
  told.
- Alerts are written by strangers in part, such as an error text that a
  visitor of a website caused. The bot may believe them. It has no tools to
  act on them with.
- Writing an answer anew costs AI usage again and delays it. One answer can
  take two runs and still counts as one toward the limits.
- Something that arrives during the second run is missing from the answer.
- An answer that was already posted is not corrected by later events, and
  deleting a message on the platform does not delete it here.
- A person who gets into the confirmed account on Discord or Slack can ask
  for the notes.
- With "all channels", a bot that already has **send** can post to more
  places than were listed before. The app says so.
- Not verified: no real Discord or Slack was used.

## Open questions

- Whether this ADR is accepted, and whether the drafted limits fit: 5
  answers per person and minute, and one hour of other messages.
- Whether a Discord connection needs a list of servers, and Slack a switch
  for people of other organizations.
- Whether the confirmed account should ever be allowed more than notes, and
  how approvals would then reach it.
- Whether the bot should tell a channel that messages are kept and sent to
  an AI vendor.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
