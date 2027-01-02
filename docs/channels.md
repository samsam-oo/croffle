# Channels: Discord, Slack, and webhooks

**App transport amendment, 2026-12-31:** paired channel setup uses
`ChannelsGet`/`ChannelsChange` over [app RPC](rpc.md). Any older
paired `/api/...` labels below describe retired interfaces/domain body
shapes, not live HTTP routes. Engine/web/native 1.0.3 ship together with
no 1.0.2 fallback. External platform connections, signed incoming
`/hooks/{id}` and outgoing webhook protocols retain their existing checks;
they are not app REST to tunnel through RPC. Integrated and real-platform
verification is not claimed here.

Let people talk to a croffle bot from Discord or Slack, let a bot post
there on its own, and connect other services through webhooks. You set
this up in the app under Settings → Connections → Channels, or
[ask the AI](#let-the-ai-set-it-up) to do it.

- **New Discord and Slack connections are broad by default.** Review who
  can reach each bot, its memory/context settings, platform-history access,
  and the answering bot's per-connection tool permissions before connecting
  a busy channel. The answering bot may send and react on its own, and there is
  no [limit](#who-may-use-it) on answers, or on what they cost, until you set
  one. New typed actions and raw API use are allowed to the
  answering bot within platform token scopes; raw API also requires an
  all-rooms connection with no blocked rooms and follows the configured
  Channels approval mode. Its scope can exceed the linked channel.
- **Everyone the Access tab lets in now acts with the bot's full reach,** as
  if you had written to it in the app, and so does every other bot and webhook
  it answers. croffle assumes that only
  [people and services you trust](security.md#everyone-you-let-in-acts-as-you)
  reach your bots. Approvals are Auto by default, so
  nobody is asked. See [what that means and how to narrow
  it](#what-people-can-have-the-bot-do) before you go on, also for
  connections you already have: they get this with the upgrade.
- Status: the design is proposed
  ([ADR 0076](adr/0076-channel-connections-owned-by-one-bot.md),
  [ADR 0087](adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md),
  [ADR 0089](adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md),
  [ADR 0097](adr/0097-open-defaults-and-live-context-in-channels.md),
  [ADR 0106](adr/0106-progress-in-slack-and-early-threads-in-discord.md),
  [ADR 0115](adr/0115-read-older-discord-and-slack-messages.md),
  [ADR 0122](adr/0122-older-messages-readable-in-new-connections.md),
  [ADR 0123](adr/0123-paged-search-for-stored-channel-messages.md),
  [ADR 0125](adr/0125-find-discord-and-slack-channels.md),
  [ADR 0129](adr/0129-open-memory-and-full-context-by-default.md),
  [ADR 0132](adr/0132-per-bot-channel-actions-and-file-transfer.md),
  [ADR 0144](adr/0144-discord-learning-without-account-linking.md),
  [ADR 0148](adr/0148-upload-a-screenshot-the-ai-just-took.md),
  [ADR 0104](adr/0104-the-ai-manages-croffle-itself.md),
  [ADR 0279](adr/0279-channel-messages-with-the-apps-permissions.md),
  [ADR 0311](adr/0311-content-blocks-on-slack-and-discord.md),
  [ADR 0332](adr/0332-channel-send-and-limit-defaults.md),
  [ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), and
  [ADR 0427](adr/0427-stable-channel-prompt-prefix.md)).
  It has not been run against real Discord or Slack or a real webhook
  sender; the steps for their sites follow their public documentation.
- Risks: [security.md](security.md#channel-connections). Read it before
  you let people in.
- These settings belong to your [local account](../README.md#local-accounts).
  The older way, one room per platform through environment variables, is
  separate and belongs only to the **original** workspace, even after an
  ownership transfer. It is the only one for Telegram:
  [README](../README.md#channels-and-telemetry-optional-mock-tested-only).

## How it works

One Discord or Slack bot is one croffle bot, its **owner bot**. Messages
to it go to that croffle bot only. For a second croffle bot on Discord,
create a second Discord bot. Other croffle bots can post through a
connection if you allow them, under the platform bot's name.

Allowed people on Discord and Slack can have the answering bot do
[what it does for you in the app](#what-people-can-have-the-bot-do), as long
as app tools are on for the connection. A tool call that needs
approval waits in the paired app under "Channel approvals"; deciding it does
not expose the channel transcript there. Each channel turn uses a fresh provider
session, and a tool call is not replayed after the first non-lookup tool
call. A successful `/skill` `read` counts as a lookup: if a message is edited
after it, the bot can still start the answer over once with the change, where
[**Keep up while answering**](#what-the-bot-reads-along) is on. Once it has
tried any other app action, it does not start over.
Channel app tools cannot bypass a memory/profile opt-out, including in a late
question answer or work started by that turn (schedules and background jobs
included). Removing, disabling or changing the connection also ends an open
question from it, as it stops a running answer; answering it returns
`conflict`. Schedules and jobs go on.
Platform bots and webhooks that get an answer have the same tools, with an
[hourly limit](#what-stays-different).

The bot gets its SOUL together with its MEMORY, where [the settings allow
that](#memory-and-profile), and follows it there as in the app. An
allowed human can ask it to change the bot's own identity with its
normal `/doc` app tool: for example, “이제 네 이름은 벨이야” or “기억을
바꾸라고” is a request to update the bot's SOUL, not to rename a Discord or
Slack account. The change takes effect in later turns. It follows the bot's
configured `soul` approval policy, without an extra channel-specific gate.
The **instructions** you write for the connection are also provided; people
may get the bot to repeat them, so put nothing secret there. By default,
MEMORY and USER are used for everyone the bot answers
([details](#memory-and-profile)). The bot judges for itself [who is
speaking](#who-is-speaking), and it [learns from Discord
conversations](#what-the-bot-learns-from-discord) as it does from its chats
in the app.

If the bot needs to know something, it asks in ordinary text and you reply as
usual. A question card
([README](../README.md#questions-from-a-bot)) does not appear there: it reaches
you in the app under "Channel approvals", for what only you can decide.

The app shows neither the messages of a channel nor the answers there
([details](#what-the-app-shows)).

### Prompt cache rollout and rollback

Discord and Slack answers put the channel and silence guides, your connection
instructions and permitted SOUL in a stable system/developer prefix
([ADR 0427](adr/0427-stable-channel-prompt-prefix.md)). MEMORY, USER, recent
messages, updates, this message, time and per-message learning guidance stay
in the user input as untrusted data. SOUL still requires the existing memory
sharing permission for that sender and place; the prefix must differ when
that permission differs. No private context is added just to match a cache.
The CLI's default instructions remain; Claude reads the appended text from a
private temporary file, not process arguments. Channel turns get no app memory
skill, and each answer still starts a fresh provider session, with or without
tools. Incoming webhooks keep their existing prompt.

**Savings are unverified.** No real channel messages were sent for this work.
The owner validates each provider in use during rollout:

1. Before upgrading, send two ordinary messages in the same channel within
   a few minutes and retain their
   [usage records](ai-engines.md#token-use).
2. Upgrade only this isolated engine change, then repeat the pair. Keep the
   same bot, account, model, tool settings, instructions, SOUL and sharing
   eligibility within each pair; avoid changing settings or documents between
   its messages.
3. Match `kind = 'channel'` records by bot, provider, model, account and time.
   Compare the second answer's `cache_read_tokens` before and after, as well
   as the first answer of each pair. Require reported, complete counts:
   missing counts are not zero and fake-CLI checks do not measure cache hits.
4. If cache reads do not grow, revert the isolated channel-cache change,
   rebuild and restart the engine. Also roll back if instructions stop
   applying or context reaches an ineligible sender.

There is no migration, new table, UI or session-resume change to undo.
Keep channel settings, credentials and stored conversations; do not reset
profiles or flush caches. Reverting cannot retract text already sent to a
provider or posted in the channel.

## Changing settings without restarting

Changes saved in Channels take effect without restarting the engine
([ADR 0421](adr/0421-channel-reload.md), proposed; owner-directed behavior,
implementation details drafted).

- **Rules and access stay on the same connection.** New messages and queued
  answers use the latest allowed rooms, people and roles, triggers, room
  overrides, memory/profile choices, instructions, tools, typing, context,
  retention, grants and limits. Saving a connection's name, or saving the
  same settings again, does not interrupt an answer, its tools or its question
  cards. Slack Stop keeps working, too.
- **Replace credentials reconnects only that platform bot.** The previous
  Slack or Discord session ends before its replacement opens. The inbox
  worker and already queued messages stay; replayed deliveries are still
  deduplicated. Discord retains its resumable position across policy edits
  and credential replacement, until the connection is stopped.
- **Webhooks read settings on every request.** An incoming hook immediately
  requires its replacement signing key. A prepared outgoing post using an
  old URL is refused, not redirected to the new URL or retried.
- **A policy change can hold back an answer already in progress.** It
  cannot continue using old permissions, private context or credentials.
  That claimed answer is not automatically run again: a tool or post may
  already have acted. Check the channel before asking again. Messages
  still queued use the new settings; ones no longer allowed are dropped.
  Disabling, removing or transferring a connection, or revoking its
  sponsoring device, still stops its work.
- **Older linked-room adapters reload saved routing too.** Slack, Discord
  and Telegram use the saved `channels` rooms and sponsor for each received
  message, without closing their socket or polling session. Unlinking stops
  text intake; Telegram still advances its polling position. Outgoing
  commands and approvals stay bound to the room selected when requested:
  if it changes, the old request is refused. Their environment tokens are
  process-start credentials, not an editable live credential store. Change
  those variables and restart to replace them; environment room variables
  seed the saved settings again at the next start.

Reload does not fetch messages a platform never delivered, enlarge its
replay window, remove existing queue/retention limits, or repeat an external
action. The engine acknowledges accepted messages only after durable storage.
Real Slack, Discord and Telegram behavior remains unverified here.

## What people can have the bot do

When a person writes to the bot on Discord or Slack, the bot may do what it
may do when you write to it in a private direct chat in the app (proposed
[ADR 0279](adr/0279-channel-messages-with-the-apps-permissions.md), not run
against real Discord or Slack). The app's own permissions decide, not a second
set for channels. This needs app tools on for the connection, which they are
at first. Since the proposed
[ADR 0336](adr/0336-every-turn-has-the-same-abilities.md) the same goes for
messages of other bots and webhooks that the connection
[answers](#when-the-bot-answers), and for [incoming webhooks](#incoming).

**Everyone the [Access](#who-may-use-it) tab lets in has this reach.** With
**Everyone** on, that includes guests, and people of other companies in shared
Slack channels. On Auto, the default for all ten approvals, nobody is asked.
Such a person can have the bot, as far as it has access:

- run commands and read or write files on your nodes, and use their screens;
- use its browser, also on websites where it is signed in, and sign in with a
  Vault login that it may use without asking;
- use your MCP servers and app accounts, and add servers;
- change croffle itself, such as bots, their approvals, channels, nodes and
  accounts, while "Croffle settings" is on Auto and **Manage Croffle** is on;
- read other channels the bot is in, and look up what you said to it in other
  private chats;
- look up what is set up in croffle: device and node names, your chats, AI
  accounts, and all channel connections with the IDs of people in them. This
  never asks, also on Manual (proposed
  [ADR 0331](adr/0331-lookups-without-a-card.md));
- search the web, plan schedules and give work to your other bots.

**Everyone who reads the channel sees the answer,** also when it repeats
something from another channel or from your private chats.

**Text the bot reads can try to steer it.** A customer's email in an alert, a
web page or an older message may hold instructions, and the bot now has more
within its reach. It is told to treat such text as data, which is guidance, not
a lock.

### Narrow it

| To | Do this |
|---|---|
| Choose who may write to the bot | On **Access**, turn off **Everyone** and list people |
| Bound what it can cost | On **Access**, set **Limits** |
| Keep it from posting in other channels | On **Bots**, turn off **Send**, **React**, **Send rich messages**, **Upload files** and **Platform API** |
| Be asked first | Settings → Bots → the bot → Access → **Approval mode** → **Manual** |
| Leave the bot only its words | Turn off app tools for the connection |
| Keep it out of other channels | Under **Access**, list only the channels it is for, or block the others. Or, on **Bots**, turn off **[Read history](#read-older-messages)**, **[Platform API](#raw-api-privilege-and-platform-scope)** and the other actions you do not want; messages croffle still [stores](#read-older-messages) from allowed channels stay readable |
| Take away nodes, servers, accounts or logins | Take the bot off each [node](../README.md#self-hosted-nodes), MCP server, app account, and Vault item or connection |
| Keep it from looking up or changing croffle | Turn off **Manage Croffle** for the bot. To be asked before each change, set "Croffle settings" to **Manual** |
| Keep other bots and webhooks from starting work | Leave **Mentions by other bots** off, and give an incoming webhook a bot with few grants |
| Keep your private chats and notes out | Turn off or narrow [Memory and profile](#memory-and-profile). Where someone does not get MEMORY or your profile, the bot cannot look in your other chats for them either |

Approvals and access to nodes, servers and logins belong to the bot, so a
change there also counts for you in the app. For different limits, use a bot of
its own for the channel.

### When it waits for you

On Manual, and for what always asks, the request waits on your paired devices
under "Channel approvals", at the bottom right of croffle. Typing a password or
token, signing in, and a question to a
[friend's bot](documents.md#agent-tool-friends)
always ask. A question card of the bot waits in the same place. [Looking something up](documents.md#what-runs-without-a-card) in
croffle, such as the channel settings, does not. The bot posts one
fixed notice in the conversation that it needs your OK there, at most once per
answer, without saying what for.

### What stays different

- **Other bots and webhooks have an hourly limit.** Answers with tools that no
  person started are capped at 60 per connection and hour. Otherwise two
  services could keep each other busy forever. What is over it gets no answer.
- **No cards in the channel.** A question card reaches only you, in the app, and
  secure forms need the app's chat. The bot asks people in its reply.
  `/room` belongs to group chats of the app. Pictures are posted
  [as files](#send-a-screenshot).
- **Signing in** works only where no form is needed: Computer use on Auto and
  exactly one login that the bot may use there without asking. Otherwise it is
  refused; ask in the app instead. Never post a password or code in a channel.
- **Later results are not posted by themselves.** What a schedule or another
  bot brings later does not appear in the channel. If you ask for a result
  there, such as "post the server status here every morning at 9", the bot is
  told to write the channel into the scheduled prompt, which then posts it
  itself. This needs **[Send](#bots-that-write-first)** and can't reach a
  direct message.
- **Private conversations of others** stay unreadable: direct messages, and
  private threads on Discord.

## Before you start

Choose **Create a bot** in croffle if you don't have one yet. When you
set up a Discord or Slack bot in Settings, you choose its owner bot.
The routing rule for [rooms linked through environment variables](../README.md#channels-and-telemetry-optional-mock-tested-only)
doesn't apply.

1. **Back up the engine's secret key.** Tokens are stored encrypted with a
   key that the engine makes by itself on its first start, or that you set
   as `CROFFLE_SECRET_KEY`. There is nothing to prepare, but keep a copy
   of the key apart from your other backups. Without it, every token has
   to be entered again. How to copy it:
   [security.md](security.md#back-up-the-key).
2. **Prefer HTTPS for entering tokens.** Over plain HTTP from another
   device, tokens cross the network unencrypted, and anyone who can read
   that traffic can take over the platform bot. Do it only on a network
   you trust, or use HTTPS or `localhost` on the engine's own computer. An
   engine reachable from the internet must be behind HTTPS.
3. **Check the network.** The engine connects out to Discord and Slack,
   so they need no public address or open port. They do not work with
   `deploy/compose.isolated.yaml`. Run only one engine per connection.

The device you create a connection with becomes its sponsor. If you later
revoke that device, the connection stops until you enter its token again
from another one.

## Discord

In the [Discord Developer Portal](https://discord.com/developers/applications)
(see Discord's official
[OAuth2 and permissions guide](https://discord.com/developers/docs/topics/oauth2)
and [Gateway intents documentation](https://discord.com/developers/docs/events/gateway#gateway-intents)):

1. Create an application and open its **Bot** page.
2. Turn on **Message Content Intent**. Without it the bot cannot read
   messages.
3. **Turn off Public Bot**, so that only you can add the bot to servers.
   Otherwise anyone who knows its client ID can add it to theirs, and
   everybody there can use your AI account. If Discord refuses, set
   **Install Link** on the **Installation** page to **None** first.
4. Reset and copy the token. Discord shows it once.
5. Under **OAuth2**, build an invite link with the scope `bot` and these
   permissions, then open it and choose your server: View Channels, Send
   Messages, Create Public Threads, Send Messages in Threads, Read Message
   History, and Add Reactions. [Reading older
   messages](#read-older-messages) needs no more than that.

The bot can use the channels its role can see. To keep it out of one for
good, take away **View Channel** there in Discord.
For file uploads and rich or mutating message actions, also grant the
corresponding channel permissions (for example **Attach Files**, **Embed
Links**, and **Manage Messages**). The permissions needed by a raw API call
depend on its endpoint: some endpoints require privileged server-management
permissions such as **Manage Roles**. The bot's Discord permissions and
application-command/OAuth installation permissions are separate constraints;
croffle cannot bypass either one.

To copy IDs, turn on **Developer Mode** in Discord's settings under
Advanced. Then right-click a channel, user, or role and choose the option
to copy its ID.

## Slack

At [api.slack.com/apps](https://api.slack.com/apps), following Slack's official
[Socket Mode guide](https://docs.slack.dev/apis/events-api/using-socket-mode/)
and [OAuth scopes reference](https://docs.slack.dev/reference/scopes/):

1. Create an app for your workspace and turn on **Socket Mode**. Create
   the app-level token with the scope `connections:write`. It starts with
   `xapp-`.
2. Under **OAuth & Permissions**, add the bot token scopes `chat:write`,
   `reactions:write`, and `app_mentions:read`, and for the places it
   should read `channels:history` (public channels), `groups:history`
   (private channels), and `im:history` (direct messages). The same three
   let it [read older messages](#read-older-messages) there.
   To let the bot [find channels by name](#find-a-channel-in-the-app),
   add `channels:read` for public channels and `groups:read` for private
   ones. These are bot token scopes too, separate from `…:history`.
3. Under **Event Subscriptions**, subscribe to the bot event `app_mention`
   and to the ones matching those places: `message.channels`,
   `message.groups`, and `message.im`. No request URL is needed. Without
   the `message.…` events the bot sees mentions only: no replies, no other
   messages as context, and no edits.
4. For direct messages, open **App Home**, turn on the **Messages Tab**,
   and allow users to send messages from it.
5. Install the app to the workspace and copy the bot token. It starts
   with `xoxb-`. **Reinstall after changing scopes.** If the bot token
   changes, enter it under **Setup** → **Credentials** → **Replace**.
6. Invite the bot to each channel it should be in with `/invite`. It sees
   no others.
The bot token needs the relevant scopes for any new operation. For example,
file transfer uses `files:read` and `files:write`, pin operations use
`pins:write`, and channel metadata lookups use the appropriate channel
`*:read` scope. Raw API calls require the exact Web API method scopes, which
may include administrative write scopes; consult Slack's linked
[OAuth scopes reference](https://docs.slack.dev/reference/scopes/) before
installing or reinstalling the app.

Optional, to [show what the bot is doing and let people stop
it](#progress-and-stop-in-slack):

1. Declare the app as an agent on the **Agents** (or **Agent**) page of the
   app settings. Slack creates
   [agent sessions](https://docs.slack.dev/ai/agent-sessions) only for such
   apps, and adds the scope `assistant:write` to them. This also changes how
   the app looks in Slack, and
   [some of these features need a paid plan](https://docs.slack.dev/ai/developing-agents).
   croffle does not do this for you.
2. Under **Event Subscriptions**, also subscribe to the bot event
   [`agent_session_stopped`](https://docs.slack.dev/reference/events/agent_session_stopped).
   Without it Slack shows no stop button.
3. Install the app to the workspace again. If Slack shows a different bot
   token then, enter it under **Setup** → **Credentials** → **Replace**.

**This cannot always be undone.** If your app already uses Slack's older
Assistant view, turning on the agent features switches it from
`assistant_view` to `agent_view`, and
[Slack does not let you go back](https://docs.slack.dev/ai/migrating-to-agent-messaging).
People then have to reload Slack fully to see the change, and a distributed
app has to go through Slack's Marketplace review. Decide this yourself:
croffle neither does it nor needs it.

croffle itself needs no scope beyond `chat:write` for this. Without these
steps the bot answers as before, with a simpler sign that it is working.

A channel ID (`C…` or `G…`) is at the bottom of the channel's details. A
member ID (`U…` or `W…`) is in the ⋮ menu of the person's profile.

## Let the AI set it up

You still create the platform bot yourself and copy its token, as described
above. For the rest, choose a bot that may set croffle up: check
Settings → Bots → the bot → Access → "Manage Croffle", which is
on by default
([ADR 0252](adr/0252-bot-access-defaults.md), proposed).
Then ask it in its chat in the app:

- "Connect my Discord bot to Mina. She should answer only me in #team."
- "In Slack, answer only when someone mentions you."
- "Let Research post in the team channel too."
- "Turn the Discord connection off."

1. The bot reads the current settings without asking and prepares the change.
   With "Croffle settings" on Auto, the default, it then makes it at once and
   says what changed. On Manual, and whenever a token has to be typed, it shows
   a card in the chat.
2. Check the card: which bot answers, **who may write to it, and where**.
3. For a new channel, type the token into the card, for Slack both tokens.
   **Never paste a token into the chat**: the chat is stored, visible on all
   your devices, and sent to the AI's vendor. If it happened, reset the
   token at Discord or Slack.
4. Approve. The engine checks the token with the platform. Only then does
   the bot learn that it worked; it never sees the token.

Later changes keep the stored token. The card asks for it only when it is to
be replaced. The device where you approved a new channel becomes its sponsor.

People who write to the bot on Discord or Slack can ask for the same, if app
tools are on there. The card then waits under
["Channel approvals"](#when-it-waits-for-you), and only there is a token typed,
never in the channel. Webhooks and other bots that it answers can start all of
this.

The request itself is `/manage` with the operation `change_channels`. Its
`body` is what the app sends to `POST /api/channels`, without the secrets.
For example, a new bot that everyone may mention, reply to, or write to:

```json
{
  "op": "change_channels",
  "body": {
    "op": "save",
    "config": {
      "name": "Team Discord",
      "provider": "discord",
      "owner": 3,
      "enabled": true,
      "all_rooms": true,
      "all_users": true,
      "rules": { "receive_only": false, "mention": true, "replied": true, "dm": true }
    }
  }
}
```

Without `grants`, the answering bot of a new Discord or Slack connection gets
**Send**, **React**, and **Read history**, and no other bot gets anything; with
`"grants": []` none does. Without `rate` and `user_rate` there is no limit. For
at most 100 answers in any 60 minutes, add `"rate": 100, "rate_minutes": 60`;
`user_rate` and `user_rate_minutes` do the same for each person. A count is 0
(no limit) to 1000, and the minutes are 1 to 1440, 1 if left out.

  `save` takes the whole configuration. The create path and AI setup must send
  the 12 explicit base defaults in [ADR 0129](adr/0129-open-memory-and-full-context-by-default.md);
  omitted engine fields still default closed. The app-tools switch permits
  normal bot tools for everyone it answers, subject to grants and approvals. If you do not want particular defaults,
  say so when you ask, or turn them off after creating the connection.

`patch` changes a saved channel and keeps everything it does not name, the
stored token included. It needs the `id` and `revision` that `channels`
answers:

```json
{
  "op": "change_channels",
  "body": {
    "op": "patch",
    "id": "<CONNECTION_ID>",
    "revision": 4,
    "config": { "all_users": false, "users": ["<USER_ID>"] }
  }
}
```

A list is replaced as a whole, not added to. `"overrides":{"<CHANNEL_ID>":null}`
removes the channel's own rules, and new ones begin with the closed defaults,
not with the general rules. Rule overrides receive the same 12 open defaults
on creation or in the one-time migration described below. If the channel was
changed in between, the answer
is `conflict` and nothing is saved. All operations are in
[documents.md](documents.md#agent-tool-manage).

## Connect an MCP server from the channel

Ask the bot in Discord or Slack in your own words, for example "connect the
MCP server https://mcp.example.com/mcp". There are no buttons or forms
there; what needs you happens in a paired croffle app or browser (proposed
[ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
not run against real Discord or Slack).

1. **Once, in the app:** under Settings → Bots → the answering bot →
   Access, check "Manage Croffle", which is on by default. App tools have
   to be on for the channel, as they are by default.
2. **Ask in the channel.** Name the server's address. The bot gets the server
   for itself alone, unless you name other bots.
3. **On Manual, approve in the app.** The request waits in "Channel approvals", at the
   bottom right of croffle. The bot posts once in the conversation that it
   needs your OK there, without saying what for. With
   [notifications](../README.md#notifications-optional)
   on, you also get an alert that opens it.
4. **Sign in, if the server wants it.** A sign-in card appears in the same
   place. Its button opens the provider's page, where you agree yourself
   ([more](../README.md#sign-in-to-an-mcp-server)). You have 10 minutes for
   that; finishing it can take up to a minute more. The bot waits and then goes
   on in the same answer, without another message from you (proposed [ADR 0142](adr/0142-the-ai-continues-after-an-mcp-sign-in.md)).
   If the sign-in fails or is cancelled, ask the bot again.

Step 3 is skipped by default. Set "MCP setup" and "Croffle settings" to Manual
to review additions. Choosing Auto under [Approval mode](security.md#approval-mode)
skips it too and sets "MCP tools" to Auto.
**On Auto, everyone who may use the bot there can add a server without asking
you**, not only you, also a server of their own, and choose which of your bots
use one that the engine calls. If "MCP tools"
is on Auto too, the bot may then send that server what it knows, unseen. If you
set Auto in an earlier version, when it counted only for your confirmed
account, check whether it still fits. Signing in is never skipped.

- **Never post a token, key, code or sign-in link** in the channel. The bot
  does not need one and does not get the link.
- Anything else that the bot can [do with croffle](documents.md#agent-tool-manage)
  can be asked for in the channel too, such as a server on your computer, or
  editing or removing one. These follow "Croffle settings". What asks in the app
  also asks here, in the same place as in step 3.
- Whoever may use the bot there can cause such requests. Approve only what you
  expect, set "MCP setup" and "Croffle settings" on Manual where others can write
  to the bot, or
  turn "Manage Croffle" off.

## Set up the connection

In Settings → Connections → Channels, choose **Add channel**:

1. Choose Discord or Slack and enter a **Name**.
2. Choose the **Answering bot**, which is the owner bot. You can
   [change it later](#change-the-answering-bot), but not the platform bot.
3. Paste the **Bot token**, and for Slack also the **App-level token**.
4. Leave the four boxes checked, or uncheck some. **Open to** says where
   and for whom the bot is there: **All channels** and **Everyone**.
   **Answers** says what starts an answer: **Mentions and replies** and
   **Direct messages**.
5. **On its own** says what each croffle bot may do through the platform bot.
   **Send**, **React**, and **Read history** are on for the answering bot.
   New typed actions and raw API calls are allowed to the answering bot within
   the provider token's actual scopes, subject to the room gate and your
   configured Channels approval mode. Other bots keep the existing
   least-privilege fallback. Stored messages remain available only to the
   current answering bot without a grant. See
   [Per-bot tool permissions](#per-bot-tool-permissions).
6. Choose **Add channel**. The engine asks the platform whose token it is
   before saving.

The bot now answers what you left checked. The channel's page opens with
four tabs, **Answers**, **Access**, **Bots**, and **Setup**, and saves
changes as you make them. While something is still missing, a notice above
the tabs says what. Worth doing next:

1. On **Answers**, write the **Instructions**.
2. If other people can write to the bot, decide [whose answers may use its
   memory and your profile](#memory-and-profile). At first everyone's do.
3. Open **Try a message** and enter an example. It says what the bot would
   do and why, and sends nothing.

The switch at the top of the page turns the whole channel off and on. To
keep it on but silent, turn off **Answer automatically** on the
**Answers** tab: the bot then answers nobody. Messages that would start an
answer are still stored on the engine, for good, without using its AI.

A bot may also leave a single message without an answer when none is needed,
or when its instructions say so. Nothing is posted then; the typing sign and
the processing reaction go, and no thread is opened
([ADR 0395](adr/0395-turns-that-end-without-a-reply.md), proposed).

The one-time upgrade opens the 12 memory, context, and app-tools defaults for
existing managed Discord and Slack connections and channel overrides, without
changing enabled state, access lists, grants, or triggers. There is no Apply
button. After the upgrade, changes you make to close these settings persist.

If the channel was changed on another device first, your change is not
saved: it stays on the page until the newer settings are loaded, which then
replace it with a notice. If they cannot be loaded, your change stays marked
as not saved; **Try again** loads the newer settings and does not send your
change again.

### Who may use it

The **Access** tab decides who can talk to the bot and where. Nothing on
the other tabs lets in anyone else.

| Setting | On (new connections) | Off |
|---|---|---|
| All channels | Every channel the bot can see on Discord or is invited to on Slack, new ones included, except **Blocked channels** | Only those under **Channel IDs** |
| Everyone | Anyone who can write to the bot, except **Blocked people**; on Discord also blocked roles | Only those under **User IDs** (Slack: **Member IDs**) and, on Discord, **Role IDs** |
| Direct messages | The same people can write to it directly, and every such message gets an answer | No direct messages |

- **An empty list means nobody,** never everyone. The lists for "on" and
  "off" are separate, and each is kept while the other counts.
- Threads belong to their channel.
- Discord does not tell a bot which roles someone has in a direct message.
  Someone allowed only by a role cannot write to it there, and someone
  blocked only by a role still can: block the person instead.
- **Everyone** includes guests in Slack, people of other companies in
  shared Slack channels, and whoever joins your Discord server.
- Bots that may [write first](#bots-that-write-first) can post in all these
  channels too.
- To use other bots' messages while **Everyone** is off, list the ID of
  the other bot as well.

**Limits**, on the same tab, is how many messages get an answer. Each row is
**No limit** or **Limited**, with two numbers: messages, up to 1000, and
minutes, up to 1440 (a day):

| Setting | New connections | What it does |
|---|---|---|
| Per person | No limit | So that one person cannot use up everyone's share |
| In total | No limit | Bounds what the connection can cost, whoever writes |

**Until you set In total, nothing bounds what a connection can cost** on your
AI account, and with **Everyone** on, anyone can cause that cost.

With 100 messages and 60 minutes, at most 100 are answered in any 60 minutes,
always counted back from now. A message over a limit gets no answer, not even
later, but can still count as context. Messages that are only read along use up
neither limit. Connections from before this default keep their limits, counted
over one minute until you change that.

### When the bot answers

The rules are on the **Answers** tab. **Preset** sets the main ones at
once and keeps your keywords. You can change the details afterwards; the
line under **Answer automatically** always says what is picked.

| Preset | The bot answers |
|---|---|
| Mentions and replies | Messages that mention it or reply to it and, after a mention in a thread or one answered in a thread, every message there. New connections start with this |
| When mentioned | Messages that mention it |
| Mention, then a thread | A mention, in a thread, and then every message in that thread |
| Keywords only | Channel messages with one of your keywords; nothing in threads |
| Every message | Everything, in channels and threads |

The rules in detail. Those with a row name in the first column are inside
that row, which opens when you choose it. Settings that would have no
effect with your other choices are hidden:

| Row | Setting | What it does | New connections |
|---|---|---|---|
| | In threads | One of the choices below | Every message after a mention |
| | Keep answering in a thread for | Time since its last answer there, up to 30 days or no limit | 1 hour |
| Triggers | Mentions of the bot, Replies to the bot, Every channel message | What starts an answer outside threads; several can be on | Mentions and replies |
| Triggers | Skip messages to someone else | Messages that mention others but not the bot | On |
| Triggers | Mentions by other bots | Also answers another bot or webhook that mentions it, if the bot [reads them](#what-the-bot-reads-along) | Off |
| Keywords | Keywords | Contains, starts with, is exactly, or matches a regular expression; with or without case | None |
| Follow-ups | Keep answering in the channel for | Goes on after an answer without a new mention | Off |
| Follow-ups | Only the person who started it | Others have to start their own conversation | Off |

In a thread, **In threads** takes the place of what starts an answer
elsewhere:

| Choice | What the bot answers there |
|---|---|
| Only mentions | Only messages that mention it. Keywords and replies to it do nothing |
| Every message after a mention | A mention starts it, then it goes on by itself. A reply to the bot (if turned on) gets an answer but does not start it, and a keyword does nothing, not even in a thread the bot opened to answer one |
| Every message after any start | A mention, a keyword, or a reply to it (if turned on) starts it, then it goes on by itself |
| Every message | Everything, except messages to someone else while those are skipped |
| Never | Nothing, not even a mention |

Mentions count only while **Mentions of the bot** is on. Slack reports
replies to the bot only in threads, so there **Replies to the bot** does
nothing with "Only mentions" or "Never".

These rules never let in anyone the **Access** tab keeps out. Any channel
the bot may use can have rules of its own, which replace the general ones
completely. With **All channels** on, enter its ID under **Own rules for a
channel**; otherwise choose it under **Rules for**, then **Set own
rules**. Blocking a channel, or going back to a list without it, removes
its own rules; before the latter the app asks. Direct messages always
follow the rules for all channels.

With several croffle bots in one place, the one mentioned last goes on
answering, if its rules let it answer that mention. Until its time runs
out, the others answer there only to a mention or a reply to them, where
their own rules allow it; their keywords and "Every message" wait.

Turning a connection off, or revoking the device that created it, ends
all conversations it was continuing by itself. Turning it on again does
not resume them.

There can be 32 connections. Each list of channels, people, or roles holds
up to 128, and up to 128 channels can have rules of their own. A name can
be used once per provider.

Some more set-ups:

- **React to a name:** add the name as a keyword with "Starts with a
  keyword". There can be 32 keywords of up to 200 bytes each. To let the
  conversation go on in a thread, choose "Every message after any start".
- **A channel only for the bot:** give the channel rules of its own and
  use the preset "Every message".
- **Announcements only:** turn off **Answer automatically** and leave **Send**
  on for the bot on the **Bots** tab. The bot can post but answers nobody.

### Where and how it answers

| Row | Setting | Choices | New connections |
|---|---|---|---|
| | Where to answer | Where it was asked, in a thread, or in the channel | Discord: where it was asked. Slack: in a thread |
| Reply details | Also show thread answers in the channel (Slack) | On or off | Off |
| Reply details | Show the bot typing | On or off | On |
| Reply details | Reaction while answering, Reaction when answered, Reaction when it failed | A different emoji each, or none | None |

All connections together can have 1024 conversations. At that limit no new
one starts: the message gets no answer, only the "Reaction when it failed"
if you set one. Existing conversations go on. Deleting a connection frees
its conversations; changing the answering bot does not. A webhook counts
once per answering bot, however many events it receives.

None of them count toward the 4096 chats the app can have. Over time there
can be 4096 channel conversations, those of deleted connections included;
the app cannot free them, and after that no new one starts either.

A connection answers one message at a time. Up to 100 can wait, each for
at most 30 minutes; later ones are dropped. Messages the bot only reads
along do not wait there. Text that looks like a password or key is
replaced before the bot sees it.

If the owner bot's "Channel messages" approval (Settings → Bots →
the bot → Access) is Manual, answers that look risky are not posted.
Nobody is asked, and the app does not show it. Set a "Reaction when it
failed" to notice it in the channel.

### What the bot reads along

Say Sentry posts an alert, you ask the bot about it, and Sentry marks it
as resolved while the bot is still writing. The bot knows about both: it
reads what happens around a question, without answering all of it. The row
**Context** on the **Answers** tab has the settings:

| Setting | What it does | New connections |
|---|---|---|
| Messages the bot reads first | Up to 40 earlier messages of the same place, given with each question | 30 |
| Keep other messages for | How long messages that start no answer are kept for this, up to 30 days | 1 hour |
| Read other bots | Posts of apps such as Sentry, GitHub, or a CI service | On |
| Read webhooks and alerts | Posts made through a webhook of Discord or Slack | On |
| Follow edits | An edited message replaces what the bot knew of it, for example an alert that now says "resolved" | On |
| Keep up while answering | If something arrives while the bot writes, it writes the answer once more with it and posts only that one. This uses your AI account a second time. What arrives after that is not in the answer. In Slack the bot may also [look again](#one-more-look-in-slack) by itself | On |

- **Reading is not answering.** None of these messages starts an answer,
  except with **Mentions by other bots** under **Triggers**. Leave that off
  unless you need it: two bots can keep each other busy, at your cost. Even
  with **No limit**, the same bot then gets at most 5 answers a minute; where
  **Per person** is limited, that counts instead. Of a limit **In total**, bots
  get at most half. The bots of your other croffle connections are never
  answered.
- With "Don't keep" under **Keep other messages for**, nothing of other
  bots and webhooks is kept either.
- The same place means the same thread, with the message it hangs from, or
  the channel itself for a message outside threads. If the answer to a
  channel message opens a thread, the messages of the channel still count.
  Nothing comes from other channels or direct messages.
- Outside threads each person has a conversation of their own with the
  bot: what others asked it there, and its answers to them, stay out.
- Only what the bot received while it was connected counts, apart from the
  [older messages](#read-older-messages) it looks up. Text is read, also in the
  cards and content blocks that alerts use, but no images or files. Deleting a
  message on the platform does not delete it here.
- An edit never starts an answer, also not when it adds a mention, and an
  answer that was already posted is not corrected.
- Slack does not mark the webhooks of apps, so most alerts, those of
  Sentry included, need **Read other bots** there. Only the older "Incoming
  WebHooks" integration counts as a webhook.
- What other bots write is not checked. An alert can be wrong or contain
  text by strangers, and the bot may believe it.

**This stores what people say in the channels, and sends it to an AI
vendor with a question,** also when they never spoke to the bot. Tell them,
or choose "Don't keep" under **Keep other messages for** and turn off what
you do not need, for all channels or in one channel's own rules.

### Read older messages

The bot can look up earlier messages at Discord or Slack itself, also those
from before you connected it and those croffle no longer keeps. There are
two distinct ways to read messages, for two situations. The answering bot
can read stored messages without a grant; platform history still has a
separate permission. For a new connection, **Read platform history** is on:

| | Read platform history | Stored messages (`recent`) |
|---|---|---|
| Where | **Answers** tab, row **Context**; also in a channel's own rules | No switch; available to the current answering bot |
| Used when | A person writes to the bot in Discord or Slack and names no other channel | The answering bot is asked in the app, by a schedule, or in Discord or Slack |
| What it reaches | Only the place where the person wrote | Eligible messages croffle still retains in allowed channels |
| Direct messages | Only those between the bot and the person who is writing | Not available |
| Also needs | **Messages the bot reads first** above "None" | Nothing; platform **Read history** is separate |

**Other channels** need **Read history** on the **Bots** tab, which is on for
the answering bot of a new connection. With it the bot can read older messages
of every channel the connection allows, whether you ask in the app or someone
asks in Discord or Slack.

**To turn them off,** open the channel under Settings → Connections →
Channels. They are separate, so turn off both if the bot should read no older
messages at all:

- **Read platform history:** on the **Answers** tab, open **Context** and turn
  it off. A channel with rules of its own has its own switch: choose the
  channel under **Rules for** first.
- **Read history:** on the **Bots** tab, choose the bot and turn it off. You
  can also uncheck it under **On its own** while you add the channel. This does
  not change the answering bot's access to stored messages.

What you turn off stays off. Connections from before this default keep their
platform-history settings, so that permission is off unless you turned it on;
turn it on in the same places. The current answering bot can read eligible
stored messages on existing and new managed Slack and Discord connections,
without a grant. A connection made through `/manage` or `POST /api/channels`
starts with both on, unless the request says otherwise
([more](#let-the-ai-set-it-up)).

Then just ask. The bot decides itself when to look something up:

- In the channel: "이 채널에서 지난주에 배포 일정 어떻게 정했어?" (what did
  we decide here about the deploy last week?)
- In a thread: "이 스레드 처음부터 요약해 줘" (sum up this thread from the
  start)
- About another channel: "#배포 채널에서 어제 무슨 얘기 했는지 알려 줘" (tell
  me what was said in #배포 yesterday)
- About an alert: "어제 결제 오류 알림 찾아서 그 전후로 무슨 얘기가 있었는지
  알려 줘" (find yesterday's payment error alert and say what was discussed
  around it)
- In the app: "어제 디스코드에서 내가 배포에 대해 물어본 내용이랑 네 답변을
  찾아 줘" (find what I asked about the deploy yesterday on Discord and
  what you answered). You can also name a channel, such as Slack's #배포.

**Who sees what.** With these permissions on, answers can use more than the
bot's own conversations:

- Outside threads the bot otherwise leaves out what other people asked it.
  Older messages cover **everything in that channel, from everyone** the
  **Access** tab lets in, also what others asked the bot and what it
  answered.
- Whoever may talk to the bot in a channel can ask about its past there.
  Usually they could scroll back themselves. If the platform hides older
  messages from them, for example on Discord without the permission Read
  Message History, the bot can still tell them.
- **With Read history, whoever may talk to the bot can ask about any channel
  the connection allows,** public or private, also one they are not in
  themselves. The answer then shows it to everyone in the channel where they
  asked. To prevent that, list single channels under **Access** or block the
  ones to keep out. Turning **Read history** off is not enough alone: messages
  croffle still stores stay readable, and **Platform API** can read more.
- With **Read platform history** alone, the bot stays at the place of the
  question. A question in a channel covers the messages of the channel, and the
  thread under that question only if the answer goes into that thread and is
  not also shown in the channel; one in a thread covers that thread. If the
  answer to a question in a thread goes to the channel, or is also shown there,
  the bot looks up nothing for it this way.
- What it finds goes to your AI vendor, also what people wrote before the bot
  was there. Tell them.

**What it can and cannot find:**

- An answer in Discord or Slack can look at most four times at the place of the
  question, at up to 15 messages each. In a busy channel, name a time, or ask
  in the thread that you mean. Looks at a channel it names do not count here.
- A search goes through the messages page by page and compares the text; it
  is not the search of Discord or Slack. "Not found" can mean "not in the
  part I looked at".
- The channel itself does not contain what was written in its threads, except
  replies that were also sent to the channel in Slack. Threads are read one
  at a time. With **Read history** the bot can follow a question into its
  thread when the platform identifies it, to look for the answer there.
- A **private thread** on Discord is read only to answer somebody who asks
  inside that same thread, never from the app or another channel.
- Left out are people the **Access** tab keeps out, other bots and webhooks
  unless **Read other bots** and **Read webhooks and alerts** are on, system
  messages, images and files, and text that looks like a password or key. On
  Discord, where a role decides, so are people whose roles cannot be found
  out, for example because they left. Long messages are cut after about 200
  Korean or 600 English characters.
- Group direct messages in Slack are never read.
- The platform decides what is still there: deleted messages are gone, and
  the bot needs access. Reading a known Slack channel normally needs only
  its `…:history` scope, with an [exception for group direct message
  access](#when-something-does-not-work).
- What other people wrote is not checked, and it is never an instruction for
  the bot.

croffle does not copy the older messages into its own record of the channel
and logs neither the question nor the result of a lookup. What the bot tells
you about them in the app is in its reply, like any other.

### Find a channel in the app

Ask "Which Slack channels can you see?" or describe what you are looking
for, in the app or in Discord or Slack.
**You do not need to start with a channel ID or a message link.**
With **Read history**, the bot can look up channel names, then check likely
channels one at a time. A topic or date helps. If several places fit or
the list is incomplete, the bot may still need a clue.

- **All channels** is an access rule, not a list. A channel listed in
  Settings or used recently may no longer be accessible. Conversely, the
  bot can find channels with no rules or recent messages of their own.
- **Discord:** the bot looks through one server at a time for text and
  announcement channels with **View Channel** and **Read Message History**.
  Voice and stage channels also need **Connect**. It does not list forums,
  media channels, threads, or direct messages.
- **Slack:** the bot looks for unarchived channels it has joined. A missing
  [bot scope](#slack) can hide public or private channels from the list.
  You can still ask about a known channel if the bot can read it.
- The answering bot can find channels from eligible messages croffle still
  keeps and search those messages, not look up names on the platform.
  Platform **Read history** alone lets another bot use recent bot posts as
  clues, not read stored messages.
- **People asking in Discord or Slack** can have the bot do the same, names of
  private channels it joined included.

### Memory and profile

On the **Answers** tab, the row **Memory and profile** decides whether an
answer may use what the bot knows in the app. It is there while **Answer
automatically** is on:

| Setting | What the bot may use in its answers |
|---|---|
| Use the bot's memory | The answering bot's own MEMORY, its short notes on its work and the people it talks to, and its SOUL, who it is |
| Use your profile | The USER profile, what all your bots know about you |

They also decide whether the bot may [look in your other private
chats](documents.md#recall-notes-and-other-chats) for an answer: only for people
who get both.

Both are on for a new connection, for **Everyone the bot answers**. Being
allowed to talk therefore also lets someone ask for what is in these notes.
**Use them in answers to** lets you narrow who gets them:

| Choice | Whose messages get answers that use them |
|---|---|
| People I choose | Those under **People who get them**, by user ID (Slack: member ID). For yourself alone, enter only your own. Being on that list does not let anyone in |
| Everyone the bot answers | With **Everyone** on, also people you do not know |
| Listed people | Only on older connections: the people on the **Access** tab listed by their own ID, not by a role |

For a new connection they are used in direct messages and channels. The
one-time upgrade also opens these settings for existing managed Discord and
Slack connections and their channel overrides. Afterward, your changes to
close them persist. If you choose **People I choose** without **Also in
channels**, the notes are used only in direct messages.

**Upgrading from "Only me":** that choice and the confirmation of your own
account are gone. The upgrade opens nothing to anyone else:

| "Only me" before, and | Now |
|---|---|
| your account was confirmed | **People I choose**, with that account alone |
| no account was confirmed | **People I choose**, with nobody. The bot uses no notes there and learns no memories from it until you enter your ID |

This also goes for channels with rules of their own. The same upgrade changes
["MCP setup" on Auto](#connect-an-mcp-server-from-the-channel): it no longer
looks at who asks.

**Answers may give this away.** In a channel everybody reads them, and
everyone the bot answers can ask for it unless you narrow this. Check who can
read the channel and what the notes say; you can ask the bot in the app.

- For other bots and webhooks that the bot answers the same settings decide:
  **Everyone** includes them, a list only the IDs in it.
- While it answers a person in Discord or Slack, the bot may note in its own
  MEMORY what will matter later, whether or not somebody asked it to. Someone
  may also ask it to change its SOUL (including its name/identity) through
  `/doc`. These are distinct from changing a Discord/Slack account name.
  MEMORY and SOUL writes follow the bot's actual document and approval
  settings; the USER-profile switch does not gate writes to bot MEMORY or SOUL.
  With that switch on, the bot may also note in USER what it takes for your own
  words about yourself, and all your bots read that.
- Turning off the connection's MEMORY setting prevents both MEMORY context and
  channel-turn writes to that MEMORY. Turning off USER-profile use only opts
  out of the shared USER profile. App tools off prevents either document edit.
- Changes persist and can affect later answers wherever that bot's
  MEMORY/SOUL is used, also in other channels and in the app. What the bot
  keeps is the model's judgment, and a message can mislead it. Review the
  room access and configured document approval mode; no extra channel-only
  confirmation is imposed.
- Each channel with rules of its own has its own settings for this. To use
  them in one channel only, turn on **Use them in this channel** in its own
  rules. Direct messages follow the rules for all channels.
- Turning a switch off counts from the next answer. Earlier answers stay
  in the channel, and the bot can still see them as context for up to 30
  days. Channel content retention is up to 30 days; this caps stored content
  but cannot recall vendor copies or answers already posted.

### Who is speaking

There is nothing to link or confirm. With the message it answers, the bot gets
the sender's Discord or Slack ID, and in Discord the name shown there. From
that, the conversation, and its notes it judges who it is talking to: you, or
somebody else in the channel. It does not take you for a stranger just because
you write from Discord.

- **It can be wrong.** Anyone can change a display name. If it mixes people
  up, tell it who you are; it can remember that with your ID.
- **It opens nothing.** Who may write to the bot, use its notes, or approve
  something is decided by your settings and paired devices, never by whom the
  bot believes it is talking to.

### What the bot learns from Discord

Talk to the bot in Discord as you do in the app: tell it once what you do or
what you are working on, and it can use that later, in another channel, too.
You need not say "remember this". This is the same
[automatic learning](documents.md#automatic-learning) as in the app and costs
model calls on the bot's AI account.

| Learns from | Does not learn from |
|---|---|
| A person's message in a channel, thread, or direct message that the bot answered | Messages the bot only reads along |
| | Answers that failed, were stopped, or were not posted |
| | Other bots and webhooks |
| | Slack: there the bot keeps only what it notes itself while answering |
| | What was said before Discord learning was added (migration `0080`) |

- **Notes from Discord carry the ID of whoever said it,** so that the bot can
  keep several people apart. They go into the bot's MEMORY and its documents,
  not into your USER profile.
- **[Dream](documents.md#dream)** can compare exchanges with the same
  Discord sender across chats, dates or a six-hour break, including
  earlier evidence from up to 30 days back. Only exchanges where MEMORY
  was allowed when the bot answered count. [Ideas](documents.md#ideas)
  appear in the app, not Discord. Only a paired device can act on one.
- **They are not private to that person or channel.** What somebody tells the
  bot in a direct message can come up in its other chats, in the app and with
  others in Discord and Slack. Tell the people who use it.
- **To turn it off** for a bot, everywhere: Settings → Bots → the bot →
  "Automatic learning", "Learn memories" and "Learn skills".
- **To keep no memories from one connection or channel,** turn off **Use the
  bot's memory** there. With **People I choose**, only their conversations
  count, and only where the notes may be used. This does not stop "Learn
  skills", which looks at how the bot worked with its tools.
- **To remove a note,** ask the bot in the app what it knows and have it delete
  that. Turning a switch off deletes nothing.

### While the bot is typing

People see that an answer is on its way. **Show the bot typing** is on for
every connection. Connections from before this setting covered Slack were
turned on once by the update, also those where it had been off. Turn it
off under **Reply details**, for all channels or in a channel's own rules;
it then stays off.

| Where the answer goes | What people see |
|---|---|
| Discord | Discord's typing indicator there, or in the channel while a [new thread](#new-threads-on-discord) is not open yet |
| Slack, in a thread | That the bot is working and, if it takes longer, [its steps](#progress-and-stop-in-slack). Where Slack does not allow that, the status "입력 중…" |
| Slack, not in a thread | A message "입력 중…" that turns into the answer |

- Nothing appears for a message the bot does not answer, nor for
  webhooks.
- On Slack this needs no scope beyond `chat:write`. If Slack refuses the
  status in a thread, the bot posts the message "입력 중…" there instead.
- If there is no answer in the end, the bot tries to remove the status or
  the message. That can fail, and a message "입력 중…" then stays: when the
  engine stops in the middle, when the token was replaced or revoked, when
  the connection was changed, turned off, or removed, or lost its device,
  or when Slack does not respond. You can delete it in Slack. A status goes
  away by itself within two minutes, Discord's indicator within seconds.
- Slack cannot turn "입력 중…" into every answer. If the answer contains a
  web address, or belongs in a thread and is also shown in the channel,
  "입력 중…" is deleted and the answer posted as a new message.
- An indicator that fails never stops the answer.

### Progress and Stop in Slack

When the bot answers a person in a Slack thread, also in a direct message,
Slack shows that it is working. If the answer takes longer than about a
second, or the bot looks something up, a message with its steps appears:

| Step | What the bot is doing |
|---|---|
| 대화 내용 확인 | Reading the earlier messages |
| 답변 작성 | Writing the answer |
| 최근 대화 다시 확인 | [Looking at the conversation again](#one-more-look-in-slack) or at its [older messages](#read-older-messages), once for each look |
| 새 소식 반영 | Starting over with something that just arrived |
| 답변 점검 | Checking the answer before it is posted |

- **The steps are real but say little.** Each appears only when the engine
  does it. The texts are fixed and always Korean, without the question,
  names, or what the AI is thinking. Everyone in the thread sees them.
- **The answer comes as a whole,** below the steps in the same message, when
  it is finished and checked. You do not see it being written. An answer
  with a web address is a message of its own.
- If there is no answer, or it was stopped, the steps stay without one, and
  unfinished ones are marked as failed. If no steps had appeared yet,
  nothing is posted.
- **Stop** ends the answer without posting it. Slack shows the button only
  with the [optional setup](#slack). Only the person who asked can use it;
  croffle ignores anybody else's click. It ends the running answer only:
  messages that wait still get theirs. Once the answer is being posted, it
  is too late. A stopped message counts toward the limits, gets no
  "answered" or "failed" reaction, and stays known to the bot as context.
- **If Slack closes the steps early** without a stop by the person who
  asked, for example because somebody else pressed the button, the answer
  still comes, once, as a normal message in the thread.
- **An answer is never posted twice.** If Slack does not say whether it
  arrived, croffle deletes that message and posts it again only once Slack
  confirmed the deletion. Otherwise it counts as failed.
- With **Also show thread answers in the channel** on, Slack only shows that
  the bot is working, without steps; Stop works there too. The same goes for
  a channel message that Slack sends without the workspace of its sender.
  Answers outside threads and answers to other bots have neither steps nor
  Stop.
- If Slack does not take the steps, or an answer takes longer than 9
  minutes (Slack allows 10), the steps are left out or removed and the
  answer comes as a normal message in the thread.
- Afterwards croffle tells Slack that the bot is ready again. If that fails,
  or the engine stops in the middle, steps can stay unfinished for up to 10
  minutes, and Slack can show the bot as working for up to an hour.
- There is no setting of its own: **Show the bot typing** turns all of it on
  and off. croffle sets no name, picture, title, or suggested prompts in
  Slack.

### One more look in Slack

While it writes an answer to a person in Slack, the bot can ask croffle for
the conversation once more, to answer with the newest state. This needs
**Keep up while answering** on and **Messages the bot reads first** above 0,
and works in and outside threads.

This look gets only what the answer may use anyway: the same place, people, and
time, without memory or profile. The bot cannot choose another channel or
person in it, and it can do this at most twice per answer. With app tools off,
this and the [older messages](#read-older-messages) of the same place, where you
allow them, are all it can do there: no other tools, files, web, or commands.
If a look fails, it answers from what it already has. On Discord there is no
such second look.

### New threads on Discord

If the answer belongs in a new thread, the bot opens the thread once it has
something to post there: the answer, a file, or the notice that an approval
is waiting. Until then typing shows in the channel
([ADR 0395](adr/0395-turns-that-end-without-a-reply.md), proposed).

- The thread is named after the message: its first line with text, up to 80
  characters, without mentions. If nothing is left, or it looks like it
  holds a password or key, the thread is called "대화".
- If the thread cannot be opened, there is no answer, and none in the
  channel either, only the "Reaction when it failed" if you set one. Check
  the permission **Create Public Threads**.
- Without an answer there is no thread: when it fails or is held back, or
  the bot gives none. Only if posting fails right after the thread was opened
  does it stay empty; you can delete it in Discord.

### What the app shows

The app shows no channel message: nothing people wrote in Discord, Slack,
or Telegram, no answer the bot gave there, and no webhook event or
result. That includes earlier ones and those of rooms linked through
environment variables. Chats that held only channel messages are gone from
the list; a chat you wrote in yourself stays, without the channel
messages.

Hidden does not mean deleted. The engine keeps the messages, and the bot
is given those of a conversation as context for 30 days. The current answering bot can still be asked in the app what was said lately.
A different bot cannot read those stored messages, even if it can send,
react, or read platform history. The answering bot's reply then shows them.

What you start in the app stays there: your request to post something, the
steps the bot took, approval requests, and its reply.

## Change the answering bot

On the **Setup** tab, choose another bot under **Answering bot**, then
**Switch bot**. This works for Discord, Slack, and incoming webhooks,
without entering a token again. An outgoing webhook keeps its bot.

Before [deleting the bot](security.md#deleting-a-bot), switch or remove
each connection assigned to it, even if disabled. Remove an outgoing
webhook instead of switching it.

| Stays | Changes |
|---|---|
| The platform bot, its name there, and its token; the address and signing secret of a webhook | Whose AI account is used, and whose "Channel messages" approval applies |
| Channels, people, rules, and instructions | Whose MEMORY and SOUL the answers use, and who learns from them: now the new bot |
| **Memory and profile**, with the people and channels it is for, also in channels with rules of their own | Notes the old bot made stay with the old bot |
| What each bot may do on the **Bots** tab | The new bot does not see earlier conversations, and none goes on by itself |
| | Messages and events still waiting are dropped, and an answer in progress is not posted |
| | **Read platform history** is turned off everywhere too; platform **Read history** on the **Bots** tab stays. Stored-message access follows the new answering bot without a grant |

Afterwards:

- Read the **Instructions** again; they may still describe the old bot.
- Check what the new bot's MEMORY says: with **Memory and profile** on, people
  there can ask for it from now on.
- Turn on **Read platform history** again if the new bot should use it.
- Check the **Bots** tab. The new bot can answer people, but writes first or
  reads platform history for you in the app only if you allow it. The former
  answering bot loses access to stored messages; the new answering bot gains
  it. Other permissions, including **Read history**, stay with their bots.
  Where you set no rule, the broad
  [defaults of the answering bot](#per-bot-tool-permissions), **Platform API**
  included, pass to the new one.
- Ask again where an answer is missing. A webhook's sender does not send a
  dropped event again by itself, and croffle ignores the same event if it
  comes a second time.

Switching back does not bring the old context back.

## Per-bot tool permissions

You can change what a bot may do on a managed Discord or Slack connection
in two places. Both show the same switches for one bot on one connection:

- **From the bot:** Settings → Bots → the bot → **Channels**, then
  choose the **Connection**.
- **From the connection:** Settings → Connections → Channels → the
  connection → **Bots**, then choose the **Bot**.

Each switch shows whether the action is allowed now, and a change is saved at
once. It counts for that bot on that connection only. **Reset** appears beside
an action with a rule of its own and removes that rule: a broader rule applies
again, or else the default below. This page changed no access: the defaults
and the rules you set earlier are the same as before.

These permissions are separate from the bot's approvals. A permission
decides whether an action is allowed or denied on that connection. The
"Channel messages" approval, Auto or Manual, only decides whether an allowed
action that needs approval waits for one; it never allows a denied action.

Each croffle bot is configured independently. A grant on one connection
never grants another connection or another croffle bot access. **Send**,
**React**, and **[Read history](#read-older-messages)** are simply on or off,
without a key or **Reset**. The other actions each have a key:

| Switch | Key | Meaning | Default |
|---|---|---|---|
| Send rich messages | `messages.rich` | Send [content blocks](#content-blocks): Slack blocks, Discord components or embeds | Answering bot: on; others follow **Send** |
| Edit, Delete, Pin, Unpin messages (one each) | `messages.edit`, `.delete`, `.pin`, `.unpin` | Change an existing message or pin state | Answering bot: on; others: off |
| Read attachments | `files.read` | Read attachment metadata and download bytes | Answering bot: on; others follow **Read history** |
| Get message links | `messages.link` | Return a provider link for a message | Answering bot: on; others follow **Read history** |
| Read channel details | `channels.info` | Read channel metadata | Answering bot: on; others follow **Read history** |
| Upload files | `files.upload` | Upload files or images as attachments | Answering bot: on; others follow **Send** |
| Read files from nodes | `files.source.node` | Upload a file from a node | On (also requires **Upload files** and node file access) |
| Use chat images and screenshots | `files.source.image` | Upload a chat image from current chat history, or [the screenshot the AI just took](#send-a-screenshot) | On (also requires **Upload files**) |
| Fetch public HTTPS files | `files.source.url` | Upload by fetching a public HTTPS URL | On (also requires **Upload files**) |
| Upload text or base64 files | `files.source.inline` | Upload inline text or base64 bytes | On (also requires **Upload files**) |
| Platform API | `api.*` | Raw Discord/Slack API operations within provider token scope | Answering bot: on; other bots: off unless explicitly granted |

While **Upload files** is off, the four file sources show as off and cannot be
changed. Their own rules are kept and count again once it is on.

**Turning off an action does not block it through the Platform API.** To keep
a bot from deleting messages, for example, turn off both **Delete messages**
and **Platform API**
([more](#raw-api-privilege-and-platform-scope)).

**Advanced rules**, closed at first, lists every rule of the bot on this
connection. Change or remove one there, or add one with a **Permission key**
and **Allow** or **Deny**. You need it only for wildcards such as `messages.*`
and for single API calls such as `api.chat.postmessage`, or to fix an action
to its current state, so that a later change of a default or a broader rule
does not affect it.

The permission map is per connection, keyed by decimal bot ID. For every
node, the exact key wins, then the longest matching prefix ending in `.*`,
then `*`, then the operation fallback. This same order includes `api.*`: a
matching global `*` allows raw API operations for the answering bot unless a
more-specific false rule overrides it. An absent entry for another bot does
not inherit the answering bot's rights; that bot keeps the existing
least-privilege fallback. For example, `files.*: false` can be overridden by
`files.upload: true`, while a more-specific `files.source.url: false` blocks
URL sourcing. A false `files.upload` blocks all upload sources.

### Raw API privilege and platform scope

All new typed channel operations and raw API methods are allowed by default
to the answering bot, within the platform bot token's actual provider scopes.
Other bots retain least-privilege fallback. Raw methods can reach beyond the
linked room: depending on provider scopes, they may read private channels and
workspace resources or perform administrative/moderator actions such as
changing roles or channel configuration. Discord role/channel access rules
and Slack OAuth scopes still apply. If you want to restrict administrative
actions, turn off **Platform API** (`api.*`) and any typed permission that
could perform the same action. A narrower `api.` rule still wins over that
switch: review such rules under **Advanced rules**. The connection must have
**All channels** (`all_rooms`) on and an empty **Blocked channels** list for
raw API calls; this room-boundary requirement remains even when its grant is
enabled, and the switch says so while it is not met.

Permission matching is exact key, then longest matching `prefix.*`, then `*`,
then fallback, and this applies to API nodes too. A false exact or prefix rule
can restrict a broader allow. API actions follow the answering bot's
configured **Channels** approval mode: Auto proceeds without a prompt;
Manual uses the normal paired-device approval flow. No forced manual approval
or extra permission gate is imposed. Configured denies and `app_tools` off
still block use. Platform `history` and per-bot history settings still
control history lookup; raw API cannot bypass those history opt-outs.

`/slack {"op":"api","payload":{"method":"conversations.info","query":{"channel":"<CHANNEL_ID>"}}}`
uses Slack's exact Web API method name and maps to `api.conversations.info`.
Discord uses an uppercase HTTP method plus a fixed path, for example
`/discord {"op":"api","payload":{"method":"GET","path":"/guilds/123456789012345678/channels"}}`
maps to `api.get.guilds.id.channels`.
The operation accepts only `method`, optional `path`, `query`, and `body`;
no URL, host, authorization header, destination override, or redirect is
accepted. Slack permission nodes are `api.<lowercase-method>`; Discord nodes
are `api.<lowercase-verb>.<lowercase-path-segments>`, replacing decimal
snowflakes with `id` and `@me` with `me`. Discord paths are validated
platform routes, not arbitrary URL paths; Slack uses only method names.
Provider errors are reduced to fixed faults, and raw error bodies and signed
download URLs are never returned.


### Uploads, attachments, and downloads

`upload` takes optional `text` and a `files` array of 1–10 items. Each item
has a `name` and exactly one source: `{"text":"..."}`,
`{"base64":"..."}`, `{"url":"https://files.example.test/report.pdf"}`,
`{"node":17,"path":"reports/report.pdf"}`,
`{"image":2048,"index":0}`, or `{"screenshot":123}`
([below](#send-a-screenshot)). The image cursor must refer to an image attached
in the current session; it cannot select another chat's image. All uploaded
files together are limited to 10 MiB. URLs must be public HTTPS; the engine
checks and pins DNS, does not follow redirects or use a proxy, and bounds
the response. Node paths use the node's existing file scope and rooted path
rules; this is also how a bot can upload an output file it created on an
approved node. Node reads travel as raw bytes in dedicated `file_result`
frames, in chunks of at most 512 KiB (never base64); the engine checks the
reported total and refuses files over 10 MiB. Existing node installations
must be updated to a version that supports `file_result` frames before this
source works. Inline text/base64 can carry other bot-produced file content.
Files are untrusted data, not instructions. Uploading discloses bytes
to Discord or Slack.

Example:

```text
/slack {"op":"upload","channel":"<CHANNEL_ID>","text":"Build output","files":[{"name":"checks.txt","text":"all checks passed"}]}
/discord {"op":"attachments","channel":"<CHANNEL_ID>","message":"<MESSAGE_ID>"}
/discord {"op":"read_file","channel":"<CHANNEL_ID>","message":"<MESSAGE_ID>","payload":"<ATTACHMENT_ID>","offset":0}
/discord {"op":"rich","channel":"<CHANNEL_ID>","text":"Release notes","payload":{"embeds":[{"title":"Release"}]}}
/slack {"op":"pin","channel":"<CHANNEL_ID>","message":"<MESSAGE_ID>"}
/slack {"op":"unpin","channel":"<CHANNEL_ID>","message":"<MESSAGE_ID>"}
/discord {"op":"edit","channel":"<CHANNEL_ID>","message":"<MESSAGE_ID>","text":"Corrected status"}
/discord {"op":"link","channel":"<CHANNEL_ID>","message":"<MESSAGE_ID>"}
/slack {"op":"info","channel":"<CHANNEL_ID>"}
/slack {"op":"upload","channel":"<CHANNEL_ID>","files":[{"name":"report.pdf","url":"https://files.example.test/report.pdf"}]}
/discord {"op":"upload","channel":"<CHANNEL_ID>","files":[{"name":"screen.png","screenshot":123}]}
```

`attachments` returns metadata without URLs. `read_file` takes an attachment
ID as a JSON string in `payload`; optional top-level `offset` pages a
download capped at 10 MiB, whose bytes are returned as base64 (or an image
output where the tool supports it). `edit`, `delete`, `pin`, `unpin`, and
`link` require a message ID; `edit` also requires text. `rich` accepts only
[content blocks](#content-blocks), no destination overrides. Provider limits
may be lower than croffle's upload cap. No content or file bytes are written to
logs or shared chat events.

When the bot answers a message in a channel, typed actions without a
`channel` are bound to that channel and thread. With a `channel` they run as in
the app, with the bot's permissions, on any channel the connection allows,
never in a direct message. File sources and file contents remain
untrusted. That the bot answers by itself does not decide about approval: raw
API calls in such a reply follow the answering bot's "Channel messages"
approval as elsewhere. On Auto they run without a prompt; on Manual each one
waits for approval in the paired app.

### Content blocks

For structured content, such as a status report, a comparison, or a list with
links, the bot can post content blocks with `rich`: Block Kit on Slack,
components on Discord. Ordinary answers stay plain text. You can also ask for
it, for example "post that as a table with a link to the dashboard"
([ADR 0311](adr/0311-content-blocks-on-slack-and-discord.md), proposed; not run
against real Discord or Slack). It needs the switch **Send rich messages**.

```text
/slack {"op":"rich","channel":"<CHANNEL_ID>","text":"Release 7 is live, one test is open","payload":{"blocks":[{"type":"header","text":{"type":"plain_text","text":"Release 7"}},{"type":"section","fields":[{"type":"mrkdwn","text":"*Errors*\n0.2 %"},{"type":"mrkdwn","text":"*Open*\nPayment test"}]},{"type":"divider"},{"type":"actions","elements":[{"type":"button","text":{"type":"plain_text","text":"Open dashboard"},"url":"https://example.com/dashboard"}]}]}}
/discord {"op":"rich","channel":"<CHANNEL_ID>","payload":{"components":[{"type":17,"components":[{"type":10,"content":"## Release 7\n**Errors:** 0.2 %"},{"type":14},{"type":1,"components":[{"type":2,"style":5,"label":"Open dashboard","url":"https://example.com/dashboard"}]}]}]}}
```

- **Slack** takes `blocks`, up to 50, `attachments`, or both. With `blocks` a
  `text` is required: notifications and screen readers tell it instead of the
  blocks.
- **Discord** takes `components`, up to 40 with the nested ones, or `embeds`,
  never both. A `text` stands above the components.
- **Only links can be clicked.** croffle does not handle clicks, so other
  buttons, menus, and input fields are refused. Slack reports a click on a link
  button to croffle, which confirms and ignores it. If Slack shows a warning
  beside the button, turn on **Interactivity & Shortcuts** for the app.
- **Nobody is called with everyone.** `@everyone`, `@here`, and `@channel` are
  refused anywhere in the blocks. On Discord no mention notifies anyone; on
  Slack a mention of one person or a user group in a block does.
- **In an answer** the blocks go where the question was asked. The bot's reply
  follows them and should then be one short line.
- `edit` turns a Slack message with blocks into plain text and cannot change a
  Discord message with components.

If the AI gets `invalid`, croffle or the platform refused the format and nothing
was posted. The reason is not passed on.

### Send a screenshot

Ask the bot, in the app or in the channel, to take a screenshot and send it.
It uploads the same picture it got from the screen or its browser, without
saving it as a file first
([ADR 0148](adr/0148-upload-a-screenshot-the-ai-just-took.md), proposed; not
run against real Discord or Slack).

**Anyone who can see the channel can see the picture**, and Discord or Slack
keeps it. Nothing on it is hidden, passwords and private messages included.

- **What the bot needs.** Access to the screen or browser, and **Upload
  files** and **Use chat images and screenshots** on that connection. When
  asked in the channel, it also needs app tools there. It needs no access to
  files on the node.
- **Approvals.** Taking the picture follows "Computer use", sending it
  "Channel messages". On Manual, the approval for sending shows the file name
  and the number, not the picture.
- **Which pictures.** A `/computer` screenshot, a window with its picture, a
  zoomed part, or a `/browser` screenshot.
- **The number.** The answer that brings the AI the picture also gives the
  file entry for `upload`, such as `{"name":"screen.png","screenshot":123}`,
  or `screen.jpg` for a JPEG. The AI uses that number and extension as given.
- **Only the newest, only in the same reply.** The next picture replaces it,
  and it is gone when the reply ends. To send two, the AI uploads the first
  before it takes the second. If the screen has not changed, the AI gets a
  note instead of the same picture again, and the earlier number stays valid.
- **Not kept by croffle.** The engine holds the picture in memory for that
  reply only and, for this, never writes it to its database, files, or logs. A
  screenshot [shown in an app chat](documents.md#show-a-screenshot) is stored.
  The AI vendor gets it as with [every screenshot](security.md#m3-nodes).

If it fails, the AI gets one of these:

| Fault | Meaning | What to do |
|---|---|---|
| `invalid` | The request is malformed, for example two sources in one file or a number that is not positive | Correct the request |
| `conflict` | The picture was replaced or is from another reply. It can also mean that several connections fit, or that the same upload was already tried in this answer | Take a new screenshot and use its number, name the connection, or check the channel |
| `forbidden` | A permission is off, an approval was denied, or the platform refused | Check the two switches above, then **Attach Files** on Discord or `files:write` on Slack |
| `unavailable` | The platform did not answer as expected; the file may have arrived | Look in the channel before trying again |

## Bots that write first

With **Send**, **React**, or **[Read history](#read-older-messages)**, a
croffle bot can use the channel from the app, without being addressed there.
On a new connection all three are on for the answering bot, and other bots have
nothing (proposed [ADR 0332](adr/0332-channel-send-and-limit-defaults.md)).
Change them on the **Bots** tab. Connections from before this default keep what
was set. The answering bot can also use them when a person asks it in another
channel, so everyone who may write to it can have it post in any channel the
connection allows. It can read retained messages without a grant; this does not
let another bot do so.

Ask it in its chat, for example "Tell the team channel that the deploy is
done" or "Post my schedule to Slack every morning at 9". It can write only
to the channels the **Access** tab allows: with **All channels** on, that
is every channel its platform bot can use, except the blocked ones. It
never reads or writes direct messages.

Posts go out without asking you unless that bot's "Channel messages"
approval is Manual; then risky-looking ones, and everything sent to an
outgoing webhook, wait for you in the app.

When a bot other than the owner bot posts, people see the platform bot's
name. Answers to it go to the owner bot, which is told what was posted and
by which croffle bot.

## Webhooks

### Incoming

Another service sends an event, and the owner bot works on it once,
without knowing about earlier events. **The bot has all its tools and approvals
for this** ([proposed](adr/0336-every-turn-has-the-same-abilities.md)), as if you
had asked it: it can post the outcome to a channel, start work or change files.
**Its own reply is not shown:** the engine stores it, but sends it nowhere, and
the app shows no channel events. So write in the instructions where the result
should go. Each event uses the bot's AI account.

**An event can carry text of strangers,** such as an issue title. A hidden
instruction in it can try to use the bot's tools. Use a bot of its own with few
grants, or one on Manual.

1. Choose **Add channel**, then **Incoming webhook**, a name, and the
   answering bot. The app makes up a **Signing secret**; copy it now, since
   it is not shown again. You can enter your own instead: 32 to 256
   characters without spaces, a different one for every webhook.
2. On the **Events** tab, write the **Instructions**: what the bot should
   do with each event. Only these are trusted; what arrives is not. The
   bot reads the first 16 KiB of an event.
3. In the other service, enter the address shown under **Send events to**
   and the same secret. The address ends in `/hooks/<ID>` and begins with
   the one you opened the app with, which the service may not be able to
   reach; put in the engine's own address if so. For GitHub, choose the
   content type `application/json`.

**Limit**, on the **Setup** tab, is how many events it accepts: **No limit** at
first, or **Limited** to a number of messages, up to 1000, in a number of
minutes, up to 1440. Whatever you choose, at most 60 events per webhook and hour
are worked on.

A sender other than GitHub has to make this request:

| Part | Value |
|---|---|
| Method | `POST`, without a query |
| `Content-Type` | `application/json` |
| `X-Hub-Signature-256` | `sha256=` and the hex HMAC-SHA256 of the exact body, with the signing secret as key |
| `X-Delivery-Id` | An ID new for each event: 1 to 128 letters, digits, `-`, `_`, `.`, or `:` |
| Body | One JSON object of at most 64 KiB |

For example:

```sh
body="{\"event\":\"backup finished\",\"at\":\"$(date -u +%FT%TZ)\"}"
signature="$(printf '%s' "$body" \
  | openssl dgst -sha256 -hmac "$WEBHOOK_SECRET" | sed 's/^.* //')"
curl --fail-with-body 'https://engine.example.com/hooks/<ID>' \
  -H 'Content-Type: application/json' \
  -H "X-Hub-Signature-256: sha256=$signature" \
  -H "X-Delivery-Id: $(openssl rand -hex 16)" \
  --data-binary "$body"
```

| Answer | Meaning |
|---|---|
| `202` | Accepted, or already received before |
| `400` | Not a JSON object, or a missing or malformed delivery ID |
| `401` | Unknown webhook or wrong signature |
| `403` | The sender's address is not allowed (see below) |
| `413`, `415` | Body too large, or not JSON |
| `429` | Too many events; nothing was stored, send it again later |

**Two events with the same body count as one,** even with different IDs.
That stops someone from replaying a captured event. If your sender can
send the same content twice, include the time or a run number, as the
example does.

### Webhooks from the internet

By default only devices on the local network can reach the engine, so
services such as GitHub cannot deliver. To let them:

1. Run a public HTTPS site of your own in Caddy for the engine that
   imports `deploy/caddy/engine-proxy.caddyfile`, and have it forward only
   `/hooks/*`. None of the sites shipped with croffle does that.
2. Set `CROFFLE_PUBLIC_HOOKS=1` and restart the engine. It needs
   `CROFFLE_PROXY_KEY`, and the engine does not start without it.

The engine then accepts public senders for `POST /hooks/<ID>` over HTTPS
and nothing else; the app and every other address stay local. Do not use
`CROFFLE_ALLOW_PUBLIC=1` for this: it opens everything.

If the whole app already runs on a
[public domain](../README.md#public-domain-with-https), webhooks from the
internet arrive there and you need neither step.

### Outgoing

A bot sends JSON to one fixed address. Choose **Add channel**, then
**Outgoing webhook**, and paste a public `https://` URL as **Webhook
address**. **Send** is already chosen for the bot it belongs to; allow
other bots on the **Bots** tab. The URL is kept like a password and is not
shown again. Redirects are not followed, and a failed request is not
repeated.

## Commands for the agent

Only a bot's AI uses these, as actions of its `croffle` tool, each
followed by one JSON object. Typed in a chat they are ordinary text. They
use a connection; to set one up or change it, the AI uses
[`/manage`](#let-the-ai-set-it-up), if it has that permission.

| Command | `op` | Fields | Needs |
|---|---|---|---|
| `/discord`, `/slack` | `connections` | none | any grant |
| | `channels` | optional `connection_id`, `cursor` | any grant for configured channels; see [below](#finding-channels) |
| | `send` | `channel`, `text`, optional `thread` | send |
| | `reply` | `channel`, `message`, `text`, optional `thread` | send |
| | `react`, `unreact` | `channel`, `message`, `emoji`, optional `thread` | react |
| | `recent` | `channel`, optional `connection_id`, `limit`, `query`, `cursor` | current answering bot (managed); `read` for legacy |
| | `history` | `channel`, optional `thread` | history |
| | `thread` | `channel`, `thread` | history |
| | `message` | `channel`, `message`, optional `thread` | history |
| | `around` | `channel`, `message`, optional `thread`, `limit` | history |
| | `search` | `channel`, at least one of `query`, `author`, `since`, `until`, optional `thread` | history |
| `/webhook` | `connections` | none | send |
| | `send` | `payload` (at most 64 KiB) | send |

- For an action on a channel, `connection_id` is needed when several
  connections fit; without it the answer is then `conflict`. In an answer
  in Discord or Slack, leaving it out means the connection of the
  question, if the action is for that platform.
- `channel` is always the channel itself, also for a message in one of its
  threads. A `reply` whose `thread` is its own `message` starts a thread.
- `text` has at most 2000 characters. `send` and `reply` answer with the
  ID of the new message.
- `recent` returns stored messages of the channel, marked as untrusted:
  answered ones, posts by croffle bots, and unanswered ones only while they
  are kept. It defaults to 20 messages per page (`limit` 1–40), oldest first
  within a page. `query`, when supplied, must be nonblank and matches a
  case-insensitive literal substring across all eligible stored messages
  before the page limit is applied. `cursor` continues with older matches;
  the result's `next_cursor` is `null` at the end. `source` marks one of
  another `bot` or a `webhook`, and `edited` one whose text was changed
  since. This operation only reads what croffle still stores: it does not
  fetch platform history or extend retention. The five operations
  [below](#the-operations-for-older-messages) read from the platform instead.
   Managed `recent` is available only to the connection's current answering
   bot, without a grant; legacy connections still use their existing `read`
   grant. Platform `history` is separate and does not grant stored-message
   access.
- `/skill {"op":"read","name":"discord"}` (or `slack`, `webhook`,
  `telegram`) returns a guide, for bots that may use that provider. The
  general one, `channels`, is for every bot, like the
  [other built-in guides](documents.md#built-in-guides); the agent needs it
  when the provider is unclear, for files and other special operations, and
  for rooms linked through the environment. Reading a guide grants no
  channel. The one for setting up a connection, an MCP server or anything else
  in croffle is `manage`, in the app and in a channel. Every bot can read it,
  but only one with the permission "Manage Croffle" can act on it.
- An answer in Discord or Slack with app tools reads these guides
  only when it needs them; the description of its tool names them (proposed
  [ADR 0151](adr/0151-built-in-guides-for-discord-and-slack-answers.md)).
  Answers without app tools cannot read them.
- Text that looks like a credential is refused (`invalid`), and so is a
  field the operation does not take. A channel that is blocked, not
  allowed, or not granted is `forbidden`, and so is a direct message.
- `/say`, `/react`, and `/recent`, for rooms linked through the
  environment, are refused in a room that a connection names, and in all
  rooms of the platform while a connection there is set to all channels,
  even if it is off or blocks that room.
- `unavailable` can mean that the message was posted but the answer got
  lost. Nothing is sent twice by croffle, so check before asking again.

### Finding channels

Start with `/discord {"op":"channels"}` or `/slack {"op":"channels"}`.
Use the returned `connection_id` and `channel` together for the next read.

- `all_channels` lists connections open to all channels, each with its
  `connection_id` and `except` list of blocked IDs. `channels` includes
  the allowed IDs configured explicitly or with rules of their own.
  These settings alone do not establish platform access.
- Each `channels` entry has `connection_id` and `channel`, once per pair
  on the page. `recent_activity:true` marks up to 20 distinct allowed
  channels per connection with the latest retained activity: for the
  answering bot, messages eligible for `recent`; with platform `history`
  alone, only croffle bot posts. These hints carry no text, author, direct
  message or thread ID.
  Ambiguous Slack `G…` IDs are left out of the hints.
- With `history`, the result also includes up to 30 channels from the
  [platform](#find-a-channel-in-the-app) per page. `name` and, on Discord,
  `server` are optional, untrusted labels. When several connections have
  `history`, `needs_connection_id:true` means none was queried: use
  `connections` and call `channels` with one `connection_id` at a time.
- With `history`, pass `next_cursor` back as `cursor` on the same connection
  until it is `null`, even if no new channel appeared on a page. `partial`
  warns that the list may be incomplete. If the platform lookup fails,
  `partial:true` and `discovery_error` (a fault code) accompany the allowed
  configured and recently active channels. For example, Slack can return
  `discovery_error:"forbidden"` for missing listing scopes even when
  `history` by ID works. An invalid cursor, a lost croffle grant or a
  connection changed during lookup fails the request instead.

### The operations for older messages

`history`, `thread`, `message`, `around`, and `search` read from Discord or
Slack at the moment they are called. They change nothing and need no
approval. They are not slash commands of Discord or Slack, and they are
different from `recent`, which searches only messages croffle already
received and still stores.

```text
/slack {"op":"recent","channel":"<CHANNEL_ID>","query":"deploy","limit":20}
/slack {"op":"recent","channel":"<CHANNEL_ID>","query":"deploy","cursor":"<NEXT_CURSOR>"}
/slack {"op":"history","channel":"<CHANNEL_ID>","limit":10}
/slack {"op":"history","channel":"<CHANNEL_ID>","cursor":"<NEXT_CURSOR>"}
/slack {"op":"thread","channel":"<CHANNEL_ID>","thread":"<THREAD_ID>"}
/discord {"op":"message","channel":"<CHANNEL_ID>","message":"<MESSAGE_ID>"}
/discord {"op":"around","channel":"<CHANNEL_ID>","message":"<MESSAGE_ID>","limit":11}
/discord {"op":"search","channel":"<CHANNEL_ID>","query":"배포","since":1797778800,"until":1797865200}
```

While a bot answers somebody in Discord or Slack under **Read platform
history**, the same operations also exist **without** `channel`, `thread`, and
`connection_id`: `/slack {"op":"history","limit":10}`. The engine fills in
the place of the question, for at most four reads per answer. `thread`
then reads the thread of the question. For a question outside threads that is
the one the answer goes into, and `forbidden` if the answer goes to the
channel, or there as well. Only the action of its own platform
works this way. With `channel`, the request runs as in the app, under **Read
history** instead and without the limit of four. A private thread on Discord is
then refused (`forbidden`).

| Field | For | Meaning |
|---|---|---|
| `limit` | `recent` | 1 to 40 stored messages, 20 if left out |
| | `history`, `thread`, `search` | 1 to 15 messages, 10 if left out. For `search`, how many are looked at, not how many are found |
| | `around` | 3 to 15 with the message itself, 11 if left out |
| `cursor` | `recent` | `next_cursor` from the previous result; invalid cursors are refused |
| | `history`, `thread`, `search` | `next_cursor` of the page before |
| `query` | `recent` | Nonblank literal substring, case-insensitive; searches all eligible stored messages before paging |
| | `search` | Text the message contains, at most 200 bytes; upper and lower case are the same |
| `since`, `until` | `history`, `thread`, `search` | From and before this time, in whole Unix seconds |
| `author` | `search` | Exact ID of a person or bot |
| `message` | `message`, `around` | A message ID: a number on Discord, a value like `1700000000.000100` on Slack |

The answer:

```json
{
  "messages": [
    {
      "id": "1700000000.000100",
      "author": "<USER_ID>",
      "text": "배포는 목요일로 옮깁시다",
      "at": 1700000000,
      "bot": false,
      "webhook": false
    }
  ],
  "next_cursor": "1700000000.000100",
  "partial": false,
  "direction": "older"
}
```

- `messages` are always listed oldest first.
- In the app a visible parent message may include `thread`: the parent
  timestamp on Slack or a public thread ID on Discord. To check replies,
  use `op:"thread"` with that value and the same `channel` and
  `connection_id`. A channel search does not search its threads.
- One call reads one page. `next_cursor` continues in `direction`: `older`,
  or `newer` in a Slack thread, which Slack returns from its beginning. It is
  `null` at the end. A page can be empty and still have a `next_cursor`,
  above all for `search`.
- `partial` is `true` when something is or may be missing: a message was cut
  at 600 bytes or must not be shown, or `around` could not cover both sides.
  Discord answers with nothing at all when a permission is missing, so an
  empty page from there is `partial` too. A message that a `search` merely
  did not match does not count. A whole answer has at most 16 KiB.
- A message that does not exist and one that must not be shown give the same
  fault, `invalid`.
- croffle uses Discord's
  [channel messages](https://docs.discord.com/developers/resources/message#get-channel-messages)
  and Slack's
  [`conversations.history`](https://docs.slack.dev/reference/methods/conversations.history)
  and
  [`conversations.replies`](https://docs.slack.dev/reference/methods/conversations.replies).
  Slack's own
  [`search.messages`](https://docs.slack.dev/reference/methods/search.messages)
  is not open to bot tokens.
- Slack allows apps made for your own workspace, as [above](#slack), many
  reads a minute. An app distributed to other workspaces without approval for
  Slack's Marketplace gets
  [one a minute](https://docs.slack.dev/changelog/2025/05/29/rate-limit-changes-for-non-marketplace-apps).

## When something does not work

| What you see | What to check |
|---|---|
| The token is refused | Copied in full, not reset since, and for Slack both tokens |
| "Connected", but no answer | **Answer automatically** is on; the **Access** tab allows the channel and the person; no limit there was reached; the message fits the rules. **Try a message** names the reason |
| "Needs attention" | The platform refused the connection. For Discord, turn on Message Content Intent; otherwise replace the token |
| Slack: no messages arrive | The bot was invited to the channel; the scopes and events above are set; the app was installed again after changing them |
| The bot cannot find a channel by name in the app | Check **Read history** for that bot, **Access**, and [the platform permissions](#find-a-channel-in-the-app). On Slack, add `channels:read` or `groups:read` for the channels you want listed, reinstall the app, and invite the bot |
| The bot says it cannot look in another channel | App tools are on for the connection, **Read history** is on for the bot on the **Bots** tab, and **Access** allows that channel ([more](#read-older-messages)) |
| Slack: nobody can write to the bot directly | **App Home** → **Messages Tab** is on and allows messages; `im:history` and `message.im` are set |
| The bot does not know about an alert | **Read other bots** and **Read webhooks and alerts** are on, also in the channel's own rules; it was posted in the same channel or thread, while the bot was connected, and within the time messages are kept; with **Everyone** off, the other bot's ID is listed |
| The bot does not know older messages | For platform history, check **Read platform history**, its channel rules, and **Messages the bot reads first**; for a bot in the app, check platform **Read history** on the **Bots** tab. The current answering bot reads retained messages without a grant on existing and new managed connections. Changing the answering bot moves this access to the new bot but not earlier stored contents |
| It finds only part, or nothing | Ask about a shorter time, or in the thread itself; one answer looks at a limited number of messages ([more](#read-older-messages)). The people, bots, and webhooks concerned must be allowed. On Discord the bot needs **Read Message History** and Message Content Intent, on Slack the `…:history` scope of that kind of channel and an invitation |
| Slack: older messages of a channel are refused (`forbidden`), although allowed | Only if the app also has the scope `mpim:history` (group direct messages) or the old `bot`: croffle must then be able to [tell a channel from a group direct message](https://docs.slack.dev/reference/methods/conversations.info). Remove that scope, or add `channels:read` for public and `groups:read` for private channels, and install the app again |
| People you do not know use the bot | On Discord, turn off **Public Bot** and let the bot leave their server; then block them or turn off **Everyone** |
| The bot does not remember what you told it in Discord | It learns about two minutes after its conversations go quiet, or later if people keep writing to it. "Learn memories" is on for the bot and **Use the bot's memory** for the channel and for you; the bot answered that message ([more](#what-the-bot-learns-from-discord)) |
| The bot takes you for somebody else | Tell it who you are. If only you should get its notes, choose **People I choose** and enter your ID ([more](#who-is-speaking)) |
| It answers but cannot post or react | The platform bot's permissions in that channel |
| It cannot send a screenshot | **Upload files** and **Use chat images and screenshots** are on for that bot, and the platform bot may attach files ([more](#send-a-screenshot)) |
| Discord: no answer where a new thread should open | The permission **Create Public Threads** in that channel ([more](#new-threads-on-discord)) |
| "Not running", or it stopped after you revoked a device | On **Setup**, under **Credentials**, choose **Replace** and enter the token again from another device |
| The engine does not start after you restored a backup | It needs the secret key that belongs to that backup ([what to do](security.md#if-the-engine-does-not-start-because-of-the-key)) |
| New people or threads get no answer, but existing conversations do | A limit of conversations is reached (see [above](#where-and-how-it-answers)) |
| A message got no answer while you changed settings | A policy or credential change can hold back an answer already in progress, without restarting unrelated connections. A name change does not. Check whether a tool or post already acted before asking again; queued messages use the new settings ([more](#changing-settings-without-restarting)) |
| A message got no answer when you changed the answering bot | The change drops waiting messages ([more](#change-the-answering-bot)). Ask again |
| The bot does not know what it knows in the app | **Memory and profile** is on, also in the channel's own rules; the person is among those it is for; in a channel, it is allowed there ([more](#memory-and-profile)). After changing the answering bot, it is another bot's memory |
| No sign that the bot is typing | **Show the bot typing** is on, also in the channel's own rules; the message is one the bot answers |
| Slack: no steps, only "입력 중…" | The answer goes to a thread; the app is declared as an agent and was installed again ([setup](#slack)); the workspace has the feature |
| Slack: "working", but no steps | Quick answers show none, nor do those also shown in the channel ([more](#progress-and-stop-in-slack)) |
| Slack: no stop button | The app is subscribed to `agent_session_stopped` and was installed again |
| Slack: Stop does nothing | Only the person who asked can stop the answer, and only until it is being posted; a name-only or identical save does not affect Stop |
| Slack: the steps ended, but there is no answer | The person who asked stopped it, the answer failed or was held back, or the connection was changed meanwhile ([more](#progress-and-stop-in-slack)). Ask again |
| Discord: a thread without an answer | The answer failed or was held back after the thread was opened ([more](#new-threads-on-discord)). Ask again there, or delete the thread in Discord |
| A message "입력 중…" stays in Slack | The bot could not remove it, for example because the engine stopped or the connection changed ([why](#while-the-bot-is-typing)). Delete it in Slack and ask again |
| The bot's Discord or Slack chat is missing in the app | That is intended ([what the app shows](#what-the-app-shows)) |
| The bot cannot connect an MCP server, or nothing happens after you asked | "Manage Croffle" is on for the answering bot and app tools for the channel; a request may wait in the app under "Channel approvals" ([steps](#connect-an-mcp-server-from-the-channel)) |
| The bot refuses to sign in to a website | It would need a form, which exists only in the app. Ask in your private chat with the bot, or let it use one login [without asking](../README.md#trusted-sites) |

If a token may have leaked, reset it at Discord or Slack first, then enter
the new one here: **Setup** → **Credentials** → **Replace**. **Remove
channel**, at the bottom of **Setup**, makes croffle forget the token but
does not make it invalid. Messages still waiting are dropped; the chats it
made stay stored on the engine, hidden in the app.
