# 0331 — Lookups without a card

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending)
- Owner direction, 2026-12-30 (summarized from Korean): Slack and Discord
  should stop asking for approval like the card "Read the channels", which a
  bot's `/manage` `channels` in a Slack answer had shown.
- Drafted, not approved individually: that it covers every pure lookup, that
  it holds in the app as well, that it holds with every approval on Manual,
  the integration lookups under "MCP setup", which looks at a sign-in keep
  asking, the limit for people who do not get MEMORY and the profile, and that
  every change still asks.
- Amends [0104](0104-the-ai-manages-croffle-itself.md) item 3 and
  [0118](0118-permission-to-manage-croffle-per-bot.md) item 1 (both proposed),
  only for lookups. Extends
  [0274](0274-read-the-bot-list-without-a-card.md) (proposed) and answers its
  open question. Adds two lookups at the provider to what "MCP setup" on Auto
  covers in [0235](0235-use-assigned-app-accounts-by-id.md) (proposed).
- Supersedes [0323](0323-lookups-without-a-card-on-auto.md) (proposed), which
  let lookups run without a card only in the app and only while all nine
  categories are on Auto. Its rule for what counts as a lookup, by what the
  handler does and without a catch-all, and its second check after the read
  stay here.

## Context

Of all `/manage` requests only `bots` ran without a card, and with "MCP setup"
on Auto a few about MCP servers and app accounts. A question on Slack such as
"which channels are you in?" therefore waited for the user to open the app,
although the answer changes nothing. Before a change, the bot often has to look
up IDs and revisions, so one wish cost several cards.

[0279](0279-channel-messages-with-the-apps-permissions.md) (proposed) gives a
person in Discord or Slack what the user has in the app, by one system of
permissions. So the card cannot go away in one place only.

## Decision

1. **A lookup runs at once for a bot with "Manage croffle",** in the app and in
   an answer in Discord or Slack, whatever the approvals say. A lookup is a
   request that changes nothing: `bots`, `nodes`, `devices`, `chats`, `ai`,
   `helper`, `approvals`, `learning`, `telemetry`, `channels`, `history`,
   `models`, `mcp_node`, `schedules` `list`, `connected_apps` `get`, and
   `change_channels` `test`, which only says what the rules would do. The engine
   names every operation in one list without a catch-all, so a new one asks
   until someone classifies it by what its handler does.

2. **Lookups about MCP servers and app accounts follow "MCP setup",** as
   before: `mcp`, `mcp_oauth`, and `integrations` run at once on Auto and ask
   on Manual. `change_integrations` `apps` and `existing`, which always asked,
   now do the same. They only read at the provider.

3. **Looks at a sign-in that is under way keep asking,** because they are no
   pure lookups:
   - `login` `poll` can answer a link or code that is for the user alone, and
     only to the device that started the sign-in;
   - `login` `check` stores whether the account is signed in;
   - `change_integrations` `poll` stores the finished sign-in with its attempt,
     or ends the attempt.

4. **Everything else keeps asking as before:** each change, each sign-in, each
   request that needs a credential, and `local`.

5. **The other rules hold.** Without the permission, or in a turn that may not
   ask, the request is `forbidden`. The turn has to be running and the user's
   device active, before the lookup and again before its answer is given.
   Answers have the same pages and the same filter for credentials, and leave
   out the same fields. The log keeps `/manage <op>` and `ok` or a fault code.
   No database transaction is open while a node or a provider answers.

6. **`connected_apps` `get` answers without the address for the other app.**
   The engine takes that address from the request of a device, and there is none
   now. The bot sends the user to the bot's "Apps" tab for it.

7. **Private chats stay withheld where a connection withholds them.** For a
   sender in Discord or Slack who does not get both MEMORY and the profile,
   `chats` and `history` are `forbidden`, like `/history` `recall` in 0279.
   Before, only a card stood between that person and these chats.

## Alternatives considered

- **Only in Discord and Slack.** Not chosen: the user would then be asked in
  their own app for what a guest in a channel gets at once.
- **Only `channels`.** Not chosen: the next question, about a node or a chat,
  would show the same kind of card.
- **An approval category for lookups.** Not chosen: a tenth switch for requests
  that change nothing. "Manage croffle" already turns them off.
- **Including the looks at a sign-in.** Not chosen, for the reasons in item 3.

## Consequences

- **Everyone the "Access" tab lets in can have the bot read** the names of
  devices, nodes, and bots, the chat list, the history of chats in the app,
  schedules, AI accounts, approvals, and the settings of every channel
  connection with the IDs of people and channels. Nobody is asked, and the
  answer can show in the channel. Where someone does not get MEMORY and the
  profile, the chat list and history are left out.
- `history` reads every chat the app shows: groups too, and also with recall
  turned off for the bot. That switch covers `/history` `recall`, not this.
- Text that a bot reads, such as a web page or an alert, can make it look
  something up and repeat it. The card no longer stands against that. A change
  still needs one.
- With "MCP setup" on Auto, `existing` gives the AI model the account
  identities of the user's whole Composio project, such as mail addresses, also
  of accounts that croffle does not use. The bot can repeat them in a channel.
- What is looked up reaches the bot's AI vendor without a card.
- To stop all of this for a bot, turn "Manage croffle" off. In a channel,
  turning app tools off does it too.
- Fewer cards before a change, whose own card stays.
- Not verified: no real Discord, Slack, Composio, or AI CLI was used.

## Open questions

- Whether this ADR is accepted, with the drafted details above.
- Whether a bot that strangers can write to needs a switch that keeps changes
  possible and turns lookups off.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
