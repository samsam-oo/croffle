# 0323 — Lookups without a card on Auto

- Status: superseded by [0331](0331-lookups-without-a-card.md) (proposed)
- Why: owner direction, 2026-12-30, that Slack and Discord stop asking for
  lookups; 0331 needs the permission alone, in every mode and there too.
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 (summarized from Korean, with a screenshot of
  the card "Read the AI accounts"): an approval still shows up for a bot on
  Auto; fix that.
- Only that goal is the owner's, given in chat. Everything else below is
  drafted for this change and not approved individually, above all which
  requests count as lookups, that all nine categories must be on Auto, that
  answers in Discord and Slack keep asking, and that changes keep their card.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0104](0104-the-ai-manages-croffle-itself.md) item 3, only that every read
    waits for an approval, also on Auto;
  - [0118](0118-permission-to-manage-croffle-per-bot.md) item 1, only for these
    lookups: the permission is enough while the bot is on Auto;
  - [0279](0279-channel-messages-with-the-apps-permissions.md) item 4: these
    lookups ask there, though they do not in the app.
- Answers the open question of
  [0274](0274-read-the-bot-list-without-a-card.md). `bots` keeps running at
  once in every mode.
- Unchanged: what "MCP setup" on Auto covers
  ([0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
  [0235](0235-use-assigned-app-accounts-by-id.md),
  [0273](0273-edit-mcp-servers.md)).

## Context

"Approval mode" shows Auto when all nine categories are on Auto
([0241](0241-approval-mode-for-all-nine-categories.md)), which is the default
([0252](0252-bot-access-defaults.md)). A bot with "Manage croffle" on still
waited for a card before it could read the AI accounts, the nodes, or its own
approval settings, though the same bot may run commands on a node without
asking. Most work with `/manage` starts with such a read.

## Decision

1. **On Auto, a request that only reads runs at once.** While all nine
   categories of the bot are on Auto, saved or by default, these `/manage`
   requests need no approval:

   | Request | Reads |
   |---|---|
   | `nodes`, `devices`, `chats`, `ai`, `helper`, `approvals`, `learning`, `telemetry`, `channels` | what the page of the app shows |
   | `history`, `schedules` `list` | events or schedules of one chat |
   | `connected_apps` `get` | the apps connected to a bot and their messages |
   | `models` | the models the CLI of an AI account reports, without a prompt |
   | `mcp_node` | the names of the MCP servers a node offers |
   | `change_integrations` `apps`, `existing` | the provider's lists of apps and sign-ins |
   | `change_channels` `test` | what a channel's rules would do with a message; nothing is sent |

   With any category on Manual, the app shows Manual or Custom and each of
   these asks as before.

2. **Classified by what the handler does.** A request that stores something,
   changes something elsewhere, starts or moves on a sign-in, or answers a
   secret is no lookup, whatever it is called. So these keep their card:
   `login` `check`, which stores the account's status; `login` `poll`, which
   answers the sign-in link and code; and `change_integrations` `poll`, which
   moves its attempt on. The engine names every operation in one list without a
   catch-all. A new operation, or a new `op` of an existing one, asks until
   someone classifies it.

3. **Changes keep their card.** That is a deliberate limit. What `/manage`
   changes decides what bots may do, `set_approvals` included, and text that a
   bot read can talk it into a change.

4. **All other rules hold.** The bot needs "Manage croffle". The lookup has to
   be in an answer to the user's own message in the app. Connected apps,
   schedules, and work from another bot stay `forbidden`. In Discord and Slack
   these lookups ask as before, since everyone in the channel can read the
   answer.

5. **Checked twice.** Permission, mode, running turn, and device are checked
   before the read, and again in the transaction that logs it and hands the
   answer over. If the bot left Auto meanwhile, what was read is dropped and
   the request asks. No database lock is held while a node, a CLI, or a
   provider answers.

6. **The answer is the same as after an approval**, with the same limit of
   32 KiB a page, without a device's last IP address, and withheld whole if it
   looks like it holds a credential. One thing differs: `connected_apps` `get`
   leaves out `url`, because it depends on the address at which a device opened
   croffle. The bot page shows it under Apps. The log holds `/manage <op>` and
   `ok` or a fault code.

## Alternatives considered

- **Follow "MCP setup" alone.** Not chosen: devices and chats have nothing to
  do with MCP.
- **A tenth category for lookups.** Not chosen: "Approval mode" Auto already
  says that the user does not want to be asked.
- **Lookups at once in every mode, like `bots`.** Not chosen: someone who set
  Manual asked to be asked.
- **Auto for changes too.** Not chosen here: see item 3.
- **The same in Discord and Slack.** Not chosen here: see item 4. It would
  follow the rule of 0279 more closely.

## Consequences

- Fewer cards before a change. The change itself still asks.
- Names of devices and chats, the messages of other chats, account names and
  e-mail addresses, channel members, and what connected apps wrote reach the AI
  provider without a card. A web page that the bot reads in the same turn can
  steer which of these it looks up, and what it then does with them on Auto.
- To be asked again, set any category to Manual. Turning "Manage croffle" off
  stops `/manage` altogether.
- The step in the chat names the operation, not its `op`: a rules test shows as
  "Change the channels", though nothing changed.
- Not run with a real AI CLI, Composio, or node.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether changes that are easy to undo may run without a card on Auto.
- Whether lookups should run at once in Discord and Slack too.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
