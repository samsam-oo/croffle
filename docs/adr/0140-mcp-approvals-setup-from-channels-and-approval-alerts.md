# 0140 — MCP approvals of their own, setup from Discord and Slack, and alerts for approvals

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): an approval category `manage` beside `mcp_setup`; with it on Auto
  the requests that still asked run too.
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): item 4, more than two requests and the notice.
- MCP setup default superseded by [0252](0252-bot-access-defaults.md)
  (proposed): Auto without a saved policy.
- Amended in part by [0241](0241-approval-mode-for-all-nine-categories.md)
  (proposed): in item 2, choosing "Approval mode" Auto also sets MCP
  setup to Auto. Its default stays Manual.
- Superseded in part by [0235](0235-use-assigned-app-accounts-by-id.md)
  (proposed): item 3 also covers integration settings lookup and app
  account renaming in the user's own app chats. Item 6 no longer includes
  account choices. Channel operations and MCP tools approvals stay the same.
- Date: 2026-12-24
- Deciders: project owner
- Partially superseded by [0229](0229-per-bot-approval-defaults.md)
  (proposed): without a saved policy, MCP tools in item 2 default to
  Auto instead of following the environment. MCP setup stays Manual.
- User direction, 2026-12-24 (summarized from Korean): whether a
  confirmation is needed has to be a choice in the approval settings;
  connecting an MCP server has to be possible from places like Discord too,
  where a custom UI is not required; and when the AI asks something of the
  user, a notification has to come. The user also reported that connecting
  Notion failed.
- Drafted for this change and not approved by the owner: everything else
  below. That includes the two categories and their defaults, which
  operations Auto covers, who counts in a channel, the wording of alerts, and
  their session `0`.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0053](0053-approval-settings-per-bot.md) items 1, 3, 6 and 7: nine
    categories instead of seven, and `mcp_setup` apart from the fallback and
    from "Approval mode" Auto; [0062](0062-mcp-servers-assigned-to-bots.md),
    [0070](0070-optional-integration-providers.md) and
    [0102](0102-stdio-commands-entered-in-the-app.md), only that MCP use
    follows `mcp` instead of `commands`;
  - [0104](0104-the-ai-manages-croffle-itself.md) items 3 and 10 and
    [0118](0118-permission-to-manage-croffle-per-bot.md) item 4: some MCP
    requests need no approval on Auto, and two are possible from a channel;
    [0129](0129-open-memory-and-full-context-by-default.md), only that
    `/manage` is unavailable to every channel turn;
  - [0127](0127-notifications-on-mac-iphone-and-web.md),
    [0130](0130-notification-previews-and-opening-the-chat.md) and
    [0139](0139-notification-quick-actions.md): which events notify, one more
    optional alert field, and session `0`;
  - [0068](0068-oauth-sign-in-for-mcp-servers.md) item 6, only which
    characters a token may have.
- Amended in part by:
  [0142](0142-the-ai-continues-after-an-mcp-sign-in.md) (proposed), only item
  5: the bot's request waits for the sign-in and learns whether it succeeded,
  never the link. The text below is unchanged.
- Superseded in part by:
  [0144](0144-discord-learning-without-account-linking.md) (proposed), only
  that Auto in a channel needs the user's confirmed account (item 4): "MCP
  setup" on Auto counts there for everyone whose request the bot may take. The
  text below is unchanged.
- Amended in part by: [0273](0273-edit-mcp-servers.md) (proposed), only item
  3: editing a server (`change_mcp` `update`) also keeps its approval on Auto.
  The text below is unchanged.
- Unchanged: "Manage croffle" being off by default and changed only by a
  person, every other `/manage` operation asking each time, the consent at the
  provider, how secrets are entered, node grants, and opting in to
  notifications.

## Context

Calling an MCP tool shared its approval with shell commands, so a user could
not let one run and be asked about the other. Setting up a server asked every
time, whatever the settings said. From Discord or Slack it was not possible
at all. And a request that waited for the user made no alert, so a reply could
stand still unnoticed.

Forces: an MCP server receives what a bot sends it, and its answers can steer
the bot. Whoever writes in a channel is not necessarily the user. An upgrade
must not remove a question that somebody chose to be asked. A lock screen is
no place for the details of a request.

## Decision

1. **Two more approval categories.** A bot's policy has nine fields, all
   required. The new ones:

   | Field | Gate | UI label |
   |---|---|---|
   | `mcp` | every `/mcp call`, connected accounts included, and every `/mcp tools` of a server entered as a command | MCP tools |
   | `mcp_setup` | the requests of item 3 | MCP setup |

   `commands` keeps only `/run`, `/read`, `/write` and what else it covered.

2. **Nobody is asked less after the upgrade.**
   - A policy saved with seven fields is read with `mcp` as its `commands`
     and `mcp_setup` as `manual`. No migration; the next save stores all nine.
   - Without a saved policy, `mcp` follows `CROFFLE_APPROVAL_MODE` and
     `mcp_setup` is `manual`, also for new bots.
   - "Approval mode" Manual sets all nine. Auto sets eight and leaves "MCP
     setup" as it is: that one is turned to Auto only by itself.
   - `POST /api/ai/approvals` refuses the seven-field body, so that an app
     from before cannot reset the new fields unseen.

3. **What "MCP setup" on Auto covers.** For a bot with "Manage croffle",
   these `/manage` requests run without an approval:
   - reading `mcp` and `mcp_oauth`;
   - `change_mcp` `add` with a `url`, without `node_id` or `stdio`;
   - `change_mcp` `assign` for a server the engine itself calls, also to all
     bots.

   Everything else keeps its approval: removing a server, anything with a node
   or a command, starting, cancelling or disconnecting a sign-in, and all
   operations that are not about MCP. Auto gives no permission, and the rules
   on URLs, limits and secrets hold as for a request from the app. Mode,
   permission, running turn and device are checked again in the transaction of
   the change; if the bot was set to Manual meanwhile, it asks.

   In the app this counts only in a turn that answers the user's own message,
   and the change is made for the device that sent it. The log holds
   `/manage <op>` and `ok` or a fault code.

4. **Two requests from Discord and Slack.** In an answer to a person there,
   with app tools on and "Manage croffle" on for the answering bot, exactly
   these are possible, asked for in ordinary words:
   - `change_mcp` `add` with `name` and `url` only. The engine assigns the
     server to the answering bot alone;
   - `change_mcp_oauth` `start` with the `id` of a server that the engine
     calls and that is assigned to that bot. `/mcp list` gives the ID.

   Any other operation is `forbidden`, reads included; other fields and a
   server that is not the bot's are `invalid`. Platform bots and webhooks can
   do neither.

   Adding runs without an approval only if "MCP setup" is on Auto **and** the
   sender is the user's own confirmed account
   ([0097](0097-open-defaults-and-live-context-in-channels.md)); it is then
   made for the connection's sponsor device. Otherwise a paired device
   decides, in the app's "Channel approvals".

   While such a request waits, the engine posts one fixed notice where the
   answer will go: that it needs an OK in the app, not what for. It comes at
   most once per answer, in Korean if the message has Hangul and else in
   English, is not repeated if it cannot be posted, and is not kept as
   context. The same request twice in one answer is `conflict`.

5. **Signing in stays a person's step.** Every start shows the sign-in card of
   [0134](0134-mcp-sign-in-from-the-app-window.md) on the paired devices,
   also on Auto. Pressing its button is the approval and starts the sign-in
   on that device; there is no second confirmation in croffle. The bot, and so
   the channel, learns only that a link was shown, never the link. No token,
   code or key is asked for in a chat or channel.

6. **Alerts for what waits.** With "Replies and questions" on, a device also
   gets an alert when an approval waits, `/manage` and channel requests
   included, whatever started the turn (also a schedule, another bot or a
   connected app), and when a bot waits for the choice of a connected account.
   None comes for an action that runs on Auto, for a decided or ended request,
   or for events replayed on reconnecting.
   - The label is "Approval needed", with the bot and in a group the chat, and
     a fixed text that there is a request to review. The action is not in it.
   - An alert only opens the request, with "Review" where buttons are
     possible. It never approves, denies, or takes a reply or an answer.
   - A request from a channel carries session `0` and opens "Channel
     approvals". The number of the hidden chat is never sent.
   - The gateway keeps seeing the kind `answer_needed`. The optional field
     `approval` (only `true`) is in the lookup, the encrypted Web Push payload
     and the encrypted Apple envelope, never in the clear.
   - Migration `0078` links an account choice to its event, so that it can be
     told from its answer. Earlier choices make no alert.

7. **Token formats.** Access tokens of a sign-in may be 1 to 8192 visible
   ASCII characters without spaces, as refresh tokens and codes already could.
   Before, characters outside the RFC 6750 `b64token` form, such as `:`, ended
   the sign-in after the provider had agreed. The log now names the failed
   step with HTTP status and fault code, never the answer or a token.

## Alternatives considered

- **Leaving `mcp` in `commands`.** Not chosen: shell commands and services are
  different risks.
- **`mcp_setup` following the engine's fallback.** Not chosen: almost every
  bot is on Auto and would register servers unasked after the upgrade.
- **Auto for all of `/manage`.** Not chosen for the reasons in 0104.
- **Automatic removal, nodes and commands.** Not chosen: a removal cannot be
  undone, and a command runs a program on the user's computer.
- **Auto for everybody allowed in a channel.** Not chosen: anyone there could
  connect the bot to a server of their own.
- **Buttons or forms in Discord and Slack, or the sign-in link there.** Not
  chosen: the user said that a custom UI is not needed, and others in the
  channel could use the link.
- **Approving from the alert, or showing the action in it.** Not chosen: a
  decision needs the whole request, and it can hold private data.
- **A new kind at the gateway.** Not chosen: a gateway already running would
  refuse it.

## Consequences

- With "MCP setup" on Auto, text that the bot read can make it register a
  server or give one to more bots, with nobody looking. If "MCP tools" is on
  Auto too, its bots may then send data there. The lists it reads go to the
  AI's vendor.
- With "Manage croffle" on, people in a channel can make cards and alerts
  appear on the user's devices, also on Manual.
- On Manual, a request from a channel waits until somebody opens the app, and
  others in the channel can read the notice that it does.
- An open app from before the change cannot save approvals until it is
  reloaded. After going back to an older engine, a policy saved with nine
  fields is unreadable and its gated actions fail.
- Mac and iPhone apps have to be rebuilt for the new label and for alerts
  that lead to "Channel approvals".
- **Notion.** What is known: the engine failed while exchanging the code, and
  tokens in the form `user:grant:secret` were refused. That Notion's token has
  this form is an inference; it was not seen, and no new sign-in was tried.
- Not verified: a real MCP server or provider, Discord, Slack, AI CLI, phone,
  Mac, or push service.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether single servers or tools need choices of their own.
- Whether alerts for approvals need a switch apart from replies and questions,
  or a limit for channels.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
