# Channels: Discord, Slack, and webhooks

Let people talk to a croffle bot from Discord or Slack, let a bot post
there on its own, and connect other services through webhooks. You set
this up in the app under Settings → Connections → Channels.

- Status: the design is proposed
  ([ADR 0076](adr/0076-channel-connections-owned-by-one-bot.md),
  [ADR 0087](adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md), and
  [ADR 0089](adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)).
  It has not been run against real Discord or Slack or a real webhook
  sender; the steps for their sites follow their public documentation.
- Risks: [security.md](security.md#channel-connections). Read it before
  you let people in.
- The older way, one room per platform through environment variables, is
  separate and still works. It is the only one for Telegram:
  [README](../README.md#channels-ollo-login-and-telemetry-optional-mock-tested-only).

## How it works

One Discord or Slack bot is one croffle bot, its **owner bot**. Messages
to it go to that croffle bot only. For a second croffle bot on Discord,
create a second Discord bot. Other croffle bots can post through a
connection if you allow them, under the platform bot's name.

People on Discord and Slack can talk with the bot but cannot make it do
anything: their messages are answered without tools or nodes. Work on a
computer is still asked for in the app.

The bot does not bring its character (SOUL) along either. It knows its
name, the conversation, and the **instructions** you write for the
connection. Say there how it should talk and what it should know. People
may get it to repeat them, so put nothing secret there. Its memory and
your profile stay out too, unless you
[turn them on](#memory-and-profile).

What happens in a channel stays there: the app shows neither the messages
nor the answers ([details](#what-the-app-shows)).

## Before you start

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

In the [Discord Developer Portal](https://discord.com/developers/applications):

1. Create an application and open its **Bot** page.
2. Turn on **Message Content Intent**. Without it the bot cannot read
   messages.
3. Reset and copy the token. Discord shows it once.
4. Under **OAuth2**, build an invite link with the scope `bot` and these
   permissions, then open it and choose your server: View Channels, Send
   Messages, Create Public Threads, Send Messages in Threads, Read Message
   History, and Add Reactions.

To copy IDs, turn on **Developer Mode** in Discord's settings under
Advanced. Then right-click a channel, user, or role and choose the option
to copy its ID.

## Slack

At [api.slack.com/apps](https://api.slack.com/apps):

1. Create an app for your workspace and turn on **Socket Mode**. Create
   the app-level token with the scope `connections:write`. It starts with
   `xapp-`.
2. Under **OAuth & Permissions**, add the bot token scopes `chat:write`,
   `reactions:write`, and `app_mentions:read`, and for the places it
   should read `channels:history` (public channels), `groups:history`
   (private channels), and `im:history` (direct messages).
3. Under **Event Subscriptions**, subscribe to the bot event `app_mention`
   and to the ones matching those places: `message.channels`,
   `message.groups`, and `message.im`. No request URL is needed.
4. Install the app to the workspace and copy the bot token. It starts
   with `xoxb-`. After changing scopes later, install it again.
5. Invite the bot to each channel with `/invite`.

A channel ID (`C…` or `G…`) is at the bottom of the channel's details. A
member ID (`U…` or `W…`) is in the ⋮ menu of the person's profile.

## Set up the connection

In Settings → Connections → Channels, choose **Add channel**:

1. Choose Discord or Slack and enter a **Name**.
2. Choose the **Answering bot**, which is the owner bot. You can
   [change it later](#change-the-answering-bot), but not the platform bot.
3. Paste the **Bot token**, and for Slack also the **App-level token**.
4. Under **On its own**, choose what the answering bot may do when you or
   a schedule ask it to (see [below](#bots-that-write-first)). Answering
   people needs nothing here.
5. Choose **Add channel**. The engine asks the platform whose token it is
   before saving.

The channel's page then opens. It has four tabs: **Answers**, **Access**,
**Bots**, and **Setup**. While something is still missing, a notice above
the tabs says what, and the page opens on the tab for it. Changes are
saved as you make them.

1. On **Access**, add the people under **User IDs** (Slack: **Member
   IDs**) and the channels under **Channel IDs**. **Both start empty, and
   empty means nobody.** On Discord you can also use **Role IDs**, with or
   without people; everyone with the role is then allowed.
2. On **Answers**, choose a **Preset**, and write the **Instructions**
   further down.
3. Open **Try a message** and enter an example. It says what the bot would
   do and why, and sends nothing.
4. Turn on **Answer automatically**. Until then the bot answers nobody.
   Messages that would start an answer are still stored on the engine,
   for good, without using its AI.

The switch at the top of the page turns the whole channel off and on.

If the channel was changed on another device first, your change is not
saved: it stays on the page until the newer settings are loaded, which then
replace it with a notice. If they cannot be loaded, your change stays marked
as not saved; **Try again** loads the newer settings and does not send your
change again.

### When the bot answers

The rules are on the **Answers** tab. **Preset** sets the main ones at
once and keeps your keywords. You can change the details afterwards; the
line under **Answer automatically** always says what is picked.

| Preset | The bot answers |
|---|---|
| When mentioned | Messages that mention it |
| Mention, then a thread | A mention, in a thread, and then every message in that thread |
| Keywords only | Channel messages with one of your keywords; nothing in threads |
| Every message | Everything, in channels and threads |

The rules in detail. Those with a row name in the first column are inside
that row, which opens when you choose it. Settings that would have no
effect with your other choices are hidden:

| Row | Setting | What it does | Default |
|---|---|---|---|
| | In threads | One of the choices below | Only mentions |
| | Keep answering in a thread for | Time since its last answer there, up to 30 days or no limit | 30 minutes |
| Triggers | Mentions of the bot, Replies to the bot, Every channel message | What starts an answer outside threads; several can be on | Mentions |
| Triggers | Direct messages | Answers every direct message of a listed person; a role is not enough | Off |
| Triggers | Skip messages to someone else | Messages that mention others but not the bot | On |
| Keywords | Keywords | Contains, starts with, is exactly, or matches a regular expression; with or without case | None |
| Follow-ups | Keep answering in the channel for | Goes on after an answer without a new mention | Off |
| Follow-ups | Only the person who started it | Others have to start their own conversation | Off |

In a thread, **In threads** takes the place of what starts an answer
elsewhere:

| Choice | What the bot answers there |
|---|---|
| Only mentions | Only messages that mention it. Keywords and replies to it do nothing |
| Every message after a mention | A mention starts it, then it goes on by itself. A keyword or a reply does not start it, not even in a thread the bot opened to answer a keyword |
| Every message after any start | A mention, a keyword, or a reply to it (if turned on) starts it, then it goes on by itself |
| Every message | Everything, except messages to someone else while those are skipped |
| Never | Nothing, not even a mention |

Mentions count only while **Mentions of the bot** is on. Slack reports
replies to the bot only in threads, so there **Replies to the bot** works
only with "Every message after any start" or "Every message".

These rules never let in anyone who is not on the **Access** tab. Each
listed channel can have rules of its own, which replace the general ones
completely: choose it under **Rules for**, then **Set own rules**. Direct
messages always follow the rules for **All channels**.

With several croffle bots in one place, the one mentioned last goes on
answering, if its rules let it answer that mention. Until its time runs
out, the others answer there only to a mention or a reply to them, where
their own rules allow it; their keywords and "Every message" wait.

Turning a connection off, or revoking the device that created it, ends
all conversations it was continuing by itself. Turning it on again does
not resume them.

There can be 32 connections, each with up to 128 channels, 128 people, and
128 roles. A name can be used once per provider.

Some more set-ups:

- **React to a name:** add the name as a keyword with "Starts with a
  keyword". There can be 32 keywords of up to 200 bytes each. To let the
  conversation go on in a thread, choose "Every message after any start".
- **A channel only for the bot:** choose the channel under **Rules for**,
  then **Set own rules**, and use the preset "Every message".
- **Announcements only:** leave **Answer automatically** off and allow
  **Send** on the **Bots** tab. The bot can post but answers nobody.

### Where and how it answers

| Row | Setting | Choices | Default |
|---|---|---|---|
| | Where to answer | Where it was asked, in a thread, or in the channel | Where it was asked |
| Reply details | Also show thread answers in the channel (Slack) | On or off | Off |
| Reply details | Show the bot typing | On or off | On |
| Reply details | Reaction while answering, Reaction when answered, Reaction when it failed | A different emoji each, or none | None |
| Context | Messages the bot reads first | Up to 40 earlier messages | 10 |
| Context | Keep other messages for | Keeps messages that start nothing as context, up to 30 days | Don't keep |

**Limit**, on the **Setup** tab, is how many messages it handles per
minute: up to 120, 20 at first.

All connections together can have 1024 conversations. At that limit no new
one starts: the message gets no answer, only the "Reaction when it failed"
if you set one. Existing conversations go on. Deleting a connection frees
its conversations; changing the answering bot does not. A webhook counts
once per answering bot, however many events it receives.

None of them count toward the 4096 chats the app can have. Over time there
can be 4096 channel conversations, those of deleted connections included;
the app cannot free them, and after that no new one starts either.

A connection answers one message at a time. Up to 100 can wait, each for
at most 30 minutes; later ones are dropped. Text that looks like a
password or key is replaced before the bot sees it.

If the owner bot's "Channel messages" approval (Settings → Bot settings →
the bot → Approvals) is Manual, answers that look risky are not posted.
Nobody is asked, and the app does not show it. Set a "Reaction when it
failed" to notice it in the channel.

### Memory and profile

Normally the bot answers in a channel without knowing what it knows in
the app. On the **Answers** tab, the row **Memory and profile** changes
that. It is there while **Answer automatically** is on. Both switches are
off at first:

| Setting | What the bot may use in its answers |
|---|---|
| Use the bot's memory | The answering bot's own MEMORY, its short notes on its work with you |
| Use your profile | The USER profile, what all your bots know about you |

**Answers may give this away to everyone in the conversation.** The bot is
told to use only what an answer needs, but that is no guarantee, and
everyone you listed can ask, not only you. Before you turn it on, check
who can read the channel and what the notes say; you can ask the bot in
the app.

- Used only when the person who writes is listed by their own ID under
  **User IDs** (Slack: **Member IDs**). A Discord role is not enough:
  people with only a role are answered without it.
- Only to read. The bot saves nothing it hears in a channel, and has no
  other documents, app chats, or tools there.
- Each channel with rules of its own has its own two switches. To share
  notes in one channel only, leave them off for **All channels**, choose
  the channel under **Rules for**, and turn them on there. Direct messages
  follow **All channels**.
- Turning a switch off counts from the next answer. Earlier answers stay
  in the channel, and the bot can still see them as context for up to 30
  days.

Webhooks never use either.

### While the bot is typing

People see that an answer is on its way. **Show the bot typing** is on for
every connection. Connections from before this setting covered Slack were
turned on once by the update, also those where it had been off. Turn it
off under **Reply details**, for all channels or in a channel's own rules;
it then stays off.

| Where the answer goes | What people see |
|---|---|
| Discord | Discord's typing indicator there; in the channel, if the answer opens a new thread |
| Slack, in a thread | The bot's status "입력 중…" in the thread |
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

### What the app shows

The app shows no channel message: nothing people wrote in Discord, Slack,
or Telegram, no answer the bot gave there, and no webhook event or
result. That includes earlier ones and those of rooms linked through
environment variables. Chats that held only channel messages are gone from
the list; a chat you wrote in yourself stays, without the channel
messages.

Hidden does not mean deleted. The engine keeps the messages, and the bot
is given those of a conversation as context for 30 days. Any bot with
**Read recent** can still be asked in the app what was said lately, and
its reply then shows it.

What you start in the app stays there: your request to post something, the
steps the bot took, approval requests, and its reply.

## Change the answering bot

On the **Setup** tab, choose another bot under **Answering bot**, then
**Switch bot**. This works for Discord, Slack, and incoming webhooks,
without entering a token again. An outgoing webhook keeps its bot.

| Stays | Changes |
|---|---|
| The platform bot, its name there, and its token; the address and signing secret of a webhook | Whose AI account is used, and whose "Channel messages" approval applies |
| Channels, people, rules, and instructions | **Memory and profile** is turned off everywhere, also in channels with rules of their own |
| What each bot may do on the **Bots** tab | The new bot does not see earlier conversations, and none goes on by itself |
| | Messages and events still waiting are dropped, and an answer in progress is not posted |

Afterwards:

- Read the **Instructions** again; they may still describe the old bot.
- Turn on **Memory and profile** again if the new bot should use them.
- Check the **Bots** tab. The new bot can answer people, but writes first
  only if you allow it. The old bot keeps what it was allowed to do, also
  for its schedules, until you take it away.
- Ask again where an answer is missing. A webhook's sender does not send a
  dropped event again by itself, and croffle ignores the same event if it
  comes a second time.

Switching back does not bring the old context back.

## Bots that write first

On the **Bots** tab, allow a croffle bot to **Send**, **React**, or **Read
recent**, and it can use the channel from the app, without being addressed
there. The owner bot needs this too; answering people works without it.
Ask it in its chat, for example "Tell the team channel that the deploy is
done" or "Post my schedule to Slack every morning at 9". It can write only
to the channels you listed.

Posts go out without asking you unless that bot's "Channel messages"
approval is Manual; then risky-looking ones, and everything sent to an
outgoing webhook, wait for you in the app.

When a bot other than the owner bot posts, people see the platform bot's
name. Answers to it go to the owner bot, which is told what was posted and
by which croffle bot.

## Webhooks

### Incoming

Another service sends an event, and the owner bot works on it once,
without knowing about earlier events. **You cannot see the result at
present:** the engine stores it, but sends it nowhere, and the app shows
no channel events. Each event still uses the bot's AI account.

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
   `/hooks/*`. The sites shipped with croffle serve only `localhost` and
   the local network.
2. Set `CROFFLE_PUBLIC_HOOKS=1` and restart the engine. It needs
   `CROFFLE_PROXY_KEY`, and the engine does not start without it.

The engine then accepts public senders for `POST /hooks/<ID>` over HTTPS
and nothing else; the app and every other address stay local. Do not use
`CROFFLE_ALLOW_PUBLIC=1` for this: it opens everything.

### Outgoing

A bot sends JSON to one fixed address. Choose **Add channel**, then
**Outgoing webhook**, and paste a public `https://` URL as **Webhook
address**. **Send** is already chosen for the bot it belongs to; allow
other bots on the **Bots** tab. The URL is kept like a password and is not
shown again. Redirects are not followed, and a failed request is not
repeated.

## Commands for the agent

Only a bot's AI uses these, as actions of its `croffle` tool, each
followed by one JSON object. Typed in a chat they are ordinary text.

| Command | `op` | Fields | Needs |
|---|---|---|---|
| `/discord`, `/slack` | `connections` | none | any grant |
| | `channels` | none | any grant |
| | `send` | `channel`, `text`, optional `thread` | send |
| | `reply` | `channel`, `message`, `text`, optional `thread` | send |
| | `react`, `unreact` | `channel`, `message`, `emoji`, optional `thread` | react |
| | `recent` | `channel` | read |
| `/webhook` | `connections` | none | send |
| | `send` | `payload` (at most 64 KiB) | send |

- `connection_id` is needed only when several connections fit; without it
  the answer is then `conflict`.
- `channel` is always the channel itself, also for a message in one of its
  threads. A `reply` whose `thread` is its own `message` starts a thread.
- `text` has at most 2000 characters. `send` and `reply` answer with the
  ID of the new message.
- `recent` returns up to 10 messages of the channel that croffle still
  has, marked as untrusted: answered ones, posts by croffle bots, and
  unanswered ones only while they are kept. It does not ask the platform
  for history.
- `/skill {"op":"read","name":"discord"}` (or `slack`, `webhook`,
  `telegram`) returns a guide, for bots that may use that provider.
- Text that looks like a credential is refused (`invalid`), and so is a
  field the operation does not take. A channel that is not listed or not
  granted is `forbidden`.
- `unavailable` can mean that the message was posted but the answer got
  lost. Nothing is sent twice by croffle, so check before asking again.

## When something does not work

| What you see | What to check |
|---|---|
| The token is refused | Copied in full, not reset since, and for Slack both tokens |
| "Connected", but no answer | **Answer automatically** is on; the channel and the person are on the **Access** tab; the message fits the rules. **Try a message** names the reason |
| "Needs attention" | The platform refused the connection. For Discord, turn on Message Content Intent; otherwise replace the token |
| Slack: no messages arrive | The bot was invited to the channel; the scopes and events above are set; the app was installed again after changing them |
| It answers but cannot post, open threads, or react | The platform bot's permissions in that channel |
| "Not running", or it stopped after you revoked a device | On **Setup**, under **Credentials**, choose **Replace** and enter the token again from another device |
| The engine does not start after you restored a backup | It needs the secret key that belongs to that backup ([what to do](security.md#if-the-engine-does-not-start-because-of-the-key)) |
| New people or threads get no answer, but existing conversations do | A limit of conversations is reached (see [above](#where-and-how-it-answers)) |
| A message got no answer while you changed settings | A change restarts the connection and ends an answer in progress. If that answer was posted just before, the bot does not remember it. Ask again |
| A message got no answer when you changed the answering bot | The change drops waiting messages ([more](#change-the-answering-bot)). Ask again |
| The bot does not know what it knows in the app | **Memory and profile** is on, also in the channel's own rules; the person is listed by their own ID, not only by a role; changing the answering bot turned it off ([more](#memory-and-profile)) |
| No sign that the bot is typing | **Show the bot typing** is on, also in the channel's own rules; the message is one the bot answers |
| A message "입력 중…" stays in Slack | The bot could not remove it, for example because the engine stopped or the connection changed ([why](#while-the-bot-is-typing)). Delete it in Slack and ask again |
| The bot's Discord or Slack chat is missing in the app | That is intended ([what the app shows](#what-the-app-shows)) |

If a token may have leaked, reset it at Discord or Slack first, then enter
the new one here: **Setup** → **Credentials** → **Replace**. **Remove
channel**, at the bottom of **Setup**, makes croffle forget the token but
does not make it invalid. Messages still waiting are dropped; the chats it
made stay stored on the engine, hidden in the app.
