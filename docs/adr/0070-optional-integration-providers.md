# 0070 — Optional integration providers and multiple connected accounts

- Status: accepted
- Superseded in part by [0235](0235-use-assigned-app-accounts-by-id.md)
  (proposed): each assigned ID is usable without the account choice,
  including for the last account remaining and in unattended turns.
  This replaces the choice in items 2, 4 and 5 and the example in item 7.
  The original decision and implementation notes below are historical.
- Date: 2026-12-22
- Deciders: project owner
- Direction: on 2026-12-22 the owner directed (summarized from Korean)
  that integrations feel like a real MCP connection, with OpenMausBot as
  a methodology reference only; that they are optional and not locked to
  Composio, with Composio first and other providers possible later; and
  that several accounts can be connected.
- Approval: the same day the owner was shown a summary of this ADR and
  approved implementing it, adding one requirement: the project API key
  must be typed directly in Settings, and connecting should be as simple
  as in OpenMausBot. The summary covered the three levels (item 1), one
  `/mcp` for the agent with the provider behind an adapter (items 2 and
  8), bots assigned per account (item 3), one choice per request when a
  bot has several accounts and never an automatic switch (item 4), the
  choice kept apart from approval (item 5), and the four stages (item
  11). The finer details (exact checks, wording, limits, storage, routes,
  and the Composio mapping) were drafted by the project; the owner has
  not ruled on each of them.
- Implementation: accepted does not mean implemented or tested. What the
  code does, and where it differs from this text, is in
  [Implementation status](#implementation-status).
- Amends, in part:
  [0062](0062-mcp-servers-assigned-to-bots.md) items 8 and 9 (`/mcp`
  also lists and calls connected accounts, with their own approval text
  and checks) and [0053](0053-approval-settings-per-bot.md) item 1
  (`commands` also gates those calls). Their texts are not rewritten.
- Builds on: [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  (no secret in PostgreSQL),
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (the acting
  bot's permissions apply in group chats), and
  [0068](0068-oauth-sign-in-for-mcp-servers.md) (sealed files, grant
  generations). MCP servers registered by URL and their OAuth sign-in
  stay exactly as they are.
- Superseded in part by: [0078](0078-one-engine-secret-key.md)
  (proposed; the owner approved its direction on 2026-12-22), only for the
  sealing key: in item 10 it is derived from `CROFFLE_SECRET_KEY` or from
  a key the engine generates, and the operator no longer has to set one up
  first (item 6). This also answers the open question about that key. The
  text below is unchanged.
- Superseded in part by:
  [0084](0084-integration-and-channel-credentials-over-http.md)
  (proposed, owner-directed), only for the origins item 10 accepts the API
  key from: plain HTTP is no longer refused. The text below is unchanged.
- Amended in part by:
  [0091](0091-use-existing-composio-connections.md)
  (proposed, owner-directed), in items 6, 8, and 9: connections that
  already exist in a Composio project can be added without a new sign-in.
  This also answers the open question about importing them. The text below
  is unchanged.
- Amended in part by:
  [0094](0094-composio-for-you-connections.md)
  (proposed, owner-directed), in item 9: a profile can also be one
  person's Composio For You, opened with a user API key. The text below is
  unchanged.
- Amended in part by:
  [0104](0104-the-ai-manages-croffle-itself.md)
  (proposed), in item 10: the API key can also be typed in the approval
  card of a request the AI made. The text below is unchanged.
- Amended in part by:
  [0095](0095-composio-pages-from-the-app-window.md)
  (proposed, owner-directed), in items 6 and 9: the desktop app can enter
  keys and connect apps too, and opens the provider's page in the system's
  browser. The decision text below is unchanged; the note about the
  desktop app under
  [Implementation status](#implementation-status) was updated.
- Amended in part by:
  [0111](0111-find-service-tools-by-query-before-the-browser.md)
  (proposed), in items 8 and 9: the tools of one account can be searched
  through Composio's tool catalog, and only those that the account's own
  closed session offers are answered. The text below is unchanged.
- Amended in part by:
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  (proposed): calls follow the approval category `mcp` instead of `commands`.
  The text below is unchanged.
- Superseded in part by:
  [0145](0145-one-all-checkbox-for-bot-access.md)
  (proposed; user direction of 2026-12-24), only in item 3: giving an account
  to all bots, later ones included, no longer asks first. The text below is
  unchanged.

## Context

[0062](0062-mcp-servers-assigned-to-bots.md) and
[0068](0068-oauth-sign-in-for-mcp-servers.md) connect a bot to a remote
MCP server by URL, with at most one sign-in per server. Many apps are
easier to reach through a service that already handles their sign-in and
tools. The owner wants such services to feel the same: connect in
Settings, choose the bots, and the bot has the tools.

Forces:

- One person often has two accounts of the same app. Reading or sending
  from the wrong one is a real harm, and the model picking a plausible
  account is not proof that the user meant it.
- A provider account is a wide credential: one key can reach every app
  account in it. The boundary between bots must stay in the engine.
- By default calls run without asking
  ([0046](0046-automatic-approval-by-default.md)).
- No secret may reach PostgreSQL, a chat, the model, an event, or a log.
- A hosted provider is one more company that sees the data.

## Decision

### 1. Three levels, all optional

| Level | Meaning | Example |
|---|---|---|
| Provider type | An adapter built into the engine | Composio |
| Provider profile | One named credential for that type; several per type | Composio projects "Home" and "Acme" |
| Connected account | One app account in one profile; several per app | "Work" and "Personal" Gmail |

With no profile, nothing changes: no request, no extra prompt text, no
key needed. A new provider type is a new adapter, not a new agent tool.

### 2. Each account is one `/mcp` target

Every connected account gets a random local ID in the format of 0062
item 2, never reused. It survives a rename and a reconnect. The agent
uses the existing [`/mcp`](../documents.md#agent-tool-mcp):

- `list` returns the acting bot's MCP servers and accounts together. An
  account's `name` is its app and label, such as `Gmail · Work`. Accounts
  that need a choice (item 4) also carry `"choice":"required"`,
  `"selected"`, or `"not_selected"`. MCP server entries do not change.
- `tools` and `call` take that ID, with the shapes, answer filtering,
  size limits, and fault codes of 0062.

What the provider speaks behind its adapter is not visible to the agent.
Provider IDs, profile credentials, and account emails are not in `/mcp`
answers unless a tool's own result contains them.

### 3. Bots are assigned per account

Each account has its own `bot_ids` with the meaning of 0062 item 3:
chosen bots, all bots including later ones (asks first), or none.
Assigning "Work" gives no access to "Personal", nor to the rest of the
profile. In a group chat the assignments and approvals of the bot
running the turn apply (0063).

### 4. The user chooses when the account is ambiguous

A choice is needed only when the acting bot is assigned two or more
accounts of the same app, or when removals have left one that the user
has not confirmed (below). All profiles and all provider types count
together, as do expired or unreachable accounts. "Same app" is an app key
that the engine owns; each adapter maps its apps to it, and an app
without a mapping cannot be connected. A bot that was only ever given one
account of an app is never asked.

- **Asked once per request.** The bot's first `call` to such an account,
  read or write, is held before anything is sent. The chat shows a card
  with each account's label, identity, profile, and provider; one tap
  answers it.
- **Bound narrowly.** The answer holds for this bot, this app, and this
  user request, until its turn ends. It is not remembered for the next
  message or passed to another bot. The user can change it on the card;
  that affects later calls only.
- **The agent cannot answer it.** An ID the agent sends, or its reading
  of the user's words, is a suggestion the card may mark. If the user
  picks another account, the held call ends with `conflict` and the
  agent must prepare a new call. Arguments written for one account are
  never moved to another.
- **More than one account.** The user may select several, for example to
  summarize both inboxes. A call that is not known to be read-only then
  needs one single account chosen.
- **Unattended turns stop.** Scheduled, check-back, handoff, and report
  turns do not wait or guess: the call ends with `conflict`, nothing is
  sent, and the bot says which choice is missing. For unattended work,
  assign the bot one account of that app; that is itself a clear choice.
- **No silent new default.** If a chosen account expires, is unassigned,
  or is disconnected, its calls fail. Removing an account, also one that
  was already inactive, never points the bot at the one that is left: the
  bot keeps asking until the user confirms "Use Personal without asking"
  for that bot.

### 5. Choosing an account does not approve an operation

| | Account choice | Operation approval |
|---|---|---|
| Question | Which account? | May this exact call run? |
| When | Once per request, only if ambiguous | Each call, if "Commands and files" is Manual |
| In Auto | Still asked | Not asked |

The choice comes first. A Manual approval then shows the provider,
profile, app, account label and identity, local ID, tool, and exact
arguments, and is valid for that account only.

Immediately before dispatch the engine checks again that the turn runs,
the turn's and deciding devices are active, the account is still
assigned to the bot, the choice still names it, and the profile's and
account's generations are those the call was prepared with. Any mismatch
stops the call. A call is never retried or sent to another account, also
after a timeout, where the outcome is reported as unknown.

### 6. User flows

All of this is in Settings → Connections → Integrations, next to MCP
servers.

- **Add a profile.** Choose Composio, name the profile, read the data
  notice (item 9), and enter a project API key right there; the owner
  requires this entry in Settings, so the key itself needs no environment
  variable, file, or restart (the sealing key of item 10 is still set up
  once by the operator). The key field is
  write-only: it can be replaced, never shown. A new key is accepted only
  if it is proven to belong to the same project (item 9); otherwise the
  old key stays, and the new one needs a new profile.
- **Add an account.** Choose an app and sign in on the provider's page in
  a new tab. croffle then shows "Connected as dana@work.example"; the
  user confirms it, sets a label, and selects bots. Until then no bot can
  use the account.
- **Add a second account of the same app.** The same flow always creates
  a new account with its own ID, label, and bots. The first is untouched,
  also when the new sign-in fails. An identity that is already connected
  in this profile is pointed out instead of added twice. Labels are
  unique per app across all profiles and providers.
- **See access.** Each row shows app, label, identity, profile, status,
  and bots. A bot's settings page lists the same accounts from its side.
- **Reconnect one account.** Only that row changes. The ID, label, and
  bots stay only if the engine verifies that the new sign-in has the same
  identity. If it differs or cannot be verified, the sign-in is a new
  account with a new ID and no bots, and the old row stays as it was. The
  user's word does not replace the check.
- **Disconnect one account.** Its use stops at once, then the user's
  choice is carried out:
  - *Remove from croffle*: croffle forgets the account. The provider
    still holds its sign-in, and the app still trusts the provider. The
    dialog says so.
  - *Remove and revoke access*: croffle also asks the provider to revoke
    and delete it, and reports each result. A failure is shown as "Still
    connected at the provider", with a retry, never as success.
- **Remove a profile.** Removes its accounts from croffle and deletes the
  stored key. The dialog names the accounts that stay at the provider.

### 7. Example

Dana has two Composio profiles, "Acme" and "Home".

| Account | Profile | Identity | Bots |
|---|---|---|---|
| Gmail · Work | Acme | dana@work.example | Assistant, Ops |
| Gmail · Personal | Home | dana@home.example | Assistant |

1. Dana asks Assistant: "Reply to Minji that Thursday works."
2. Assistant searches Gmail · Work for Minji's message. Two Gmail
   accounts are assigned, so the search is held:

   > **Which Gmail account should Assistant use for this request?**
   > Work, dana@work.example, Composio "Acme" (suggested by Assistant)
   > Personal, dana@home.example, Composio "Home"

3. Dana taps **Personal**. The held search ends with `conflict`; nothing
   reached Work. Assistant lists its targets, sees Personal as
   `selected`, and searches there.
4. Assistant sends the reply from Personal without asking for the
   account again. In Manual, Dana first approves the exact message to
   Minji from Gmail · Personal; in Auto it is sent.
5. Ops, asked the same, uses Work without a card: it is the only Gmail
   account it was given. It cannot see or call Personal.
6. Assistant's 08:00 inbox summary stops and says that it needs a Gmail
   account. Dana lets a bot with only Work assigned do it instead.

### 8. Provider interface

An adapter does only this; everything in items 2 to 5 stays in the
engine and is the same for every provider:

| Operation | Result |
|---|---|
| check a profile or a replacement key | valid or not, same project or not proven |
| list apps | engine app key and name |
| start a connection for one app | sign-in URL, expiry, attempt |
| read an attempt | pending, failed, or a new account with its identity |
| list tools of one account | tools and cursor, read-only when known |
| call one tool of one account | result |
| disconnect one account, optionally revoking | result per step |

"One account" is a record the engine has already resolved, never a label
or an ID from the agent. There is no operation for a raw request, a
batch, or a search over accounts. MCP servers do not go through this
interface.

### 9. Composio adapter

Based on Composio's public documentation, read on 2026-12-22 and not
tested against a real project. A profile is one project, which
[isolates accounts, sessions, and logs](https://docs.composio.dev/docs/security/token-custody#how-user-isolation-works).
For each profile the engine generates one random, opaque `user_id`. It
never changes, holds no personal data, and is used for every link and
session of that profile; it never comes from the app or the agent.

**Why not its default MCP endpoint.** A default session offers
[meta tools](https://docs.composio.dev/docs/sessions-vs-direct-execution)
that find and run other tools, manage connections, and run code. As one
target, that would bypass per-account assignment. With several accounts
and no explicit selection it
[uses the most recently connected one](https://docs.composio.dev/docs/authentication/managing-multiple-connected-accounts#configuration-options).
Explicit selection alone does not help: Composio says the other accounts
[remain accessible to the agent](https://docs.composio.dev/examples/multiple-accounts#account-selection-and-isolation).

**Required before any dispatch:**

1. One execution [session](https://docs.composio.dev/reference/api-reference/tool-router/postToolRouterSession)
   per croffle account,
   [limited to one toolkit](https://docs.composio.dev/docs/sessions/tool-access)
   and
   [pinned to exactly one connected account ID](https://docs.composio.dev/docs/sessions/connections#account-selection),
   never selected by alias or by which is newest. Composio documents that
   a pinned session
   [never falls back to another account](https://docs.composio.dev/docs/authentication/session-cant-find-account#check-the-rest-of-the-match).
2. Explicitly off: multi-account mode, connection management, workbench,
   proxy execution, tool search, multi-execute, and Instant accounts
   (which are Composio's own and
   [cost money](https://docs.composio.dev/docs/instant-tools)). Some of
   these are otherwise on or follow project settings.
3. The connection is active, and its project, `user_id`, toolkit, and
   connection ID are the ones stored for the account. The project is the
   one the profile's key opens.
4. The engine checks the limits it can observe, such as the session's
   tool list and any settings Composio returns, and refuses the account
   if one is wider than intended. What cannot be observed must be shown
   by the isolation tests of stage 1, not assumed.
5. Only app tools in that session's own list can be called, never a
   meta tool. A request by Composio for further input fails the call; the
   engine never accepts it for the user.
6. The engine enforces all this itself. A
   [scoped project key](https://docs.composio.dev/reference/authenticating-to-composio/project-api-key-permissions)
   is recommended, but its session execution permission also covers meta
   tools and proxy requests. Organization-wide user keys are not
   supported.

Calls go through that session's REST execute endpoint. Its
[own MCP endpoint](https://docs.composio.dev/docs/sessions-via-mcp) could
serve the same closed session later; the agent would see no difference.

**Linking is separate from running.** Composio needs several accounts of
one app to be
[explicitly allowed when connecting](https://docs.composio.dev/docs/authentication/managing-multiple-connected-accounts#connecting-multiple-accounts).
The engine allows that only in the linking step, which never runs an app
tool. Execution always uses the single-account session above.

**Replacing a key.** The new key must be able to read a connection that
the profile already has, with the same connection ID, `user_id`, and
toolkit. Projects do not share connections, so this shows that it is the
same project. Without a connection to test, the new key needs a new
profile.

**Connecting.** The sign-in page is a
[Connect Link](https://docs.composio.dev/reference/api-reference/connected-accounts/postConnectedAccountsLink).
Whoever completes it decides which app account is attached, so it is
shown only to the device that started it, and never stored or logged. The
engine reads the status of the connection ID it received at the start; a
browser callback proves nothing. The
[identity Composio reports](https://docs.composio.dev/docs/authentication/manually-authenticating#identify-the-connected-account),
not an alias, is what the user confirms for a new account. Reconnecting
creates a new connection at Composio, since its refresh call is
[deprecated](https://docs.composio.dev/docs/auth-configuration/connected-accounts#refresh-credentials);
only with a verified, equal identity does the engine swap it in under the
same local ID, with a new generation.

**Revoking.** [Revocation](https://docs.composio.dev/reference/api-reference/connected-accounts/postConnectedAccountsByNanoidRevoke)
is best effort and not available for every app, so it is a separate step
with its own result before
[deletion](https://docs.composio.dev/reference/api-reference/connected-accounts/deleteConnectedAccountsByNanoid).

**Data notice**, shown before the key is entered and kept on the page:

> Composio is a cloud service. It stores the sign-in to each app you
> connect, and receives what your bots send to and read from it. By
> default it keeps this content in its logs for up to one year. Results
> also go to the AI provider of the bot that uses them.

The sources are Composio's
[token custody](https://docs.composio.dev/docs/security/token-custody)
and [data retention](https://docs.composio.dev/docs/security/data-retention)
pages, which also describe an option to stop storing content.

### 10. Storage and network

| Data | Place |
|---|---|
| Profile API key | One sealed file per profile on the `ai-profiles` volume, with the method and key variable of 0068 item 6, bound to the profile and its generation |
| App access and refresh tokens | At the provider only; never requested |
| Names, labels, identities, provider IDs, status, generations, `bot_ids` | PostgreSQL; no value that grants access |
| Sign-in URL, attempt | Engine memory until it expires |
| Pending choices and who decided | PostgreSQL, like approvals |

Entering an API key departs from 0068, which has no pasted secrets for
MCP servers; Composio's API needs one, and the owner approved typing it
in Settings. That exception is for provider profiles only: MCP servers
still take no pasted token. The key is accepted only from an
origin that 0068 item 3 allows for sign-in, goes straight to the sealed
file, and is refused in chat. Without the key variable, integrations are
off and existing accounts fail closed.

The engine contacts only the adapter's fixed HTTPS hosts, under the
address, redirect, proxy, and no-retry rules of 0062 item 6. Provider
text is untrusted data, filtered as in 0062 item 8; links and files in
results are not fetched. With `deploy/compose.isolated.yaml` no provider
can be reached.

### 11. Stages

1. **Check the assumptions** of item 9 with a throwaway Composio project
   and two test accounts of one app. The run must demonstrate isolation:
   from the session of one account, no attempt reaches the other account,
   a meta tool, or a raw request through croffle. If it cannot, the
   adapter is redesigned, not loosened.
2. **Engine core with a mock provider:** profiles, accounts, assignment,
   `/mcp`, the account choice, and the checks. The choice is part of the
   first usable version, not a later addition.
3. **Settings and the chat card,** with the first-view review of
   [quality.md](../quality.md).
4. **Composio adapter,** then a manual run with real accounts.

Accepted when these hold:

| Scenario | Expected |
|---|---|
| No profile exists | `/mcp` and MCP servers behave as today |
| Second Gmail is added, or its sign-in fails | First account, its ID, and its bots unchanged |
| Read or write with two Gmail accounts, no choice | Card shown; the provider received no call |
| The two accounts come from different profiles or provider types | Same card, naming profile and provider |
| Bot was only ever given one Gmail account | No card |
| User picks another account than the agent | Held call not sent; the next call goes to the picked one |
| Choice made in Manual | The call still waits for its approval |
| Two bots answer in one group | Each needs its own choice, among its own accounts |
| Scheduled turn with two accounts | Stops with a clear message; no call |
| Chosen account expires, or is removed | Call fails; the other account is not used, now or by default later |
| Bot names an unassigned account's ID | `invalid`; provider not contacted |
| Account unassigned or reconnected during an approval wait | `forbidden`; not sent |
| Reconnect signs in as someone else, or the identity cannot be verified | Old account unchanged; the new one has no bots |
| Key replaced with one from another project | Refused; old key and accounts unchanged |
| Agent asks for a Composio meta tool | `invalid`; not sent |
| Revocation fails | Unusable in croffle; shown as still connected at the provider |
| Database, events, logs, and prompts are searched for the key | Not found |

## Alternatives considered

- Registering Composio's MCP URL as an ordinary MCP server: not chosen;
  it needs a secret header, which 0062 and 0068 exclude, and one server
  entry would hold all accounts.
- One target per profile or app with an `account` argument: not chosen;
  assignment, approval, and audit would depend on a value the model
  writes.
- Letting the agent decide from the conversation, or asking only for
  writes: not chosen; a guess is not the user's choice, and reading the
  wrong mailbox already exposes it.
- A default account per app: not chosen; it is the silent guess this
  design avoids. Assigning a bot only one account does the same openly.
- Composio's direct execution with a connected account ID: a fallback
  only. It names the account on each call, but
  [its request](https://docs.composio.dev/reference/api-reference/tools/postToolsExecuteByToolSlug)
  refers to no session, so no session's tool limits apply and only the
  engine's would. Composio also calls it
  [legacy](https://docs.composio.dev/docs/sessions-vs-direct-execution).
- A plugin system for third-party adapters: not evaluated; adapters are
  built in for now.

## Consequences

- MCP servers and accounts look alike to the agent and the user, and a
  later provider reuses assignment, choice, approval, and Settings.
- Only a request whose account is ambiguous (item 4) costs a tap, one per
  app; every other request costs none.
- Apps whose identity cannot be verified get a new account, without
  bots, at every reconnect.
- The choice covers only which account is used. In Auto, a
  prompt-injected bot can still misuse an account it was given or the
  user picked.
- The engine cannot tell which app a plain MCP server reaches, so a Gmail
  MCP server beside a Gmail account does not trigger the choice.
- Whoever holds a profile's key can act on all accounts in it, outside
  croffle too. Separate profiles limit that.
- Results used in a group chat can reach other members' AI providers
  through the reply (0063).
- Provider sessions must be created, checked, and cleaned up.

### Implementation status

As of 2026-12-22. This describes the code, not further approval.

- **Written:** profiles, accounts, and assignment (migration `0035`),
  sealed keys, accounts in `/mcp`, the account choice (migration `0037`)
  and its chat card, the Settings page, and the Composio adapter. Routes
  and limits are in [security.md](../security.md#implementation-boundaries),
  the agent's side in [documents.md](../documents.md#connected-accounts),
  and setup in the [README](../../README.md#integrations-composio).
- **Not shown:** stage 1 of item 11 has not been run, although it was
  meant to come first; the adapter was written from Composio's
  documentation. No real project, sign-in, or app account was used. That
  a pinned session cannot reach another account therefore still rests on
  that documentation and on the settings Composio returns, which the
  engine checks. The real run is still required by item 9.
- **Different or more exact than the text above:**
  - Item 2: account IDs are `app_` and 32 hex digits, so they never look
    like an MCP server's. `list` adds a short `guide` for a bot that has
    accounts.
  - Item 4: several accounts can be selected only for a fixed list of
    Gmail and Google Calendar tools that read. The card also offers "Don't
    use" the app, which ends its calls with `forbidden` for that turn. The
    app key is Composio's lowercase app name; a second provider will need
    the mapping.
  - Item 6: only apps for which Composio manages the sign-in are offered.
    Only a Google address or a GitHub login counts as a verified identity,
    so any other app gets a new account at every reconnect. How the
    desktop app opens the sign-in page is in
    [0095](0095-composio-pages-from-the-app-window.md).
  - Item 6, revoking: an app without revocation is deleted at Composio and
    the user is told that the app may still trust it. If revoking merely
    failed, nothing is deleted, so that a retry can still revoke.
  - Item 9: sessions are opened for each tools page and each call and
    deleted afterwards, not kept per account, and a call's session allows
    only that one tool. If Composio's answer leaves out proxy execution,
    it is taken as off, as documented. The session used to start a sign-in
    is left in place.
  - Item 9, reconnecting: after a verified reconnect the replaced
    connection is deleted at Composio without revoking the app's grant,
    which the new one may share.
  - Composio's EU region is not supported.
  - Item 6, on a phone (2026-12-24, after a user report; drafted, not
    approved by the owner): in windows narrower than 48rem each account is
    one compact row that opens its access, label, and removal in a sheet
    from the bottom. Wider windows and page addresses are unchanged.

## Open questions

- Whether the wording of the choice and "all bots" for personal accounts
  stay as drafted.
- Whether integration calls need their own approval category, with
  Manual as the default for writes, instead of "Commands and files".
- Whether a schedule may store an account chosen when it is created, and
  whether an account can be picked in the message field before sending.
- Whether the sealed profile keys should get their own key variable
  instead of `CROFFLE_MCP_OAUTH_KEY`, and whether croffle should create a
  sealing key by itself so that an operator has nothing to prepare.
- Whether accounts that already exist in a Composio project can be
  imported.
- How a second adapter's apps map to the app keys, which are Composio's
  names for now.
- Whether the drafted limits of 16 profiles and 64 accounts fit.
- To check in stage 1: adding a second account through the REST API, what
  identity is reported for apps other than Gmail, whether read-only
  marks are reliable, and how tool versions change within a session.
- See also [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
