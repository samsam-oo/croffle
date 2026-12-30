# 0104 — The AI can use every feature of croffle itself

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): items 3 and 10, changes run without a card with "Croffle
  settings" on Auto, and every turn can cause one.
- Item 3 amended by [0274](0274-read-the-bot-list-without-a-card.md)
  (proposed): `bots` needs no approval.
- Item 3 amended by [0331](0331-lookups-without-a-card.md) (proposed): no
  pure lookup needs an approval; changes still do.
- Item 3 amended by [0235](0235-use-assigned-app-accounts-by-id.md)
  (proposed): MCP setup Auto also covers the integration settings
  snapshot and account label changes in the user's own app chats.
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean): the AI has to be
  able to use every feature of croffle directly, such as registering MCP
  servers, setting up Slack and Discord, and everything of that kind.
- Drafted for this change and not approved by the owner: everything else
  below. That includes reading "every feature" as also covering features
  added later, the single `/manage` action and its operations, asking for
  each request even in Auto, what only a person may do, how credentials are
  entered, what the AI gets to see, and labels.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0074](0074-flat-chats-folders-and-a-helper-model.md) item 6, only that
    bots can no longer name chats, and item 7, only that nothing but the
    button starts "Organize". The former `/chat` action stays removed;
  - [0099](0099-mcp-servers-called-from-a-node.md) item 6, only that the
    agent cannot choose a node or an address: it may propose a
    registration with either;
  - [0102](0102-stdio-commands-entered-in-the-app.md) item 8, only that
    agents see nothing but ID and name of a server and cannot enter a
    command.
- Amends, in part: [0053](0053-approval-settings-per-bot.md) (one kind of
  request that asks whatever the bot's approval settings say), and
  [0076](0076-channel-connections-owned-by-one-bot.md) item 10 and
  [0070](0070-optional-integration-providers.md) item 10 (credentials may
  also be typed in the approval card).
- Amended in part by:
  [0107](0107-phone-notifications-without-an-account.md) (proposed): the
  operations `hosted`, `hosted_login`, and `hosted_logout` of item 2 are
  gone, and turning on notifications joins what stays with a person in
  item 4. The text below is unchanged.
- Amended in part by:
  [0109](0109-automatic-learning-on-by-default-and-set-per-bot.md)
  (proposed): item 2 also has the operations `learning` and
  `set_learning`.
- Exception to item 1 in [0160](0160-nightly-dream.md) (proposed):
  the AI may manage Dream settings but not read Dream ideas.
- Amended in part by:
  [0118](0118-permission-to-manage-croffle-per-bot.md) (proposed): only a
  bot with the permission "Manage croffle", off by default, may use
  `/manage`, and the engine now enforces what item 10 left to guidance: only
  in answers to the user's own messages in the app, not to connected apps.
  Every request still asks (item 3). The text below is unchanged.
- Amended in part by: [0116](0116-the-ai-asks-the-user-with-ask.md)
  (proposed), only item 4: answering a bot's question also stays with a
  person, and so does the mode "Asking" for now.
- Amended in part by: [0117](0117-choose-which-bots-may-use-a-node.md)
  (proposed), only item 2: `node_scopes` also takes the bots that may use
  the node.
- Amended in part by: [0134](0134-mcp-sign-in-from-the-app-window.md)
  (proposed): the card for starting an MCP sign-in names the server and shows
  the exact request on demand, and in the app window approving it also opens
  the provider's page. The text below is unchanged.
- Amended in part by:
  [0135](0135-built-in-guides-read-when-needed.md) (proposed), only item 11:
  in app turns the tool's description no longer lists the operations; they
  are in the guide `manage`. The text below is unchanged.
- Amended in part by:
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  (proposed), only items 3 and 10: with the bot's "MCP setup" on Auto, reading
  the MCP servers, adding one by URL and choosing its bots need no approval,
  and people in Discord or Slack can cause two MCP requests. The text below is
  unchanged.
- Amended in part by:
  [0142](0142-the-ai-continues-after-an-mcp-sign-in.md) (proposed), only items
  5 and 7 for `change_mcp_oauth` `start`: the request waits for the sign-in,
  and the AI gets its outcome instead of the name of what was shown. The text
  below is unchanged.
- Amended in part by:
  [0144](0144-discord-learning-without-account-linking.md) (proposed), only
  item 2: `change_channels` no longer has `link` and `unlink`. The text below
  is unchanged.
- Amended in part by [0159](0159-independent-accounts.md) (proposed):
  shared room setup, invitations, speaking for a person and both sides of
  consent stay with people (item 4). A room bot has no `/manage` access.
- Amended in part by: [0273](0273-edit-mcp-servers.md) (proposed), only item
  2: `change_mcp` also takes `update`, which always asks. The text below is
  unchanged.
- Unchanged: the agent's other actions, such as `/mcp`, `/discord`,
  `/slack`, `/schedule`, `/skill`, and `/doc`, with their approvals; the
  routes the app uses; and who may use them.

## Context

A bot could use an MCP server or post to Slack, but not set either up.
Asked to, it could only explain where to click in Settings. The same went
for bots, devices, nodes, AI accounts, model orders, approvals, app
accounts, connected apps, the chat list, and the look of the app.

Those routes are for paired devices because they are powerful. Whoever
controls them can add a program to a computer, open a bot to a Discord
server, or let a new device in. An AI reads untrusted text all day: web
pages, mail, tool answers, messages of connected apps. If it could use
these routes on its own, any of that text could too. It also sends what it
reads to its vendor, so a token given to it is no longer secret.

## Decision

1. **The AI does it, instead of explaining it (owner-directed).** Whatever a
   user can do in the app, the AI can carry out when asked. Telling the user
   where to click is not an implementation of a feature. Read as a standing
   rule (drafted), a new user feature is complete only when the AI can use
   it too, through an action of its own or through `/manage`, or when its
   record says which step stays with a person and why (item 4).

2. **One action, `/manage` (drafted).** The agent sends
   `/manage {"op":"…","id"?:…,"body"?:{…},"credentials"?:true}` through its
   `croffle` tool. `op` is one of a fixed list of names (table below), `id`
   the number that the route has in its path, and `body` the JSON that the
   app itself would send, without secret fields. There is no way to name a
   route, a header, or code to run. The engine carries the request out with
   the same code as a request of the app, so validation, limits, faults, and
   stored results are the same. One thing is added: `change_channels` takes
   `patch`, which changes only the settings it names, because a `save`
   resets every setting it leaves out.

   | Area | Reads | Changes |
   |---|---|---|
   | Bots | `bots` | `create_bot` |
   | Nodes and devices | `nodes`, `devices` | `pair_node`, `node_scopes`, `node_name`, `revoke_device` |
   | Chats | `chats`, `history` | `chat`, `cancel_turn`, `schedules` |
   | AI | `ai`, `helper`, `approvals`, `models` | `add_account`, `rename_account`, `remove_account`, `login`, `set_ai`, `set_helper`, `set_approvals` |
   | MCP servers | `mcp`, `mcp_oauth`, `mcp_node` | `change_mcp`, `change_mcp_oauth` |
   | App accounts | `integrations` | `change_integrations` |
   | Discord, Slack, webhooks | `channels` | `change_channels` |
   | Connected apps | `connected_apps` | `connected_apps` |
   | Telemetry and OLLO | `telemetry`, `hosted` | `set_telemetry`, `hosted_login`, `hosted_logout` |
   | The app on the approving device | | `local` |

   The exact shapes are in
   [documents.md](../documents.md#agent-tool-manage).

3. **A person approves every single request (drafted).** Each `/manage`,
   reads included, waits for one approval on an active paired device. The
   bot's approval settings do not apply: Auto does not skip it, and there is
   no "always allow". An approval counts for that one request, exactly as
   shown, and can be given only while the turn that asked still runs. It
   cannot be reused, and a changed request asks again. The first decision
   wins. Once started, a request runs to its end, also when the turn is
   stopped or the page closed, so that no change is left half done.

   The request then runs with the rights of the device that approved it,
   not with rights of the bot. The bot holds no key and gains nothing for
   its next request.

4. **What stays with a person (drafted).** The AI can start each of these
   but not finish it:
   - approving or denying a request, its own included;
   - typing a token, key, or sign-in code;
   - signing in and consenting at a provider, such as an AI vendor, the
     sign-in page of an MCP server, or an app at Composio;
   - giving a paired device its identity, and choosing the bot and the
     permissions when a new AI app connects;
   - sending a message in the user's name, taking control of a screen, and
     disconnecting the browser in use. The AI can put a draft in the message
     field and lead to the button or question.

5. **Secrets go from the person to the engine (drafted).** A request that
   needs a credential has a field for it in the approval card, on the
   approving device only: `token` and, for Slack, `app_token` for a channel,
   `api_key` for Composio, `code` for a sign-in. A request that carries a
   secret itself is refused. The value travels in the approving request, is
   added to the operation just before it runs, and is stored only where the
   same value typed in Settings is stored. It is not in the approval, the
   chat, the event log, the engine's logs, or what the AI gets.

   The other way round, a sign-in link, a one-time code, or a pairing token
   that an operation produces is shown only on the device that approved it.
   The AI learns only which of these was shown. A sign-in continues only on
   the device that started it.

6. **The shared log holds only the name of the operation (drafted).** The
   approval's stored text is `/manage <op>` and nothing more. The details
   to review are kept in the engine's memory and are handed only to an
   active paired device. The recorded outcome is `ok` or a fault code. After
   a restart of the engine a waiting request is gone and cannot be approved.

7. **Approved is not done (drafted).** The card and the AI report success
   only when the operation itself answered. A refused or failed operation
   is a failure, also after an approval, and nothing is repeated by itself.

8. **What the AI gets back (drafted).** The operation's own answer, without
   secrets. That is more than the AI saw before: names of devices, addresses
   and commands of MCP servers, IDs of channels and people, instructions of
   channels, or the messages of another chat. It goes to the AI's vendor and
   stays in that AI session. The last IP address of a device is left out. A
   long list comes in pages, each with an approval of its own.

9. **The app on this device (drafted).** Some features live in the app, not
   in the engine, such as the theme or which page is open. `local` hands one
   of a fixed set of actions to the device that approved, and only there.
   That page reports once, within 15 seconds, whether it was carried out;
   without that report the request counts as failed, though the page may
   still have done it. It cannot run a script or open an address of the AI's
   choosing.

10. **Who can cause a request (drafted).** Only a bot's turn that already
    has the `croffle` tool. People on Discord or Slack and senders of
    webhooks are answered without tools, so they cannot. A
    [connected app](0098-connected-apps-chat-with-the-bot.md) that may chat
    can lead its bot to ask, but cannot see, approve, or answer a request.
    The built-in guidance tells the AI to use `/manage` only for what the
    user wants in the current message and not in automatic turns. That is
    not enforced; the approval is.

11. **A guide read when needed (drafted).** Request shapes, examples, and
    rules are a fixed guide in the engine, which the agent reads with
    `/skill {"op":"read","name":"manage"}`. The instructions of every turn
    hold only a short section on when to use `/manage` and where the guide
    is, and the tool's description a short list of the operations. Every bot
    can read the guide, without a grant or an approval, since it holds
    nothing about this engine's setup. Current settings, IDs, and revisions
    come only from a `/manage` read, which asks like every other request.

## Alternatives considered

- **Put the whole guide into every turn.** Not chosen: it is about 19,000
  characters, sent with every message, also when nobody wants to change
  anything.
- **Let Auto cover it like other actions.** Not chosen: one injected
  sentence could then connect a server, open a channel to everyone, or
  switch off a bot's approvals, with nobody looking.
- **Reads without asking.** Not chosen for now: lists hold addresses,
  names, and messages, and go to a vendor. It would make requests that
  need to look something up first quicker (see Open questions).
- **Give a bot a device key.** Not chosen: it would be able to do
  everything, always, including approving its own requests.
- **Let the AI operate the app's pages like a person.** Not chosen: slow,
  breaks with every change of the pages, and the approval buttons are on
  the same pages.
- **Let the user paste a token in the chat.** Not chosen: it would be in
  the event log, on every device, and at the AI vendor.
- **An action of its own for every feature.** Not chosen: it repeats the
  rules of each route in a second place. Frequent work that needs no such
  rights, such as schedules, keeps its own action.

## Consequences

- "Register this MCP server" and "connect my Discord bot" are done from the
  chat, for Discord with the token typed in the card.
- A task of several steps asks several times, since even looking something
  up asks. In a turn that nobody watches, such as a scheduled one, the
  request waits until somebody decides or the turn ends.
- What is set up outside the app, such as environment variables, the
  operator's commands, and programs installed on a node, is no feature of
  the app and stays out of reach of `/manage`.
- **The card is the protection.** A person who approves without reading can
  be led by injected text to open a bot to strangers, grant a node, or turn
  another bot's approvals to Auto. The engine checks that a request is
  allowed and well-formed, not that it is a good idea.
- An active paired device already had these rights. A stolen one gains
  nothing new, but it can approve what a bot asks for.
- Every operation has to keep its secrets out of its answer, and a new
  feature needs its operation, its guidance, and its place in this table.
- The routes have changed for nobody else: a device uses them as before.
- Not verified: no real AI CLI, Discord, Slack, Composio, or MCP server was
  used with `/manage`.

## Open questions

- Whether this ADR is accepted, and whether "every feature" is meant as a
  rule for later features too.
- Whether harmless reads, or changes that are easy to undo, may run without
  asking, or several steps may be approved together.
- Whether some operations need more than one tap, such as removing an
  account or opening a channel to everyone.
- Whether what a read returns should be shown to the user before it goes to
  the AI.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
