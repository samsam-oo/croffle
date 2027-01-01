# 0076 — Channel connections: one platform bot is one croffle bot

- Status: proposed
- Amended in part by [0421](0421-channel-reload.md) (proposed):
  live settings and delivery across connection changes.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 5, webhooks and other bots that get an answer have the bot's
  tools.
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean, given while
  planning Discord and Slack with Hermes named as a reference):
  - one Discord or Slack bot stands for exactly one croffle bot, which
    receives its events; other croffle bots may post through it when they
    are allowed to;
  - platform actions such as reactions differ per platform, so they are
    internal commands of the agent, explained to it by a skill;
  - webhooks are tied in as channels too, each delivery being a one-off;
  - each provider has detailed settings that are easy to change in
    Settings, such as answering only mentions or also keywords;
  - it can be set whether a conversation goes on in the channel or in a
    thread, and whether a thread needs a mention every time or is answered
    automatically after one;
  - a bot can also write first.
- Drafted for this change and not approved by the owner: everything else
  below, namely the names, fields, defaults, limits, storage, routes, the
  isolated reply run, and the signature format. The owner said to start
  building; that accepts none of these details.
- The `read` grant for managed `recent` is superseded by
  [0128](0128-answering-bot-reads-stored-channel-messages.md) (proposed);
  other grants and platform `history` are unchanged.
- Supersedes, in part, for the connections described here only:
  - [0019](0019-m5-channels-hosted-push-and-telemetry.md) item 2 (one
    room per platform), item 3 (a channel message never reaches the AI),
    item 5 (tokens only from the environment), and "no inbound webhook",
    for generic incoming webhooks. Discord and Slack still connect
    outward and need no public address.
  - [0023](0023-agent-channel-tools.md) items 2 and 5, whose `/say`,
    `/react`, and `/recent` do not reach these connections.
- Amends, in part: [0026](0026-settings-window-and-autosave.md) item 1
  (a "Channels" page under Connections),
  [0039](0039-agent-history-task-skill-and-node-tools.md) item 5
  (read-only built-in skills), and
  [0053](0053-approval-settings-per-bot.md) item 1 (`channels` also gates
  these commands). The texts of all these ADRs are not rewritten beyond a
  note.
- Builds on: [0009](0009-channels-and-push.md) (minimal adapters,
  receiving first, command-style features),
  [0015](0015-local-network-transport-and-ingress.md) (who can reach the
  engine), [0062](0062-mcp-servers-assigned-to-bots.md) (public HTTPS with
  pinned addresses),
  [0068](0068-oauth-sign-in-for-mcp-servers.md) (sealed files), and
  [0078](0078-one-engine-secret-key.md) (one engine secret key, generated
  when none is set, with a key derived per purpose).
- Amended in part by: [0332](0332-channel-send-and-limit-defaults.md) (proposed), only the limit per minute of item 6 and its default, and that a new bot has no grants. The text below is unchanged.
- Superseded in part by:
  [0084](0084-integration-and-channel-credentials-over-http.md)
  (proposed, owner-directed), only for where item 10 lets secrets be
  entered: plain HTTP is no longer refused. The text below is unchanged.
- Amended in part by:
  [0104](0104-the-ai-manages-croffle-itself.md)
  (proposed), in item 10: secrets can also be typed in the approval card
  of a request the AI made. The text below is unchanged.
- Superseded in part by:
  [0087](0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)
  (proposed, owner-directed): the typing indicator of item 4 is on by
  default and also on Slack, and the messages, results, and chats of
  items 3, 5, 9, and 10 are kept but no longer shown in the app. The text
  below is unchanged.
- Superseded in part by:
  [0089](0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)
  (proposed, owner-directed): the owner bot of item 1 can be changed,
  except for outgoing webhooks, and the run of item 5 can be given MEMORY
  and USER where the user turns that on. The text below is unchanged.
- Superseded in part by:
  [0097](0097-open-defaults-and-live-context-in-channels.md) (proposed,
  owner-directed), for new Discord and Slack connections: they start open
  to all channels and people instead of closed (item 2) and with other
  defaults (item 3). Where turned on, messages of other bots and what
  arrives during a run count too (items 2, 5, and 6). For existing ones as
  well, a reply to the bot is answered in a thread that goes on after a
  mention (item 3). The text below is unchanged.
- Superseded in part by:
  [0106](0106-progress-in-slack-and-early-threads-in-discord.md)
  (proposed): on Discord a new thread is opened when the message is
  accepted, not by the answer (item 4), and an answer in Slack may read its
  own conversation again, as its only tool (item 5). The text below is
  unchanged.
- Amended in part by:
  [0115](0115-read-older-discord-and-slack-messages.md) (proposed): one
  more grant, `history` (item 2), five more operations of `/discord` and
  `/slack` (item 7), and, where turned on, the same reads for an answer in
  its own conversation (item 5). The text below is unchanged.

## Context

M5 links one Slack, Discord, or Telegram room each through environment
variables. Its messages land in the default bot's conversation, and the
AI sees them only when it asks. That is a notification feed. The owner
wants to talk to a bot from Discord or Slack as from the app, with the
platform's bot being that croffle bot.

Forces:

- A person who writes in a Discord channel is not a paired device. Their
  text must not gain what the owner of the engine may do: nodes, files,
  memory, MCP servers, or other bots.
- When to answer, and where, is a matter of taste per channel. A wrong
  default is loud: a bot that answers everything in a busy room.
- Several croffle bots can sit in one room and must not answer each
  other's messages or each other.
- Bot tokens are needed at runtime, may not enter PostgreSQL
  ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)), and
  should be typed in Settings, not in a file.
- Platforms redeliver events, and a repeated reply cannot be taken back.

## Decision

### 1. Connections

A **connection** is one platform bot or one webhook. It has a random ID, a
name, a provider (`discord`, `slack`, `incoming`, or `outgoing`), one
**owner** bot, and is on or off. There can be several per provider. The
owner bot alone receives its events, and lending the connection to others
does not change that. The same platform bot cannot be registered twice.

Creating a connection asks the platform who the token belongs to and
stores that bot's user ID. The owner bot, the provider, and the platform
bot are then fixed; another one needs a new connection. Rooms, people,
grants, and rules can be changed at any time.

The connection acts for the device that created it, its **sponsor**.
Changes from another device do not transfer it. Once the sponsor is
revoked, the connection neither receives nor sends until a device saves
it with its secrets entered again, and so becomes the new sponsor.

### 2. Who may do what

Everything starts closed, and empty means nobody:

| Setting | Meaning |
|---|---|
| Rooms | Channel IDs the connection may receive from and post to. Threads follow their parent channel |
| Users, roles | Who may trigger the bot. A user ID, or on Discord also a role ID; with both lists empty nobody can |
| Direct messages | A separate switch, and the sender must be a listed user; a role is not enough |
| Bot grants | Per croffle bot, the owner bot included: **send**, **react**, **read**. Answering an allowed message needs none |

A trigger rule never widens this. A bot's own messages, and those of
other platform bots, are never answered.

### 3. When a bot answers

Rules are set per connection and can be replaced as a whole for one room.

- **Receive only** is on for a new connection: nothing is answered until
  the user turns it off. A message that would have been answered is
  recorded in the owner bot's chat for good, whatever the retention time,
  without an AI run, a reaction, or an answer.
- **Triggers outside threads:** a mention (on by default), a reply to the
  bot, keywords (contains, starts with, exact, or a regular expression;
  with or without case), or every message. An allowed direct message
  needs no trigger.
- **In a thread** its own setting alone decides:
  - a mention every time (default); keywords and replies do nothing;
  - automatically after one mention, which a keyword or a reply does not
    replace;
  - automatically after the bot has replied, started by a mention, a
    keyword, or, if that trigger is on, a reply to it;
  - every message; or
  - never, not even on a mention.

  A mention counts only while the mention trigger is on. Slack reports
  replies to the bot only in threads.
- **Follow-ups:** how long after its last answer the bot goes on by itself
  in a channel (off by default) and in a thread (30 minutes by default; 0
  means no end), and whether only the person who started it is followed.
  Only an automatic answer starts a follow-up; a post the bot sends from
  the app or for a schedule starts none. Turning the connection off or
  losing its sponsor ends all of them for good.
- **Several bots:** a message that mentions only someone else is ignored
  by default. In a shared thread, mentioning another connected croffle bot
  hands the conversation to it.

The decision is made by the engine from these rules, not by a model. A
**tester** in Settings shows what a made-up message would do and why. It
sends nothing and stores nothing.

### 4. Where the answer goes

`same` answers where the message was, `thread` opens or continues a
thread, and `channel` always answers in the channel. A thread is made
from the message being answered. On Slack a threaded answer can also be
shown in the channel. The model never chooses the place.

Reactions for "working", "done", and "failed", and Discord's typing
indicator, are optional.

### 5. What an outside message can cause

An accepted message starts one isolated run of the owner bot's AI:

- a fresh session, with no tools, no nodes, no `/mcp`, no other bots, and
  without the bot's SOUL, MEMORY, the USER profile, or other chats;
- the bot's name and the **instructions** the user wrote for the
  connection, which are the only trusted text;
- the message, and a bounded number of earlier messages of the same
  conversation and place, quoted as untrusted text;
- the engine, not the model, posts the answer, to the place of item 4;
- the answer passes the secret guard and the risk check. If the owner
  bot's "Channel messages" approval is Manual, risky text is not posted.

So a person on Discord can talk with the bot but cannot make it act. Work
on a computer is still asked for in the app.

The exchange, starting with the message that triggered it, is kept in a
chat of the owner bot that belongs to that thread, that person in that
channel, or that direct chat. As context for later answers a message is
quoted for at most 30 days. Messages that trigger nothing are dropped
unless a retention time is set, and are then kept only that long. All
connections together can have 1024 conversations; beyond that, or at the
engine's limit of 4096 chats, no new one starts and its message fails. A
chat is never reused for another conversation.

### 6. Receiving reliably

A message is stored before the platform is told it was received, and is
taken once per connection, room, and message ID. Text from people or
rooms that are not allowed is not stored. Each connection works through
its messages one at a time, with at most 100 waiting for up to 30 minutes
each, and has a limit per minute (20 by default, at most 120). A message
is taken out of the queue before it is answered, so that no reply is ever
posted twice; after a crash or a change of the connection it can stay
without an answer.

### 7. Commands of the agent

Only the agent uses these, as actions of its `croffle` tool. Typed in a
chat they are ordinary text.

| Command | `op` |
|---|---|
| `/discord`, `/slack` | `connections`, `channels`, `send`, `reply`, `react`, `unreact`, `recent` |
| `/webhook` | `connections`, `send` |

`/skill read` with the name of a provider returns its guide, for bots
that can use a connection of that provider. These guides are part of the
engine, read-only, and need no activation.

Each command checks the acting bot's grant, the room, the revision of the
connection, and the devices again right before it is sent. The **"Channel
messages"** approval applies to the acting bot, as for `/say`: Auto by
default. In Manual, risky text and every `/webhook send` wait for the
user.

### 8. Writing first

From the app or from a schedule
([0044](0044-scheduled-reminders-and-prompts.md)) a bot with **send** can
post to an allowed room without being addressed there. Triggers do not
limit this, and a connection set to receive only can still be used for
it. A post by a borrowing bot appears under the platform bot's name.
croffle remembers which bot wrote it and gives it to the owner bot as
context, so that it can follow a reply.

### 9. Webhooks

- **Incoming.** `POST /hooks/{id}` takes a JSON body signed with
  HMAC-SHA256 over the raw bytes (`X-Hub-Signature-256: sha256=<hex>`)
  and a delivery ID (`X-GitHub-Delivery` or `X-Delivery-Id`), which is
  GitHub's format. It answers `202` once the delivery is stored. The
  signature does not cover the ID, so a delivery is dropped, still with
  `202`, when its ID or its content was seen before on that webhook. Each
  delivery is a run of its own under item 5, with the **instructions**
  the user wrote for that webhook as the only trusted text and nothing of
  earlier events. The result is recorded in one lasting chat per webhook
  and sent nowhere.
- **Outgoing.** `/webhook send` posts JSON to the one URL saved with the
  connection: public HTTPS only, addresses checked and pinned, and no
  redirects. The URL counts as a secret.
- **Reach.** By default the ingress rules of 0015 also cover `/hooks`, so
  a service on the internet cannot deliver. `CROFFLE_PUBLIC_HOOKS=1`
  admits public addresses for `POST /hooks/{id}` alone, and only for
  requests that the engine's own proxy proves came to it over HTTPS.
  Every other route keeps its rules. The operator still has to provide
  the public address and certificate; croffle opens no port and offers no
  relay ([0001](0001-product-scope-and-architecture.md)).

### 10. Secrets and storage

Tokens, signing secrets, and outgoing URLs are typed in Settings, which
is accepted only over HTTPS or on `localhost` or a loopback address. They
are kept in sealed files under `channels/` on the `ai-profiles` volume,
encrypted with AES-256-GCM and bound to the connection, its provider, and
a random generation. The key is derived for channels alone from the
engine's secret key (0078), so the user has none to prepare. Secrets are
never returned, logged, or put into an event, a prompt, or PostgreSQL.

PostgreSQL holds the rest: connections (migration `0042`), follow-ups
(`0043`), the inbox (`0044`), and conversations (`0045`). Deleting a
connection deletes its rows there; the chats it made stay in the app.

`GET` and `POST /api/channels` list, save, remove, and test, for any
active device. Every save names the revision it changes, so that two
devices cannot overwrite each other unnoticed.

### 11. The M5 channels stay

Slack, Discord, and Telegram rooms set through the environment keep
working as before, with `/say`, `/react`, and `/recent`, and remain the
only way to use Telegram. They share nothing with connections. When a
connection, even one that is off, also names their room, `/say`,
`/react`, and `/recent` are refused there, so that they cannot get around
its grants.

## Alternatives considered

- **Different croffle bots per channel of one platform bot.** Proposed
  first and rejected by the owner: people would talk to one name and
  reach different bots.
- **The bot's normal chat turn for outside messages,** limited by the
  sender's rights. Not chosen: in a shared thread one person's earlier
  text would run with another person's rights, and a prompt injection
  would only have to get past rules, not past missing tools.
- **A model that decides whether or where to answer.** Not chosen: it
  costs a call per message, cannot be tested in Settings, and can be
  talked into answering.
- **User slash commands on the platform.** Not chosen; 0023 already moved
  commands from the user to the agent.
- **Vendor shells or a separate command-line tool for the agent.** Not
  chosen: the owner pointed to the existing internal commands, and those
  already pass the engine's checks.
- **A relay for webhooks run by croffle.** Not possible under 0001.
- **`CROFFLE_ALLOW_PUBLIC=1` for webhooks.** Not chosen: it opens every
  route to the internet for the sake of one.
- **Moving the M5 rooms into connections automatically.** Not chosen: a
  room without an allowed user list has no safe translation.

## Consequences

- Whoever is on a connection's list can spend the owner bot's AI account,
  up to the limit per minute.
- Their messages, and the quoted ones around them, go to that bot's AI
  vendor. People in the room may not expect that; croffle does not tell
  them.
- A bot in Discord or Slack is less than the same bot in the app: it has
  its name and the connection's instructions, not its character or memory.
  Whoever wants it to sound the same has to say so in the instructions.
- Quoting is not a defense against prompt injection. What bounds the harm
  is that the run has no tools and its answer has one fixed destination.
  It can still say something wrong or rude in public.
- A bot's posts from the app run with its normal tools. With automatic
  approval, a bot steered by something it read elsewhere can post to
  every room it was granted.
- The engine's one secret key now protects MCP sign-ins, integration keys,
  and channel secrets; losing it loses all three.
- Two genuine webhook events with the same content count as one; a sender
  that needs both has to include something that differs, such as a time.
- As with M5, only one engine may run a connection.
- Not verified: no real Discord, Slack, or webhook sender was used. The
  adapters follow the public protocol documentation.

## Open questions

- Whether this ADR is accepted, and which of its defaults the owner wants
  changed, receive-only and mention-only above all.
- Whether trusted people should ever be able to use tools from outside,
  and how approvals would reach them.
- Whether `CROFFLE_PUBLIC_HOOKS` stays as drafted.
- Whether webhooks need filters by event, and signature formats other
  than GitHub's.
- Whether the result of a webhook may be posted to a channel.
- When the M5 variables are retired, and Telegram as a connection.
- Editing and deleting messages, attachments, and buttons.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
