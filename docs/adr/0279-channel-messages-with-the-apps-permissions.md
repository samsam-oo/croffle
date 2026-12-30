# 0279 — Discord and Slack messages with the permissions of the app

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 6, other bots and webhooks get tools, and cards, `/images`,
  `/thread` and `/notify` work.
- Item 4: lookups need no approval here either, per
  [0331](0331-lookups-without-a-card.md) (proposed).
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (summarized from Korean): talking to any of the
  bots on Slack or Discord opens every permission, as if the owner were
  talking to the bot, and follows croffle's existing permission system as it
  is.
- Only that is the owner's. Everything else below is drafted for this change
  and not approved individually, above all what counts as croffle's
  permission system, that messages of other bots and webhooks stay without
  tools, and what is left out in item 6.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0129](0129-open-memory-and-full-context-by-default.md): which app
    actions an answer to a person has;
  - [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
    item 4: `/manage` from a channel is no longer limited to two requests, and
    the notice also comes for other approvals;
  - [0142](0142-the-ai-continues-after-an-mcp-sign-in.md) item 3: a sign-in
    asked for in a channel ends as in the app, also when the bot lost the
    server meanwhile;
  - [0118](0118-permission-to-manage-croffle-per-bot.md): whose message can
    cause a `/manage` request;
  - [0132](0132-per-bot-channel-actions-and-file-transfer.md) and
    [0115](0115-read-older-discord-and-slack-messages.md): an answer may name
    another channel or message;
  - [0151](0151-built-in-guides-for-discord-and-slack-answers.md): the guide
    `manage` replaces `channel-setup`;
  - [0199](0199-provider-web-search.md): web search also in these answers;
  - [0237](0237-vault-and-secure-forms.md),
    [0248](0248-automatic-secure-login.md) and
    [0269](0269-one-call-sign-in-and-no-automation-flag.md): protected
    browsers and secure requests that need no form, also in these answers;
  - [0263](0263-recall-notes-and-other-chats.md): `/history` `recall` also in
    these answers.

## Context

An answer to a person on Discord or Slack has the bot's app tools since 0129,
but a second set of limits applied on top of croffle's permissions: reads only
of the place of the question, two `/manage` requests, no protected browser, no
web search, no recall. A bot asked on Slack for an earlier thread in another
channel could not look, though the same bot could when asked in the app.

The two kinds of limit are different. One is what the user set: approvals,
what a bot may reach, who may write to it. The other was fixed in the code for
channels alone and could not be opened.

## Decision

1. **One permission system.** In an answer to a **person** on a managed
   Discord or Slack connection with `app_tools` on, the bot may do what it may
   do when the user writes to it in a private direct chat in the app. No
   action is refused only because the message came from a channel, except in
   item 6.

2. **What still decides**, unchanged and without a new switch:
   - the connection's **Access** tab, rate limits, answer rules and the
     `app_tools` switch;
   - the bot's approvals, Auto or Manual, for all nine categories;
   - what the bot may reach: nodes, MCP servers, app accounts, Vault items and
     "Manage croffle";
   - the connection's grants and permission keys per bot;
   - **Memory and profile** with the people it is for. Where it withholds
     MEMORY or USER from a sender, `/history` `recall` is `forbidden` too;
   - the Vault lock, each item's own approval, and the exact origin.

3. **Other channels.** A `/discord` or `/slack` request that names a `channel`
   runs as in the app: with the bot's grants, on any channel the connection
   allows, without the limit of four reads. Without `connection_id` it means
   the connection of the question. A request without `channel` keeps meaning
   the place of the question, under **Read platform history** and with its
   limit. Direct messages and private threads of others stay unreadable.

4. **`/manage`.** Every operation of the app is possible for a bot with
   "Manage croffle". What needs an approval in the app needs it here, on a
   paired device under "Channel approvals", and so do secrets, which are typed
   only there. `change_mcp` `add` without `bot_ids` means the answering bot
   alone.

5. **Waiting is visible.** When any approval of an answer waits, the fixed
   notice of 0140 is posted, at most once per answer, without naming the
   action.

6. **What stays different, and why:**
   - Messages of **other bots and webhooks** still get no tools. They are not
     a conversation with a person, and an alert carries text of strangers.
   - `/ask`, forms, `/images` and `/room` need the app's chat. The bot asks in
     its reply and sends pictures with `upload`. A secure request that would
     need a form is `forbidden`; one that an eligible login on Auto can
     answer runs.
   - `/thread` notes and `/notify`
     ([0278](0278-notices-between-chats.md)) belong to chats the app shows;
     MEMORY serves here.
   - A channel is not private, so the bot does not ask for one-time codes
     there ([0272](0272-masked-secrets-and-one-time-codes-in-chat.md)).
   - Codex makes no pictures of its own in these answers.
   - What `/schedule` or `/bots` brings later is not posted by itself. A
     scheduled prompt can post with `/slack` or `/discord` `send` if the bot
     has **Send**.

## Alternatives considered

- **Only for the owner's own account on the platform.** Not chosen: the owner
  asked for every conversation, and account linking was removed on purpose
  ([0144](0144-discord-learning-without-account-linking.md)).
- **A new switch per connection.** Not chosen: `app_tools` already says it, and
  the owner asked for the existing system.
- **Tools for other bots and webhooks too.** Not chosen here: it needs a
  decision of its own on which bot, which channel, and which actions.

## Consequences

- **Everyone the Access tab lets in acts with the owner's reach.** With
  **Everyone** on, that includes guests and people of other companies in
  shared channels. On Auto, which is the default, nobody is asked: such a
  person can have the bot run commands on nodes, use signed-in websites and
  MCP servers, and read other channels the bot is in. To narrow it: list
  people under **Access**, set approvals to Manual, or turn off app tools.
- Answers may show in one channel what was said in another, or in the user's
  private chats with the bot, to everyone who reads that channel.
- Text the bot reads, such as a customer's email in an alert, can try to steer
  it, now with more within its reach.
- Existing connections with `app_tools` on get this on upgrade, without a
  migration.
- Not verified: real Discord, Slack, AI CLI, or provider.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether chosen bots or webhooks may start an answer with tools, for example
  for customer alerts, and with which actions.
- Whether results of `/schedule` and `/bots` should be posted to the channel
  they were asked in.
