# Security notes and threat model

- Status: living skeleton
- Date: 2026-12-20

See [Implementation boundaries](#implementation-boundaries) for what the
engine, nodes, apps and services actually expose. This document records the
assets, trust boundaries, decided rules, and proposed mitigations. Only the
rules under
[Rules](#rules) are decided; they come from
[ADR 0012](adr/0012-security-principles.md),
[ADR 0007](adr/0007-pairing-and-authentication.md), and
[ADR 0011](adr/0011-telemetry-and-crash-reports.md), plus the owner's
2026-12-20 directions recorded in the proposed
[ADR 0021](adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md).
Everything under
[Proposed mitigations](#proposed-mitigations-not-decided) is a candidate, not
a requirement. This document will be extended as components are designed and
built. To report a vulnerability, see [SECURITY.md](../SECURITY.md).

## Everyone you let in acts as you

**Croffle assumes that only people and services you trust reach your bots.**
The owner directed this on 2026-12-30
([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed). A bot
has the same tools, permissions and approvals in every turn, whatever started
it: your message, a schedule, a check-back, another bot, a notice, the end of a
command, a person or bot on Discord or Slack, a webhook, a
[connected app](#connected-apps), a friend or a [shared room](#shared-rooms), or
a mention as a [guest](#guest-bots). One thing is different: a turn that a
friend or a shared room started
[changes nothing the bot remembers](#who-can-do-what).

- **On Auto, the default, nobody is asked.** Whoever can start a turn can have
  the bot run commands on your nodes, use websites it is signed in to, sign in
  with Vault items on Auto, call MCP servers and app accounts, post to channels,
  read other channels, search your other private chats with it, hand work to
  your other bots, give all of them a [shared skill](#shared-skills), have
  [pictures made](#generated-pictures) with your Codex accounts, and, with
  "Croffle settings" on Auto,
  [change croffle itself](#the-ai-managing-croffle), approval settings, nodes
  and channels included.
- **Prompt injection reaches as far.** Text the bot reads, such as a mail, a web
  page, an alert or an issue title, can try to steer it. That it is data and not
  an order is guidance to a model, not a barrier.
- **What stops it** is what you set, not who asks:

| Switch | Where | What it does |
|---|---|---|
| Approval mode on Manual, or single categories | Settings → Bots → the bot → Access | Each such action waits for your card, in every turn |
| "Croffle settings" on Manual, or **Manage Croffle** off | the same tab | Changes to croffle wait for your card, or `/manage` is refused. **Without this the other Manual settings are no barrier:** on Auto the bot can turn them, its own included, to Auto |
| "Computer use" on Manual | the same tab | No provider web search, a card for every browser and screen action, no automatic sign-in |
| Access lists, **Use app tools**, **Memory and profile**, the bot's grants | [Settings → Channels](channels.md#narrow-it) | Who gets an answer there, whether with tools, and what of your memory |
| Bots, automatic approval and expiry of an item; lock | [Settings → Vault](#vault-and-secure-forms) | Which logins a bot may use, and whether alone |
| Bots and scopes of a node, bots of an MCP server or account | Settings → Nodes, Integrations | What a bot can reach at all |
| The chat permission of an app, or its connection | bot page → Apps | An app without it only searches or leaves messages |
| Sharing of a bot, membership in a room | Friends, the shared room | Whether friends can ask the bot at all |
| Recall | the chat's **Context** | No search in other private chats |

  Use a bot of its own, with few grants, for what strangers can reach.
- **Engine limits, against runaway work and cost, not against misuse.** What
  turns start without you, background commands included, ends after 4 steps and 24
  items, counted from your
  last message or each run of a repeating schedule. At most 4 automatic turns
  run at once, one ends after the same command failed 20 times, and turns that
  bots or webhooks start are capped at 60 per connection and hour, those of
  friends at 60 per room and hour.
- **Unchanged.** No bot decides a waiting approval or holds a device key. Passwords, keys
  and tokens are never asked for in chat. A page, a document, or quoted text
  approves nothing.

## Assets

| Asset | Why it matters |
|---|---|
| AI account logins (Claude Code, Codex) | Grant access to paid accounts; written by each CLI into its account's profile directory on the AI volume, never into the database. |
| AI sign-in URLs and codes | Let whoever completes them attach a vendor account to the engine; shown only to the device that started the login, never stored. |
| AI account metadata | Provider, labels, status, and an optional account label that may be an e-mail address. |
| Local directory and contacts | Names, handles, avatars, status, membership and roles identify people. Relationships, blocks and bot grants can reveal private facts. |
| Pairing tokens | Grant a device or node access to one account. Whoever completes first owner setup gets owner access. A member invitation grants a new member account instead. |
| Room invitations and guest keys | An unused invitation admits a member, not a device. A copied guest key lets someone act as that member in one room. |
| Shared rooms and private inbox | Every participant can keep the roster and posts. In chats with friends any member can add people who can read the full shared history. Private drafts can contain sensitive details even when the public answer does not. |
| [Private Ask with a friend's bots](#one-to-one-with-a-friends-bot) | The server stores the chat and the bot owner's AI can process it. A confirmed question can identify the requester and disclose sensitive details to the owner. |
| Device keys | Long-lived credentials of paired devices and nodes. |
| Node access | Shell, file, and screen control of real computers. |
| Bot sessions and screens | May show private data, logged-in websites, and personal files. |
| Browser profiles | Cookies and sign-ins of every site a bot's browser is signed in to, in the browser service's volume or the profile directory of a node that offers a browser. |
| [Vault and secure forms](#vault-and-secure-forms) | Saved values, provider credentials and references, one-time submissions and the authority to use them. Names, origins, grants and activity can reveal which accounts a person uses. |
| Event log and chat history | Contain conversations, memory, and tool output. |
| Chat images | Photos and screenshots the user sent and pictures a bot showed ([ADR 0113](adr/0113-images-in-chat-in-both-directions.md), proposed), also a screenshot of a computer or browser it sent with `/images` ([ADR 0157](adr/0157-show-a-screenshot-the-ai-just-took-in-the-chat.md), proposed), an image file it showed from a node, and pictures made for it ([ADR 0358](adr/0358-images-from-nodes-and-every-bot.md), proposed); stored in clear in PostgreSQL and its backups. What the user sent goes to the AI vendor, and what serves as a reference to OpenAI ([Generated pictures](#generated-pictures)). |
| Chat files | Text, code, CSV, `.xlsx` and PDF files the user sent, with their names ([ADR 0318](adr/0318-files-in-chat.md), proposed); stored in clear in PostgreSQL and its backups, their text given to the AI vendor. |
| Bot documents | Each bot's SOUL (identity), MEMORY, and knowledge documents with their versions, and the one USER profile shared by every bot ([ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md), proposed); stored in clear in PostgreSQL and given to the bot's AI vendor as context; SOUL, MEMORY, and USER also to its answers in Discord and Slack unless turned off ([ADR 0129](adr/0129-open-memory-and-full-context-by-default.md), proposed); MEMORY and current knowledge documents also to connected apps allowed to search them ([ADR 0093](adr/0093-connected-apps-read-the-bots-live-knowledge.md), proposed), and anything the bot can read, USER and SOUL included, through its answers to connected apps allowed to chat with it ([ADR 0098](adr/0098-connected-apps-chat-with-the-bot.md), proposed); in a group chat, a bounded excerpt of each other member's SOUL also goes to the vendor of the bot that alone answers a message ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md), proposed). |
| Channel credentials | Bot tokens for Slack, Discord, and Telegram, webhook signing secrets, and outgoing webhook URLs, which alone let their holder post. |

## Trust boundaries and key threats

| Boundary | Key threats |
|---|---|
| Local network ↔ Caddy ↔ engine | Plaintext HTTP and `ws://` read or changed by anyone on the LAN; forged `X-Forwarded-For`; requests that reach the engine around Caddy; outside traffic that looks local through NAT, VPNs, or tunnels; DNS rebinding from a website open on a LAN device. See [Local network transport](#local-network-transport). |
| Internet ↔ Caddy ↔ engine (`compose.public.yaml`) | Every route reachable over HTTPS by anyone; guessing and flooding; public clients that look local; an incorrect port merge exposing plain app HTTP; accidental mounting of the local CA key. See [Public domain](#public-domain). |
| App / browser ↔ engine | Stolen or brute-forced pairing tokens; replay of a used token; stolen device key; session hijacking; unauthenticated access to the exposed engine port; malicious input reaching the engine. |
| Local account ↔ other users of the same engine | Pairing to the wrong workspace, a guessed handle, a reused object number, stale permission or background work after suspension, a compromised operator or CLI reading data across workspaces. See [Local accounts](#local-accounts). |
| Engine ↔ federated domain | Spoofed contacts, public requests triggering outbound connections, stale grants, retained copies and delayed revocation. Trust DNS, TLS, participating operators and the room host. See [Federation](#federation). |
| Guest engine ↔ room host | A false identity, forged question or confirmation, withheld closure, untrusted input steering a bot, private context in an answer or AI costs imposed on an owner. See [Shared rooms](#shared-rooms). |
| Node → engine (outbound connection) | Rogue node pairing with an engine; impersonation of an approved node; a node exceeding its approved scopes; a compromised engine abusing node access. |
| Engine ↔ browser service | A compromised browser container answering the engine with forged or oversized replies; anything else that can open the unauthenticated Unix socket controlling every bot's default browser; hostile pages escaping Chromium's sandbox to the bots' sign-ins. See [Browsers for bots](#browsers-for-bots). |
| Engine ↔ Vault reader ↔ provider | A compromised host, program or node seeing credentials and results, reading more than intended, returning a different account's value or changing originals with a writable token. See [External Vault providers](#external-vault-providers). |
| Engine ↔ embedding service | Document and query text read by a compromised or swapped embedding container or model; other containers on the internal network querying it; a tampered model or pgvector source at build time. See [Bot documents](#bot-documents). |
| Engine ↔ AI CLIs | Leakage of CLI login files from the volume, a backup, or a copy of it; credentials or sign-in links in CLI output reaching events, the database, or logs; one account's CLI reading another account's profile; prompt injection from anything the model reads leading to tool calls that act on nodes; a compromised or updated CLI acting with the engine's network access. |
| Engine → network (default egress) | The engine and the CLIs reach the host's LAN, cloud metadata addresses, and any internet host; a compromised engine or CLI has the same reach. See [M6 engine egress](#m6-engine-egress). |
| Engine ↔ MCP servers and their authorization servers | A server's operator receiving tool arguments; a malicious server or authorization server steering discovery to private addresses, to another issuer, or to another resource; a sign-in code or `state` leaked or replayed through the callback, on the user's own device too when the app window signs in; OAuth tokens read from the `ai-profiles` volume together with the [engine secret key](#engine-secret-key); a token echoed into model context, events, or logs. See [MCP servers](#mcp-servers). |
| Node ↔ MCP servers on its computer or network | A device or compromised engine reaching local services through a node; a stdio program, set up on the node or entered in the app by any device where the node has `shell`, using the rights of the node's user; a server's answers steering the model. See [MCP servers through a node](#mcp-servers-through-a-node). |
| Engine ↔ channels | Spoofed incoming events; leaked channel bot tokens; untrusted message and attachment content treated as instructions; an outsider making a bot act, spend its AI account, or reveal private memory; an injected or unexpected request, or a Discord conversation the bot learns from, causing durable MEMORY, USER, SOUL, or skill changes; a bot posting where it was not allowed to; raw API calls exercising token permissions beyond the linked room; URL-based uploads reaching an unsafe destination. See [Channel connections](#channel-connections), [Per-bot tool permissions](channels.md#per-bot-tool-permissions), [ADR 0133](adr/0133-explicit-memory-from-channel-turns.md), and [ADR 0144](adr/0144-discord-learning-without-account-linking.md). |
| Webhook senders → engine | Forged, replayed, oversized, or flooding deliveries; instructions hidden in a genuine payload; one route opened to the internet being used to reach others. See [Channel connections](#channel-connections). |
| Connected AI apps → engine | An app posing as another in its name; a consent request the user did not start; a stolen or replayed code or token; an app reaching another connection's bot or chat, or more permissions than approved; an app allowed to chat making the bot act, change croffle or what it remembers, or give away private facts, on purpose or by repeating text it was fed; actions that go on after access ended; endless registrations or messages. See [Connected apps](#connected-apps). |
| Engine's page and engine ↔ node in the Mac and Windows app | A changed page, another device, or the AI starting the node or widening what was allowed there; a compromised engine using what is allowed while the node runs, by default everything the user's account can; a node left running after the app. See [Node in the desktop app](#node-in-the-desktop-app). |
| Engine's page ↔ iPhone, Mac, and Windows app | A changed page making the app trust another server, reading which servers were used, or using the key of another one; an empty window with no way out when the server cannot be reached. See [M4 app and device keys](#m4-app-and-device-keys). |
| Engine and native app ↔ notification gateway | Stolen or forged registrations; push tokens leaked to the wrong gateway; correlation of devices, engines and activity; floods. See [Apple push](#apple-push) and [Android push](#android-push). |
| Engine ↔ browser push service | A subscription steering the engine to a private address; leaked endpoints or signing keys; provider tracking; malicious payloads or click destinations. See [Web Push](#web-push). |
| Telemetry and crash reports | Secrets, tokens, or user content included in reports. |
| Public repository | Secrets, internal addresses, or customer data committed to git history. |

## Rules

### Public repository hygiene

- No secrets, tokens, keys, `.env` files, internal host names, IP addresses,
  internal domains, or customer data in the repository. See
  [AGENTS.md](../AGENTS.md).
- Examples use clearly fake placeholders (repository rule in
  [AGENTS.md](../AGENTS.md)).

### Designed in from the start

- Authentication, input validation, and permission boundaries are part of
  the first design of every component, not added later.

### Secrets at rest

- Account tokens are encrypted at rest. Which stored credentials count as
  account tokens is still open.
- The encryption key comes from outside the disk: an environment variable or
  a key injected by the OLLO platform. It is never stored in the repository or
  in plain files next to the data.
- No token, OAuth credential, `auth.json` content, API key, or other
  secret value is ever stored in PostgreSQL, in any column, event, or
  log; the database holds AI account metadata only (owner rule,
  2026-12-20). AI logins live only in each CLI's own profile directory
  (0700, one per account) and are never copied elsewhere. Those files
  are not encrypted with an external key; how the two rules above apply
  to them is open ([ADR 0021](adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)).
- One exception to the rule on the encryption key
  ([ADR 0078](adr/0078-one-engine-secret-key.md), proposed; the owner
  approved its direction on 2026-12-22): without `CROFFLE_SECRET_KEY` the
  engine generates its own key and keeps it in a private file outside the
  AI home, never on the `ai-profiles` volume. See
  [Engine secret key](#engine-secret-key).
- MCP OAuth tokens ([ADR 0068](adr/0068-oauth-sign-in-for-mcp-servers.md),
  proposed), integration API keys, the secrets of channel connections,
  gateway registrations (send tokens and optional preview keys) and Web Push
  subscriptions are encrypted at rest under that key and kept out of PostgreSQL: each
  is one AES-256-GCM file on the `ai-profiles` volume (in `mcp-oauth/`,
  `integrations/`, `channels/`, or `notifications/` of the AI home,
  directories `0700`,
  files `0600`). PostgreSQL holds only non-secret metadata and the
  SHA-256 of a sign-in's `state`.
- AI login goes through the vendor CLI itself; credentials are never
  imported (owner direction, 2026-12-20). The sign-in URL or code may be
  shown to the user but is never persisted.

### Pairing and devices

- Device links have at least 192 random bits and invitations have 256.
  Store only SHA-256 digests. Attempts remain rate limited. App-issued links
  default to one use and five minutes but can be reusable, even without
  expiry ([0440](adr/0440-active-account-links.md), proposed). Treat a
  reusable sign-in link like a standing password to the entire account.
  Cancel exposed links and separately revoke unexpected devices or suspend
  unexpected members: cancellation cannot reverse earlier access.
- [Active links](rpc.md#active-account-links) show no credentials, only
  independent handles, kind, issuer, dates, reuse and count. A device claim ID is
  not authentication. Its digest prevents a retry from creating another
  device or account; anyone holding the token can submit a **new** claim.
  Delete the row and receipts on cancellation or single use. Expiry is
  checked on every read and claim; a deadline worker removes expired rows
  and catches up on restart. There is no link history. Existing device
  records, inviter attribution and backups are unaffected.
- A pairing request names the kind it expects; a token of the other kind is
  refused like an invalid one and is not spent
  ([ADR 0020](adr/0020-pairing-request-expected-kind.md), proposed).
- After pairing, each device receives its own key. Devices can be revoked from
  the app. Revoking a device, including signing it out, ends its own
  device/node links and member invitations, plus legacy links of its
  account with unknown issuers. Other devices' and new operator links
  survive. Suspension ends all open links of that account; demotion to
  member ends its invitations. Restoring privileges never restores links.
- Device keys survive a browser or app restart (owner clarification,
  2026-12-19): on the web encrypted under a non-extractable Web Crypto key
  in IndexedDB when available, otherwise in `localStorage`; in the native
  app only in the OS credential store, on macOS instead in a
  [private file](#m4-app-and-device-keys)
  ([ADR 0150](adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md),
  proposed), failing closed. The browser can also keep
  the non-secret theme choice (`croffle.theme`,
  [ADR 0033](adr/0033-remember-theme-on-this-device.md), proposed), the
  chat list's width (`croffle.pane-widths`,
  [ADR 0043](adr/0043-resizable-workspace-panes.md), proposed),
  Compact Mode (`croffle.compact-chats`,
  [ADR 0103](adr/0103-compact-mode-for-the-chat-list.md), proposed),
  the language (`croffle.language`,
  [ADR 0350](adr/0350-app-languages.md), proposed) and
  changed keyboard shortcuts (`croffle.shortcuts`,
  [ADR 0355](adr/0355-a-menu-on-every-right-click-and-shortcuts-to-change.md), proposed), and
  the [notification choice](#notifications) and browser-managed push
  subscription. The app saves no chat history in web storage. Browsers
  and operating systems can keep notifications, including their text and
  destination, outside that storage. This gives no protection against
  same-origin script or a
  plain-HTTP attacker
  ([ADR 0007](adr/0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys)).
- Nodes pair the same way and must be approved in the app with explicit
  per-node scopes (shell, files, screen, browser, mcp), by default for every
  bot ([ADR 0117](adr/0117-choose-which-bots-may-use-a-node.md), proposed).
- Permissions are open by default inside a paired engine. The owner
  directed on 2026-12-19 that approval follows
  a risk classification, not every shell command or write, and that any
  active device may decide; the classification itself is a proposed
  default ([M2 risky actions](#m2-risky-actions)). On 2026-12-20 the
  owner directed that the approval system stays but everything is
  allowed by default (proposed
  [ADR 0046](adr/0046-automatic-approval-by-default.md)). The same day
  the owner directed that this be configurable per bot: risky actions
  wait only when the bot's approval for that category is Manual
  ([Approval mode](#approval-mode), proposed
  [ADR 0053](adr/0053-approval-settings-per-bot.md)).
- The shared roster and event log for all of a person's active devices
  (owner direction, 2026-12-19) are scoped to their local account, not
  all users of one installation (multiple accounts directed 2026-12-26;
  [ADR 0163](adr/0163-local-accounts-and-friends.md), proposed).

### Telemetry

- Telemetry and crash reports are on by default, and the user is asked at
  first start with an explicit opt-out.
- Reports never contain secrets, tokens, keys, or user content (chat
  messages, screen contents, files, command output).

## Implementation boundaries

**Transport amendment, 2026-12-31:** the coordinated 1.0.3 switch replaces
paired app HTTP interfaces and `/ws` with the named methods in the
[active RPC inventory](rpc.md), including native callers and media.
Endpoint-shaped labels and HTTP-specific error/header descriptions in the
older feature reference below record retired interfaces and domain body
shapes; they do not expose live routes, require HTTP Bearer authentication
on `/rpc`, or authorize forwarding HTTP headers. Existing domain
permissions/limits still apply through direct RPC dispatch. The inventory
is authoritative for retained bootstrap, peer, external and static HTTP
surfaces. Integrated tests and real deployments remain unverified here.

What the code exposes. These are implementation defaults from
[ADR 0014](adr/0014-m1-workspace-and-tooling.md),
[ADR 0015](adr/0015-local-network-transport-and-ingress.md),
[ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md),
[ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md),
[ADR 0018](adr/0018-m4-app-client-shell-and-device-credentials.md),
[ADR 0019](adr/0019-m5-channels-hosted-push-and-telemetry.md),
[ADR 0020](adr/0020-pairing-request-expected-kind.md),
[ADR 0021](adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md),
[ADR 0022](adr/0022-node-onboarding.md),
[ADR 0023](adr/0023-agent-channel-tools.md),
[ADR 0031](adr/0031-bot-documents-memory-and-search.md),
[ADR 0033](adr/0033-remember-theme-on-this-device.md),
[ADR 0042](adr/0042-device-list-details.md), and
[ADR 0043](adr/0043-resizable-workspace-panes.md)
(all proposed; the owner approved parts of 0016, 0017, and 0019 as
defaults and directed the device key storage of 0018 and the main
points of 0021, 0022, 0023, and 0031), not decisions.
Node risks are summarized under [M3 nodes](#m3-nodes), those of the bots'
browsers under [Browsers for bots](#browsers-for-bots), app and device key
risks under [M4 app and device keys](#m4-app-and-device-keys),
channel and telemetry risks under [M5 services](#m5-services), those of
notifications under [Notifications](#notifications),
AI risks under [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts),
document and memory risks under [Bot documents](#bot-documents), chat
and group chat risks under
[Chat explorer and group chats](#chat-explorer-and-group-chats),
workspace and sharing risks under [Local accounts](#local-accounts)
and [Shared rooms](#shared-rooms), MCP
server risks under [MCP servers](#mcp-servers), risks of AI apps that
connect to a bot under [Connected apps](#connected-apps), and
network risks under [M6 engine egress](#m6-engine-egress).

In these descriptions, “any active device”, the shared roster, private
chats, approvals and access to bots and nodes always refer to **one
account's workspace**. They do not grant access across local accounts.
“Group chats” in the table are private groups of that account's bots.
For chats with other people, use the [shared room rules](#shared-rooms).

| Surface | Behavior |
|---|---|
| App RPC | Coordinated engine/web/native 1.0.3 switch (owner-directed 2026-12-31), guarded `/rpc` with `croffle.rpc.v1`: finite domain calls, typed actions/files, one resumable production log and resource invalidation. `/rpc/media` opens bounded media. No paired REST, `/ws` or 1.0.2 fallback. [App RPC](#app-rpc) and [active inventory](rpc.md) describe the contract, not verified deployment. |
| Local accounts and friends | [ADR 0163](adr/0163-local-accounts-and-friends.md) (proposed). `GET`/`POST /api/accounts` and `GET`/`POST /api/social` require an active device; usual origin and JSON rules, POST limits 128 KiB and 544 KiB respectively. See [Local accounts](#local-accounts). |
| Native app updates | `GET /api/app-versions` is public after ingress, with the usual origin and query restrictions and `Cache-Control: no-store`. Only two minimum versions, no account or installation data. See [Native app updates](#native-app-updates). |
| Federation | [ADR 0210](adr/0210-friends-across-engines.md) and [ADR 0301](adr/0301-change-the-federation-domain.md) (proposed). `GET`/`POST /api/federation` require a paired device; policy changes require owner or admin. Only `POST /api/federation/exchange` and the WebSocket `GET /api/federation/link` are for peer traffic. See [policy, verification and limits](#federation). |
| Shared rooms | [ADR 0159](adr/0159-independent-accounts.md) (proposed). `GET`/`POST /api/people` and `GET /api/people/pending` require a paired device. `POST /api/people/exchange` is a separate engine route with a room credential, no browser `Origin`. Both POST bodies: JSON up to 64 KiB; owner POST up to 120 s, exchange 10 s, exceptions to the general HTTP limits below. See [Shared rooms](#shared-rooms). |
| Engine ingress | By default, the client address must be loopback, private IPv4 (the three RFC 1918 ranges), link-local (IPv4 RFC 3927, IPv6 `fe80::/10`), or IPv6 ULA (`fc00::/7`); IPv4-mapped IPv6 is checked as IPv4. Unspecified, multicast, and broadcast addresses are always rejected. `CROFFLE_TRAEFIK_HOST` selects [Dokploy ingress](#dokploy-ingress) instead of the following direct and keyed rules. With `CROFFLE_PROXY_KEY`, non-loopback peers must send exactly one matching `X-Croffle-Proxy-Key` (constant-time compare) and exactly one `X-Forwarded-For` holding one bare IP; peer and client both pass the policy. Without a key, any `X-Croffle-Proxy-Key` or `X-Forwarded-For` is rejected. Both direct and keyed modes reject `Forwarded` and `X-Real-IP` and allow loopback without proof or `X-Forwarded-For`. In every mode, ingress rejections return `403` `{"error":"forbidden"}` and proxy headers are stripped after admission. |
| Engine HTTP | `GET`/`HEAD /healthz`: `200` when a database check succeeds within 2 s, otherwise `503` without error details. `POST /api/pair`, `GET`/`POST /api/bots`, `POST /api/bots/import`, `POST /api/bots/profile`, `GET /ws`, `GET /api/nodes`, `POST /api/nodes/pair`, `GET`/`POST /api/nodes/linked` (see Linked node), `POST /api/nodes/{id}/scopes`, `POST /api/nodes/{id}/name`, `GET /api/nodes/{id}/screen`, `GET /api/nodes/{id}/browser/{bot}`, `GET /api/browser/{bot}`, `GET /api/sessions/{id}/screenshots`, `GET /api/devices`, `POST /api/devices/{id}/revoke`, `GET`/`POST /api/telemetry`, `POST /api/telemetry/report`, `GET`/`POST /api/notifications`, `GET`/`POST /api/notifications/web`, `GET /api/notifications/binding`, `POST /api/notifications/preview`, `GET /api/ai`, `POST /api/ai/accounts`, `POST /api/ai/settings`, `GET`/`POST /api/ai/learning` and `GET`/`POST /api/ai/dreams` (see Learning settings and Dream ideas), `GET`/`POST /api/ai/permissions` (see Bot permissions), `GET`/`POST /api/ai/helper`, `GET`/`POST /api/ai/images` (see Accounts for pictures), `POST /api/ai/models`, `POST /api/ai/login`, `POST /api/ai/rename`, `POST /api/ai/remove`, `POST /api/ai/cancel`, `GET /api/jobs`, `GET /api/jobs/{id}` and `POST /api/jobs/{id}/stop` (see Background commands), `POST /api/documents`, `GET`/`POST /api/chat/tree`, `POST /api/chat/images` and `GET /api/chat/images/{cursor}/{index}` (see Images in chat), `POST /api/chat/files`, `GET /api/chat/files/{cursor}` and `GET /api/chat/files/{cursor}/{index}` (see Files in chat), `GET`/`POST /api/mcp`, `GET /api/mcp/nodes/{id}`, and `GET`/`POST /api/mcp/oauth` (see MCP servers, MCP through a node, and MCP OAuth sign-in), `GET /api/mcp/oauth/callback` and the fixed pages `GET /mcp/oauth/connected` and `/mcp/oauth/failed` (no device key; see MCP OAuth sign-in), `POST /api/mcp/oauth/callback` (device key; see MCP sign-in from the app window), the node link `GET /node`, and, when the web UI is loaded, `GET`/`HEAD` of `/`, the app's page paths, and `/assets/{name}` (see Engine web UI) are described below. Only the `POST` routes accept a body: `application/json` (else `415`; `POST /api/chat/images` takes `image/png` or `image/jpeg` instead), at most 1 KiB (else `413`; `POST /api/nodes/{id}/scopes`, `POST /api/nodes/{id}/bot-import` and both notification registration routes up to 8 KiB, `POST /api/bots/import` up to 32 MiB with notes or chats and 1 MiB otherwise, `POST /api/chat/images` up to 4 MiB, `POST /api/chat/files` up to about 20 MiB, `POST /api/ai/settings` and `POST /api/documents` up to 128 KiB, `POST /api/bots/profile` up to 648 KiB, `POST /api/ai/dreams` up to 64 KiB, `POST /api/chat/tree` up to 4 KiB, see Chat tree, and `POST /api/chat/archived` up to 8 KiB, see Archived chat discovery), unknown fields rejected. On `POST /api/*`, `GET /ws`, `GET /api/nodes/{id}/screen`, `GET /api/nodes/{id}/browser/{bot}`, `GET /api/browser/{bot}`, and `GET /api/sessions/{id}/screenshots`, an `Origin`, when present, must equal the request origin (scheme `http`, or `https` when Caddy with a valid proxy key sends `X-Forwarded-Proto: https` or [Dokploy ingress](#dokploy-ingress) validates HTTPS or WSS; `Host` authority, default ports normalized), else `403`; an absent `Origin` (non-browser client) is allowed. API errors are `{"error":"<code>"}` with `400`, `401`, `403`, `409`, `429`, or `503`. `POST /api/pair` also uses `422` to request a [profile for first owner setup or a member invitation](#pairing-with-a-profile). Everything else gets a fixed JSON error (`400` query string, except on `GET /api/usage`, `GET /api/jobs` and on a page path (see Engine web UI), `404`, `405`, `413` body, `414` URI over 2 KiB, `431` over 64 headers or 16 KiB head, `503` after 10 s, 60 s for `POST /api/chat/images` and `POST /api/pair`, 85 s for `POST /api/vault`, 90 s for `POST /api/chat/tree`, 120 s for `POST /api/bots/import`, 180 s for `POST /api/nodes/{id}/bot-import` and `POST /api/chat/files`). HTTP/1.1 only, 10 s header-read timeout, at most 512 connections. No CORS headers; `nosniff` and `no-referrer` on every response, and `no-store` plus a `default-src 'none'; frame-ancestors 'none'` CSP on every response except where the web UI sets its own (see Engine web UI). No debug endpoints. |
| Bot import | [Discovery, preview and creation](documents.md#import-api) require an active device in its own workspace. `POST /api/nodes/{id}/bot-import` returns matching folder paths and the names of OpenMausBot bots for discovery or relays matching node files for preview, including whole databases if history is requested. `POST /api/bots/import` creates a new bot, documents and archived private chats from selected text and inline images. See [Bot import](#bot-import) for exposure before and after review. |
| Engine web UI | `CROFFLE_WEB_ROOT` (at most 4096 bytes) names the built UI; unset means `web/dist` relative to the working directory, and the engine runs without UI when that directory does not exist, while a configured root that cannot be loaded stops startup. At startup the engine reads `index.html` and the regular files directly inside `assets/` into memory: names of ASCII letters, digits, `_`, `-`, and `.` (not leading, no `..`, at most 128 bytes) with a known media type (JavaScript, CSS, WOFF/WOFF2, SVG, PNG, JPEG, WebP, AVIF, GIF, ICO); directories, symbolic links, hidden and other files are skipped; at most 16 MiB per file, 64 MiB in total, and 1024 assets. Requests never touch the file system: `GET`/`HEAD` serves the same document at `/` and at the app's page paths only (`/chats`, `/chats/new`, `/chats/people`, `/chats/people/join`, `/chats/shared/<hex>`, `/chats/<id>`, `/chats/<id>/messages/<cursor>`, `/chats/<id>/screen/<node>`, `/chats/<id>/browser/<node\|default>[/bots/<id>]`, `/settings`, `/settings/<page>`, `/settings/bot-settings/<id>[/model-order\|images\|approvals\|permissions\|learning\|connected-apps\|app-inbox]`, `/settings/<page>/items/<item>` for a fixed list of pairs, and the details listed next; IDs and cursors are positive decimals without leading zeros, IDs up to 9007199254740991 and cursors up to 9223372036854775807, a page name is lowercase ASCII words joined by single hyphens, at most 32 bytes; details under `/settings/` are `nodes/<id>[/scopes]`, `devices/<id>`, `ai-accounts/<id>[/edit]`, `ai-accounts/new`, `schedules/<id>[/edit]`, `schedules/new`, `schedules/bots/<id>`, `channels/<hex>[/answers\|access\|bots\|setup\|events]`, `channels/new[/discord\|slack\|incoming\|outgoing]`, `mcp/<hex>[/access\|signin]`, `mcp/new`, and `integrations/app_<hex>[/access\|edit]`, where `<hex>` is 32 lowercase hex digits), and `/assets/{name}` an exact loaded name without a query string (else `400`). The only query served with a page is `bots` on `/chats/new`, as in `/chats/new?bots=7,3`: 1 to 64 different IDs separated by literal commas, the lead first. A page path with any other query gets `303` with `no-store` and a relative `Location` of only that checked path, on `/chats/new` with the checked IDs of a single valid `bots` field in their order (its commas may arrive as `%2C`); all other fields, and an invalid or repeated `bots`, are dropped and never echoed. Every other path, including other shapes such as `/chats/0` or a trailing slash and unknown `/api/` routes, stays a JSON `404`, with no general fallback document. Only the shape is checked: the answer never tells whether a chat, message, bot, page, or Settings entry exists. The document has the CSP `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self' ipc: http://ipc.localhost; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'` (no inline script or style, no third-party origin; `ipc:` and `http://ipc.localhost` are the Tauri IPC endpoints), `no-store`, and `Cross-Origin-Opener-Policy: same-origin`; assets get `Cache-Control: public, max-age=31536000, immutable` except for the Web Push worker `/assets/notifications.js` (`no-store`); both get `Cross-Origin-Resource-Policy: same-origin`. Load errors name neither paths nor contents. The app declares the visible viewport's height and offset as CSS lengths in one style sheet it constructs (`document.adoptedStyleSheets`; proposed [ADR 0059](adr/0059-phone-chat-in-the-visible-screen.md)), not as inline style, and the CSP is unchanged; that every browser engine allows this under `style-src 'self'` is not verified, and without adoptable sheets the layout falls back to `100dvh`. After a reconnect the app fetches `/` once, uncached and without its device key, and only compares the names of the files under `/assets/` in it to suggest a reload ([ADR 0319](adr/0319-suggest-a-reload-after-an-update.md), proposed). |
| Pairing and device keys | `croffle-engine pair <device\|node> [origin]` prints `<origin>/#pair=<token>` on stdout only. The base URL must be `http(s)://host[:port]` without credentials, path, query, or fragment; plain `http` only for `localhost` or loopback, private, link-local, or ULA IP literals. Tokens: 32 bytes (64 lowercase hex, see [routing](#local-accounts)), single-use for five minutes by default, bound to account and kind, stored only as SHA-256. Operator and node links always use these defaults. For ordinary links (not [first owner setup or member invitations](#pairing-with-a-profile)), `POST /api/pair` takes `{"token","kind":"device"\|"node"}` plus a [device claim ID](rpc.md#active-account-links) for reusable links, with `kind` mandatory (proposed [ADR 0020](adr/0020-pairing-request-expected-kind.md)), and returns `{"id","key","kind"}`; the key (32 bytes, hex) is shown once and stored only as SHA-256. The token is redeemed only for the requested kind, in the transaction creating the credential. The wrong kind gets the same `401` `unauthorized` as an unknown, cancelled, spent or expired link and creates nothing. Every redemption attempt, including malformed and wrong-kind tokens, counts against fixed 60 s windows in PostgreSQL: 10 per source (IPv4 address or IPv6 /64) and 100 in total, then `limited` without touching the token. Keys are checked against the database on every use: unknown or revoked → `unauthorized`, wrong kind → `forbidden`. A node starts pending, with no scopes, until it is granted some (see Node grants). `NodeInvite` with exactly `{}` from an active device (node keys `403`) returns `{"token"}` (no-store), a node-kind token; at most 5 unexpired node tokens may exist when the app asks (tokens from the CLI count but are not limited), else `429` `limited`; the token is neither logged nor put into an event ([ADR 0022](adr/0022-node-onboarding.md), proposed). |
| Linked node | [ADR 0138](adr/0138-desktop-menu-and-linked-node.md) (proposed; risks in [Node in the desktop app](#node-in-the-desktop-app)). A device may have one linked node, the node of its own computer. `GET /api/nodes/linked` answers `{"device_id","node_id":n\|null}` for the calling device. `POST /api/nodes/linked` with exactly `{}` answers `{"token"}`, single-use, valid for 5 minutes, stored only as SHA-256, and good only for a new node linked to that device; a new one replaces the earlier one, and while the device has a linked node it is `409` `conflict`. Both need an active device key (a node key gets `403`). `POST /api/pair` with kind `node` redeems it under the limits above; the node starts pending like any other. The device is taken from the key alone, never from a name or address, and no existing node can be linked. `croffle.devices.linked_device_id` (migration `0077`) is unique and refers to the device, so deleting the device deletes its linked node and its grant with it; deleting the node leaves the device. The tokens are in their own table, `croffle.linked_node_invites`, so an older engine refuses them instead of pairing an unlinked node. The link gives neither side any rights. |
| Operator CLI | `croffle-engine devices` prints `id kind active` per active device or node, oldest first, no keys; revoked ones no longer exist and are never listed. `croffle-engine revoke <id>` deletes that device or node (idempotent: a number already removed succeeds again; a number never issued fails) ([ADR 0042](adr/0042-device-list-details.md), proposed); `croffle-engine grant <id> <shell,files,screen,browser\|none>` sets the scopes of an active node (distinct lowercase names, comma-separated; `none` withdraws all; any other ID fails with `invalid`); it leaves the node's bots as they are. There is no credential import (removed in M6); AI accounts log in through the app. Every command needs `DATABASE_URL`, applies migrations first, and exits `0`, `1` (failure), or `2` (usage). The CLI talks to the original database directly and is trusted. Its device commands apply to the original workspace, even after ownership transfer. Devices list and revoke through the app routes below (Device management). |
| Device management | `GET /api/devices` returns the active devices and nodes only, oldest first, as `[{"id","kind":"device"\|"node","paired_at","last_ip","client","last_connected_at","name","hostname"}]`, never with key material ([ADR 0042](adr/0042-device-list-details.md), proposed; `name` and `hostname` are a node's names, `null` for devices, see Node names; a linked node also has `linked_device_id`, see Linked node): times are Unix epoch milliseconds (`paired_at` always set, `last_connected_at` `null` until a connection is recorded), `last_ip` a full address string or `null`, `client` a fixed label or `null`. Active means the key is accepted, not that the device or node is connected now. A successful pairing stores the ingress-admitted client address (the forwarded one in trusted-proxy mode, IPv4-mapped IPv6 as IPv4, not the rate limit's `/64`) and, for a device, the label; a successful authenticated `/ws` device connection or `/node` node connection replaces both and sets `last_connected_at`. Refused or failed authentication, the screen relay, other API calls, and socket messages write nothing; rows from before migration `0022` stay `null` until their next such connection. The label comes from the `User-Agent` header through a fixed allowlist, "<Browser> on <OS>" (Edge, Opera, Samsung Internet, Firefox, Chrome, Safari; iPhone, iPad, Android, ChromeOS, Windows, macOS, Linux), or one of the two alone; otherwise, and for nodes, `null`. The raw header is never stored, logged, or returned. Each value is overwritten in place and deleted with the row; there is no history, event, or log line for it. `POST /api/devices/{id}/revoke` with exactly the body `{}` deletes that device or node (the caller itself included) from `croffle.devices`, with its key hash, details, a node's grant, and a device's linked node, and answers `200` `{"id"}`; repeating it, or revoking a number removed earlier, gives the same answer, and a malformed ID or a number never issued is `invalid`. History keeps the removed number in `croffle.actors` (see Engine database); nothing else about the device, nor when or by whom it was revoked, is kept. Both need `Authorization: Bearer <key>` of an active device (a node key gets `403`) and follow the JSON and `Origin` rules above. Live connections of a revoked key close at their next check (about 2 s), and the key is then refused like any unknown key. Any active device may revoke any device or node, the same trust as approvals and grants. |
| Shared conversation | One bot and session roster and one event log per workspace; every active device of that account sees all of it except channel messages (see Channel messages). Since migration `0026` a bot may have many chats (sessions) and a group chat is one session shared by its members ([ADR 0047](adr/0047-chat-explorer-and-group-chats.md), proposed; see Chat tree and Group chats). Fresh owner and member workspaces have no bots. Neither `GET /api/bots`, `GET /api/chat/tree` nor opening `/ws` creates a bot or session ([ADR 0186](adr/0186-explicit-bot-creation.md), proposed). `GET /api/bots` returns `[{"id","name","session_id"}]` (one primary chat per bot) or `[]`. `POST /api/bots` `{"name","ai"?}` creates a bot and its primary chat and returns `201` `{"session_id"}` (`ai`: see AI settings); both need `Authorization: Bearer <key>` of a device (a node key gets `403`). Bot names are 1 to 64 characters without control characters; at most 64 bots (else `limited`). One AI turn at a time per session, held by a 65-minute database lease; turns of different bots and sessions run concurrently. A `SendChat` for a busy session is queued in the engine's memory, first in, first out, at most 8 socket messages per session with the running one, across all devices (else `limited`, nothing stored), and runs as a later turn; plain chat stores its `user` event at once, after the earlier message's `user` and `ai_started`, and a node action is stored only when reached, through the same risk and approval checks. Only eligible direct messages can resume after a restart ([0419](adr/0419-engine-updates.md)); typed node actions are never replayed. A message whose device is revoked before its turn runs nothing more (its sender, if connected, gets `unauthorized`); its stored `user` stays unanswered. Other senders (no socket) still get `conflict` while a turn runs, as does a queued message that reaches a lease held outside the queue ([ADR 0037](adr/0037-send-during-a-reply-and-paged-history.md)). A turn appends `ai_started` (empty text, or for a queued message or a group message whose answering bots were selected the decimal cursor of its stored `user` event, same session, bot, and actor, except that a selected group member's names that event under its own bot, and a group member asked by another member names the user's event under its own bot (see Group chats); its cursor is the turn and is stored on the session), `ai_tool` events for CLI tool calls (each run of reply text before one preceded by `ai_boundary`, see Event log), `ai_fallback` before each further account, coalesced `ai_delta` events of at most 16 KiB, and then either `assistant_part` events plus one `assistant` event whose texts together are the full reply, or `ai_cancelled` (empty) or `ai_failed` (a fault code: `unavailable`, `interrupted` for a turn an earlier engine process left open, `unauthorized`, `limited`, `invalid` for credential-shaped CLI text, rarely `conflict` or `forbidden`). Output beyond 4 MiB fails the turn with `limited`, without truncation; a turn lasts at most 61 minutes. `POST /api/ai/cancel` `{"session_id","turn"}` → `{"ok":true}` from any active device marks the running turn cancelled (`409` when `turn` is not the session's running turn); the turn checks for cancellation and for revocation of its device every 250 ms, kills the CLI, and ends with `ai_cancelled` or `ai_failed` `unauthorized` (no reply stored); a cancellation recorded before the end wins over a finished reply. At startup every open turn fails with `interrupted` (`unavailable` before [ADR 0048](adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md), proposed; no tool call runs again), its pending CLI approvals are denied as `expired`, and its lease is freed; a turn left open by a dropped run is closed the same way, but with `unavailable`, when its session's next message arrives. Every stored event carries `actor_id`, set by the engine from the authenticated device. |
| Chat tree | `GET /api/chat/tree` and `POST /api/chat/tree` ([ADR 0047](adr/0047-chat-explorer-and-group-chats.md), proposed) need `Authorization: Bearer <key>` of an active device (none, unknown, or revoked → `401` `unauthorized`; node key → `403` `forbidden`). `GET` returns `{"folders":[{"id","title","archived","closed"}],"chats":[{"id","bot_id","members","title","folder_id","pinned","archived","activity"}],"order":[{"kind":"chat"\|"folder"\|"room","id"}]}` (since [ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md), proposed: folders belong to no bot, and `order` holds each chat, folder and listed room once, those placed by hand after newer ones) with IDs and `activity` (the cursor of the chat's newest event other than its creation and channel messages, or 0) as JSON numbers, and no primary flag; `members` is empty for a direct chat and lists every bot of a group chat, the lead included, and nothing else marks or links group chats; a chat with a user message or finished reply also has `last_message`, `{"cursor","kind","bot_id","actor_id","created_at_ms","text"}` ([ADR 0103](adr/0103-compact-mode-for-the-chat-list.md), proposed), with `kind` `user` or `assistant`, `actor_id` 0 when there is none, and `text` its start on one line, at most 120 characters, of a reply split by steps the start of its last message ([ADR 0309](adr/0309-previews-show-the-last-message.md), proposed), a typed node command cut after its verb and node (`/run@2`) without path, arguments, or contents, and never a tool step, approval, or channel message, and, only for a message with images or files, `image_count` or `file_count` (1 to 6), when `text` may be empty ([ADR 0113](adr/0113-images-in-chat-in-both-directions.md) and [ADR 0318](adr/0318-files-in-chat.md), proposed); a chat whose title is still "New chat" is listed under the start of its first user message. `POST` takes one of `{"op":"chat","bot_id","members","title","folder_id"}` (a new, independent chat each time, also with the same members as another), `{"op":"folder","title"}`, `{"op":"rename","kind","id","title"}` (`kind` `chat` or `folder`), `{"op":"move","kind","id","folder_id"}`, `{"op":"reorder","kind","id","target_kind","target_id","after"}`, `{"op":"pin","id","pinned"}`, `{"op":"archive","kind","id","archived"}` (`kind` `chat` or `folder`), `{"op":"fold","id","closed"}` (a folder closed or open on all of the account's devices, [ADR 0399](adr/0399-closed-folders-on-every-device.md), proposed), `{"op":"organize"}`, or `{"op":"undo_organize","id"}` (see Chat titles and Organize), JSON of at most 4 KiB, and answers `{"id"}`; it may take up to 90 s, because `organize` waits for the helper model. Titles are 1 to 80 characters after trimming, without control characters, and pass the secret guard; folders hold chats of any bots. Under [ADR 0211](adr/0211-organize-folders-first.md) (proposed), only nested folders have a numeric `parent_id` in `GET`. Creation stays top-level. `move` accepts `kind` `chat`, `folder` or `room` and `folder_id` naming a folder in the same workspace or `null` for the top level. Folder moves include descendants; cycles and moves exceeding eight folder levels (top level is one) are invalid. Members are empty or 2 to 64 distinct existing bots including the lead (`bot_id`) and never change. A bad title, member list, or field, an unknown ID, or an item placed next to itself is `400` `invalid`; more than 4096 listed chats or 1024 folders is `429` `limited`. Chats made only for a channel are not part of the tree (see Channel messages). Each change appends a `chat_tree` event with bot, session, and approval `0`, empty text, and the device as actor; titles never enter the event log or logs. Archiving is a flag that hides an item (and, in the app, what is below an archived folder); it deletes nothing, and archived chats stay readable and writable. Any active device may read and change its workspace tree. A chat created with the title "New chat" (after trimming) is named once by the helper model; any `rename` of a chat by a device ends that, whatever the new title. A folder groups chats for display only: it changes no chat's bots, context, or history. Once [friend and group chats are read from the log](#friend-and-group-chats-in-the-chat-log), they are among `chats` for a page that knows them. |
| Shared rooms in the chat tree | [ADR 0222](adr/0222-private-order-for-shared-rooms.md) and [ADR 0224](adr/0224-private-folders-for-shared-rooms.md) (proposed). `GET` also includes `"rooms":[{"id":17,"room_id":"example","folder_id":4}]`, omitted when empty. Only open local copies in Chats qualify, never private worker threads or closed history. Omit `folder_id` at the top level. Keep mappings under archived folders so clients can hide the whole branch rather than show its rooms at the top level. Migration `0112` gives each copy a numeric `roster_id` (the tree's `id`); `chat_order.room_id` references that key, not the opaque room identifier. Use this number in `{"op":"move","kind":"room","id":17,"folder_id":4}` (or `null` to move out to the top level) and for either side of `reorder`. No room pin, rename or individual archive. Migration `0114` stores the folder on the local copy. Neither order nor folder membership enters room posts, federation or AI requests. |
| Chat titles and Organize | Proposed [0412](adr/0412-persona-aware-organize-and-automatic-filing.md) amends 0074/0155/0176/0225/0383/0391. **Titles:** one helper request from the first user message, at most 4000 bytes and no node action; one-line guarded title of 1–80 characters, not "New chat". Manual renaming wins; failures are not retried. With automatic filing enabled, the same request includes bounded existing paths, eligible other-chat titles and bot identity hints; see [automatic filing](#automatic-first-message-titles-and-filing). **Manual Organize:** `ChatTreeChange` `{"op":"organize"}` offers up to 150 eligible private chats, loose or previously machine-filed, never shared rooms, pinned/hidden/archived/channel-only or manually placed chats. Connected-app chats may supply only safe saved title and bot/profile data, never message bodies or message-derived topics; automatic filing excludes them. Archived ancestry is excluded. Existing destinations require the same specific project/product/topic; two loosely related chats may form a new root folder. The 64 KiB prompt includes at most 8 KiB of folder data and bounded bot profiles; [disclosure details](#group-chats-and-manual-organize). Source/destination paths and chat snapshots are rechecked under the tree lock; concurrent manual choices win. Stable folders-first ordering remains, preserving rooms among sibling chats. A positive result ID identifies undo, including order-only changes; 0 means no change. Helper failures are surfaced only if neither filing nor ordering changed. `{"op":"undo_organize","id":…}` restores exact previous parent IDs and recorded order once within one hour, atomically or with `conflict`; conflicting placement/order changes, pins, hides, archives or unavailable required folders can prevent it. Undo checks required current/previous folder visibility and IDs, not saved preexisting ancestor titles or paths. Latest manual undo is independent of automatic records; discover all unexpired automatic IDs in `ChatTreeGet.auto_organize_undo_ids` (some may conflict). Migration `0217` adds columns only. One empty-text `chat_tree` event announces a change; diagnostics contain counts/size/outcome only, never titles, profiles, excerpts, keywords or IDs. |
| Helper model | [ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md) (proposed). `GET /api/ai/helper` → `{"account_id":number\|null,"model"}`; `POST /api/ai/helper` with exactly that body stores and answers it (active device key; a node key `403`). `null` with `""` is Automatic; `""` with an account is its CLI's default model. An unknown account, a model without an account, or a malformed model is `400` `invalid`; an account that is not signed in `409` `conflict`. Automatic tries the first signed-in Codex account whose CLI reports a Luna model, then every signed-in account in ID order with its CLI's default, moving on only while nothing was produced. A chosen account runs alone and is never replaced, also after it signed out or was removed; helper runs then fail until another choice is saved. Runs are one-shot like Capture: no tool, channel helper, automatic memory context or stored provider session, at most 3 at a time and 80 s each, waiting included. Naming/Organize may receive bounded SOUL identity snippets as explicitly untrusted descriptive data ([0412](adr/0412-persona-aware-organize-and-automatic-filing.md)), never MEMORY or USER; a credential-shaped answer is refused. |
| Group chats | A private group ([ADR 0047](adr/0047-chat-explorer-and-group-chats.md), proposed) is answered by its lead unless matching mentions anywhere in the user's prose select bots: longest exact case-sensitive `@Name`, `@#<id>`, or lowercase `@all` for group members, lead first, deduplicated in order ([ADR 0064](adr/0064-several-group-members-answering-at-once.md), amended by proposed [0377](adr/0377-mentions-anywhere-and-multiline-answers.md)). There is no restriction before `@`, including Korean; afterward the token needs Unicode whitespace, the end, or `,!?;:，。！？、`, with `.` allowed only before whitespace or the end, so an email-domain prefix doesn't match. Unknown or ambiguous leading mentions remain `invalid` before storage; unknown inline text routes nothing. Any bot of the account can answer as a [guest](#guest-bots) without joining (proposed 0288); `@all` still means members only. The picker is a convenience, never an access boundary. The text is stored and sent as typed, once. Its `user` event carries the (first) addressed bot's `bot_id`, and every reply event its own bot's. If the finished `assistant` reply of a turn answering that message starts, after whitespace, with such a mention of exactly one other member followed by whitespace and non-blank text ([ADR 0054](adr/0054-one-visible-question-between-group-members.md), proposed), that member gets exactly one more turn in the same group for the same device, with the user's message as typed as its prompt and the question as the newest transcript entry; its `ai_started` text is the decimal cursor of the user's `user` event, also when the first turn answered at once, while its events carry its own `bot_id`; the engine decides that follow-up while running the first turn, never from stored events (since ADR 0064 a differing `bot_id` also marks the members of a batch). No new event, `user` event, or wire field is written. The asked member's reply never starts another turn; a mention of the replying bot itself, a non-member, an ambiguous name, or with nothing after it, a mention later in the reply, and failed or cancelled turns start nothing and are not errors. Since ADR 0064 such a reply may name several members or `@all` (the replying bot skipped), who all answer, but only the reply to a message that one bot alone answers (the lead or one mentioned member) is checked, and no reply of a batch asks further. **Room call** ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md), proposed; reference in [documents.md](documents.md#agent-tool-room)): the turn of that same bot, and no other, may name members with the agent's `/room call <id> …` or `/room call all`, without text and without an approval; the engine checks each at once (a member of this group, not the caller) or refuses the whole call. The called members, joined with those a leading mention asks and each once, start as that one follow-up batch only after the caller's non-empty reply is stored, for the same device while it is active, and can neither call nor ask. The calls are kept in the engine's memory for the running turn and never read from text or stored events. They are logged as `ai_tool` `/room call <id> …` and `result` `ok`, or, refused, as `ai_tool` `/room call` and `error` `invalid` or `forbidden`. One reply at a time per group through the usual lease and queue of at most 8, where several addressed or asked members answer concurrently as one batch: one `ai_started` per member in one transaction, all naming the same `user` event, at most one live turn per bot, the others beside `ai_turn` in `sessions.parallel_turns` (migration `0031`), each with its own time limit and ending; Stop sets the session's one cancellation flag and stops the whole batch, and queued messages wait for all of it. Paged history as in a direct chat. Since [ADR 0063](adr/0063-group-chat-bots-with-direct-chat-tools.md) (proposed) typed commands are recognized only at the start after the existing leading mention prefix, never by removing inline mentions or scanning command arguments: `/run`, `/read`, `/write`, and `/computer` are node actions of the addressed bot (the lead, or the mentioned member) under that bot's approval policy, and the stored text keeps the mention. With more than one addressed member, a typed node command is `invalid` (ADR 0064), never run once per bot. Every member, the lead and one mentioned alone included, answers on its own saved steps: any group message carrying a `ChatModel` choice is `invalid`, and nothing is stored or started (ADR 0085). Each turn runs in a fresh CLI session (never stored or resumed) on the answering bot's own steps with fallback, given a `<croffle-group>` block: that bot's name and SOUL, the members' numbers and names, for a turn that may call others (ADR 0085) also a bounded excerpt of each other member's SOUL, and up to the 40 newest user messages and finished replies before the current message (no deltas, tool output, approvals, channel text, failed, cancelled, or later queued messages), each clipped to 2000 bytes, at most 24 KiB in all, one escaped JSON line per message naming its speaker, marked untrusted data. It is never given MEMORY, USER, other documents, or any direct chat's history as context. Otherwise the turn is a direct chat turn (ADR 0063): the same `croffle` tools (node actions, channel tools and helper, `/doc`, `/history`, `/task`, `/skill`, `/nodes`, `/schedule`, `/bots`, `/mcp`, and `/room call`), built-in guidance, memory skill, and active skill index, with the same device, live turn, bot, membership, secret guard, classifier, and approval checks under the acting bot's policy, so a Manual category asks as in a direct chat and nothing is approved because it is a group; approvals and their events name the acting bot, not the lead. `/history` reads that group chat, with speakers; `/doc` reaches the acting bot's documents and USER by ID; a schedule is delivered in the group as the bot that created it; `/bots` briefs go to the targets' primary chats and the report returns to the group as the delegating bot. Automatic learning neither reads group chats nor counts them as activity. In a direct chat, `/history` still reads only that chat. |
| Chat history | `POST /api/chat/history` with `Authorization: Bearer <key>` of an active device (missing, unknown, or revoked → `401` `unauthorized`; node key → `403` `forbidden`), JSON only (else `415`), body at most 1 KiB (else `413`), exactly `{"session_id","before"}` or `{"session_id","after"}` with integer cursors (`session_id` and `before` above 0, `after` 0 or above; an unknown session, both or neither cursor, `null`, or an extra field → `400` `invalid`). Returns `{"events","more"}`: up to 40 events of that session nearest the cursor in that direction (exclusive), channel messages left out (see Channel messages), oldest first, with the wire `Event` fields in snake_case (including `created_at_ms`, a JSON number, 0 for an unknown time, `image_count` and `file_count`, 0 for most, and `call_id`, the cursor of the `ai_tool` event a `result` or `error` answers, 0 where it names none or it is not known; the app reads a missing field from an older engine as 0), and whether more exist beyond them. Read-only and not rate limited; the usual 10 s request bound applies. Any active device may read every session, as on the socket. Indexes from migration `0020_chat_history.sql` ([ADR 0037](adr/0037-send-during-a-reply-and-paged-history.md)). |
| Message search | [ADR 0317](adr/0317-search-message-contents.md) (proposed). `POST /api/chat/search` with `Authorization: Bearer <key>` of an active device (missing, unknown, or revoked → `401` `unauthorized`; node key → `403` `forbidden`), JSON only (else `415`), body at most 1 KiB (else `413`), exactly `{"q","before"?}`: `q` 2 to 256 characters after trimming, at most 8 words, no control characters, `before` above 0 (anything else, `null`, or an extra field → `400` `invalid`). Returns `{"results":[{"cursor","session_id","bot_id","role","created_at_ms","snippet"}],"next","partial"}`: at most 20 messages with every word, newest first, with about 200 characters of their stored text, except valid chat links display `#title` from the once-decoded selected label without a lookup. Stored messages are unchanged; snippets remain untrusted like the message itself. Searched are user messages, stored replies and imports of the chats in the chat tree, so the device could read each of them anyway; never chats marked `channel_only`, of deleted bots, or archived themselves or by a folder, nor shared rooms, tool calls or results. Words are bound as parameters and compared literally, so `%` and `_` are no wildcards. A page takes about 2 s at most before it answers with `partial`; the database ends each statement after 2 s, and two searches run at once per engine while others wait. Neither the query nor what it found is stored or logged. Friend and group chats are searched as described [below](#friend-and-group-chats-in-the-chat-log). |
| Archived chat discovery | Owner-requested 2026-12-31; used by the owner-confirmed Settings archive list, details and opt-in message search ([ADR 0384](adr/0384-settings-as-a-wide-screen.md), proposed technical details). `POST /api/chat/archived` requires an active device in its own account (`401` missing, unknown or revoked key; `403` node key), same-origin rules, JSON only (`415` otherwise), at most 8 KiB (`413` otherwise, allowing a fully escaped multibyte query and echoed title cursor). An empty object lists the archive. Optional fields: `q` uses Message search's validation (trimmed 2–256 characters, up to 8 words, no controls); `search_messages` is a boolean, default `false`, opting into message text and matching-message snippets; `archived_by_folder` is an optional boolean (`true` requires an archived folder ancestor, even if the chat is also archived itself; `false` excludes every such chat; absent includes either); `bot_id` is a positive ID matching a direct bot or any group member; `folder_id` is a positive immediate folder ID, explicit `null` for the root, or absent for every folder (it is not a subtree filter); `kind` is `direct` or `group`; `created_from_ms`, `created_to_ms`, `archived_from_ms`, `archived_to_ms` are nonnegative Unix milliseconds, lower bounds inclusive and upper bounds exclusive, with `from < to` when both exist; `sort` is `activity_desc` (default), `created_desc`, `created_asc`, `archived_desc`, `archived_asc` or `title_asc`; `limit` is 1–100 (default 20); `after` is the preceding response's `next` object echoed unchanged with the same filters and sort. Unknown fields, explicit `null` other than `folder_id`, malformed cursors, and invalid bounds give `400` `invalid`; unknown bot or folder IDs simply match nothing. Returns `{"chats":[{"id","bot_id","members","bots":[{"id","name"}],"title","folder_id","folder_path":[{"id","title","archived"}],"archived","archived_by_folder","archived_at_ms","created_at_ms","activity","message_count","first_message_at_ms","last_message_at_ms","last_activity_at_ms","last_message","message_match"}],"next":object\|null}`. Bots are lead first; direct chats have empty `members`. `title` is the tree's displayed title; `folder_path` is root first, empty at the root. `archived` is the chat's own marker; `archived_by_folder` includes any archived folder ancestor. Included are private bot chats archived by either means, never hidden chats (even under archived ancestors), channel-only sessions, retired chats/bots, shared rooms or folders as results. By default every query word must occur literally, case-insensitively, together in the displayed title, one bot's name (any group member), or the complete root-first folder path joined with ` › `. With `search_messages:true`, all words together in one eligible message event also qualify. Korean substrings, `%`, `_` and punctuation are literal, with no Unicode normalization. Message kinds and split-message limitations are those of Message search; retracted records, tools, streamed deltas, notices, scheduled prompts and image captions are not searched. `message_match` is `null` unless `search_messages:true`, a nonempty valid `q` exists, and an eligible message matches; otherwise it is `{"cursor":number,"bot_id":number,"role":"user"\|"assistant","created_at_ms":number,"snippet":string}`, for the newest matching event, even if metadata also matches. Its snippet uses Message search's approximately 200-character window around the match and is untrusted message text; imported chunks name their terminal message cursor and date. IDs, event cursors, counts and times are JSON numbers, never strings. `last_message` remains available independently as the tree's exact preview object, or `null`, including its command-argument redaction, last split-reply segment and attachment counts. `message_count` counts logical user messages and completed replies/imports once, not their `_part` chunks or attachment/tool/stream events. First/last message dates are the earliest/latest known dates of those logical messages; unknown dates are `null`, not zero. Creation is the engine's chat creation time, while imported messages keep their untrusted source dates. `activity` uses the tree's event exclusions; its date is nullable. Migration `0179` records future chat/folder archive transitions, including newly imported chats; historical archive dates remain unknown. `archived_at_ms` is the latest known timestamp among the chat's current archive marker and those of its current folder ancestors, not when the chat was moved into that branch; it is `null` when none is known. Restoring clears that marker's date; repeating archive preserves it. Date filters omit unknown archive times. Both archive-date sorts put unknown times last; all numeric ties use chat ID in the sort direction, and title sort uses bytewise (`C`) title order then ascending ID. `next` has `{"id":number,"number":number,"title":string,"sort":string,"through":number,"max_id":number,"unknown":boolean}`: a keyset, not an offset. `unknown` distinguishes unknown archive dates in ascending archive-date order without an unsafe large-number sentinel. Clients must echo the whole cursor opaquely, including any JSON-escaped whitespace in a displayed title; title cursor keys accept up to 480 UTF-8 bytes and exclude NUL. Its first-page chat/event high-water marks exclude new chats/messages from later pages and keep their activity, counts, previews and message matches stable. Renames, folder/archive changes and retractions remain live between requests; paging is not a durable snapshot. Each page uses a read-only consistent database snapshot, a 2 s limit per statement and 6 s processing deadline, two pages at once; oversized/rare searches can return `503` `unavailable`, not incomplete results. Neither queries nor results are stored or logged, no model runs, and nothing is restored. Active `/api/chat/search`, the existing tree restore API, and the app's restore-before-opening behavior are unchanged. Friend and group chats are listed as described [below](#friend-and-group-chats-in-the-chat-log). |
| Event log | The log (`croffle.event_records`) is append-only: a trigger refuses deletes and every update but two marks: that of [messages taken back](#forked-chats-and-messages-taken-back), and that of [deleted posts](#friend-and-group-chats-in-the-chat-log), which nothing removes. `croffle.events`, the view readers use, leaves both out, and the posts of friend and group chats too. Only the readers that a test lists use the wider views `croffle.chat_events` and `croffle.chat_sessions`. A transaction-scoped advisory lock taken before cursor allocation keeps one writer across instances. Events are validated against the wire schema before storage. Since migration `0027` each event carries `created_at_ms`, the database clock (`clock_timestamp()`) in Unix milliseconds at append, except for [imported messages](#bot-import), which carry untrusted source times. Earlier events read 0 (unknown) and are never backfilled. The wire `Event` carries it as field 8, valid from 0 to 8 640 000 000 000 000 ([ADR 0052](adr/0052-date-dividers-and-event-times.md), proposed). AI output is stored as coalesced `ai_delta` events (M6); there is no unstored delta. An `ai_boundary` event before a tool call holds only a decimal UTF-16 offset into the reply, never text, the command, or its arguments; because it counts text the secret guard still holds back, it can reveal the length, not the content, of text the guard later refuses ([ADR 0048](adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md), proposed). Text that arrives from a CLI, a node, or a channel passes the secret guard before it is stored (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)). Settings changes are `settings_changed` events whose text is the key. Of images in chat an event holds only their number (`image_count`, field 9), never bytes, addresses, file names, or upload IDs (see Images in chat). The same holds for files (`file_count`, field 11, see Files in chat). Since migration `0132` the `result` or `error` of a tool call that needed no approval carries `call_id` (field 10, never negative), the cursor of its `ai_tool` event in the same log ([ADR 0302](adr/0302-parallel-tool-calls.md), proposed). It holds no content, and older events read 0. |
| Retired WebSocket `/ws` (historical reference, not an active endpoint) | The old transport required subprotocol `croffle.v1` (else `400`), no query string, `Origin` checked as above. The first frame must be a binary `Authenticate` within 10 s (else `unauthorized`, close 1008). Text, malformed, non-canonical, or unexpected frames (including a second `Authenticate`) get `invalid` and close 1007; frames over 64 KiB drop the connection. Unknown or revoked key → `unauthorized`, node key → `forbidden`, cursor beyond the log → `conflict`, each with close 1008. The device is checked again before every delivery (each wake and each 2 s poll) and every action, so a revoked device is closed within about 2 s. A cursor above 0 replays everything after it in pages of 100; cursor 0 sends one snapshot of the newest 100 events of the engine, preceded when older by running turns' `ai_started`, the assignment trigger and at most the latest `assistant_images` for each running visible turn, and `approval_requested` for the 40 newest pending approvals ([ADR 0127](adr/0127-notifications-on-mac-iphone-and-web.md)); then `Ready`, whose `chat_account_override` (field 3, [ADR 0040](adr/0040-account-and-model-for-this-chat.md)) is `true` from an engine that honours `ChatModel.account_id`; the web client sends no message with an `account_id` to an engine whose `Ready` lacks it, which would otherwise ignore the field and answer from the saved steps, and keeps the text instead. `SendChat` may carry `model_override` (`ChatModel {provider, model, effort?, use_saved_model, fast?, account_id?}`, [ADR 0029](adr/0029-per-conversation-model-choice.md), fields 3 to 5 [ADR 0034](adr/0034-ordered-account-and-model-steps.md), field 6 [ADR 0040](adr/0040-account-and-model-for-this-chat.md)): a provider other than `codex` or `claude`, a model outside the AI settings model rule, an effort that is neither `""` nor shaped like an AI settings effort (`^[a-z][a-z0-9_-]{0,31}$`, no per-provider list since [ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)), `use_saved_model` without an empty model and an effort or `fast`, `fast` `true` with an empty model unless `use_saved_model` is set, or an `account_id` outside 1 to 2^53 − 1 or together with `use_saved_model` makes the frame invalid (`invalid`, close 1007); a well-formed model or effort the secret guard refuses is `invalid` with the connection kept open; either way nothing is stored or run. In a group chat any `model_override` is likewise `invalid` with the connection kept open ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md)). The override is never stored as a setting, logged, or put into an event (see AI runs); only the [usage record](#direct-chat-context) of a run it chose names its model and effort. `SendChat` may also name 1 to 6 uploaded images in `image_ids` (field 4); and files in `file_ids` (field 5), at most 6 together; its text may be empty only then. `Ready.chat_images` (field 4) is `true` from an engine that takes them, and the web client sends images to no other (see Images in chat); `Ready.chat_files` (field 5) says the same of files (see Files in chat). `SendChat` returns at once: each message runs as a background task that survives a disconnect, at most 8 per connection and 8 per session (else `limited`), in order within its session (see Shared conversation), and its reply reaches every device only as stored events (the `Delta` frame was removed in M6 and its tag reserved). 256 KiB write buffer, 10 s send timeout per frame. Errors carry only a code. |
| Actions and approvals | `/run`, `/write`, `/read`, and `/computer` chat text is parsed and classified by the `risk` module (see [M2 risky actions](#m2-risky-actions)) in both modes, every `/computer` action counts as risky, and a risky action waits for approval when the chat's bot has that category (`commands` or `computer`) at manual, read at that moment ([Approval mode](#approval-mode)); any active device decides, the first decision wins, later ones get `conflict`, and the deciding device is recorded. In an `auto` category (the default) it takes the allowed route without an approval. Authorization is checked again before dispatch. The engine never executes action text itself: a released action becomes one MCP `tools/call` task for a node (see [M3 nodes](#m3-nodes)). The node's text becomes a `result` event (at most 16 KiB); a failure becomes an `error` event whose text is a fault code: `invalid` (malformed action or JSON, or the node rejected the request), `unauthorized` (device revoked), `forbidden` (the named node lacks the scope, or the acting bot may not use it), `conflict` (no `@<id>` and more than one eligible node), `unavailable` (no eligible online node, timeout, disconnect, or a malformed or failed reply), or `limited`. Either carries the releasing device as actor and keeps the approval ID. At most 4 approved actions run in the background per connection; more get `limited`. CLI tool calls (M6) take the same path: the `croffle` tool's `{"action"}` must be one action of this syntax (at most 16 KiB, no NUL); plain text is `invalid`, `/say`, `/react`, and `/recent` go to the channel tools (see Channel commands), `/doc`, `/history`, `/task`, `/skill`, and `/nodes` with a JSON object to the agent tools (see Agent documents tool and Agent history, task, skill, and node tools), and text the secret guard refuses is `invalid` before anything is stored. Every write or dispatch first checks that the turn is still the session's running, uncancelled turn with a live lease (else `conflict`) and that the turn's device is active (else `unauthorized`). In auto mode every action, and in manual mode an allowed one, appends an `ai_tool` event with the exact action, for `/run` only the label `/shell <op>` (see [Shell commands of the agent](#shell-commands-of-the-agent)) (actor the turn's device) and is dispatched as that device; in manual mode a risky one becomes an approval bound to the turn with a normal `approval_requested` event and waits without its own timeout (bounded by the turn), and once approved by any active device it is dispatched as the deciding device. Node output that the secret guard refuses becomes an `error` event `invalid` and returns nothing; otherwise the `result` event keeps up to 16 KiB, or for a `/run` logged as a label only a fixed outcome, and the CLI gets the node's text, and a failure or denial returns only the fault code to the CLI. A turn that ends, is cancelled, or is interrupted by a restart closes its pending approvals as denied with text `expired`, and a stale turn's approval cannot be dispatched. |
| AI accounts and login | `GET /api/ai` → `{"accounts":[{"id","provider","label","status","last_check","account_label"}],"bots":[{"bot_id","steps":[{"provider","account_id","model","effort"?,"fast"?}]}]}`: accounts by ID, `status` `unknown`, `signed_in`, or `signed_out`, `last_check` Unix seconds or `null`, `account_label` (an e-mail or user name the CLI reported while signed in, plain text that passed the secret guard) or `null`; every bot with its effective steps, never empty (a bot without its own setting shows one automatic step `{"provider":<ai.default>,"account_id":null,"model":""}`, or the unbound Auto step `{"provider":null,"account_id":null,"model":""}` when `ai.default` is `null`; [ADR 0034](adr/0034-ordered-account-and-model-steps.md), [ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)). `POST /api/ai/models` `{"account_id","refresh"?}` → `{"models":[{"id","label","efforts":[…],"fast","default"}]}` ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)): the models that account's installed CLI reports through its own control protocol, read in that account's profile under the same process isolation as a status probe (see AI runs), with no prompt and no turn. Codex: after `initialize`, `initialized`, and `account/read`, the app-server's `model/list` without hidden models, following `nextCursor` (`model` → `id`, `displayName` → `label`, `supportedReasoningEfforts[].reasoningEffort` → `efforts`, `isDefault` → `default`, `fast` when `serviceTiers` lists `priority` or `additionalSpeedTiers` lists `fast`). Claude Code: the `models` of its stream-json `initialize` control answer (`value` → `id`, `displayName` → `label`, `supportedEffortLevels` → `efforts`, `supportsFastMode` → `fast`); its `default` row marks the matching model as default. If no row matches, the CLI's valid resolved model ID can itself be listed as the default, not the literal `default` alias. Entries are sanitized: a model whose ID fails the AI settings model rule or the secret guard is dropped, an effort that fails the effort rule or repeats is dropped from its model, a label that fails falls back to the ID, and at most one model is marked `default`; only a malformed structure (no model array, a bad cursor) fails the whole list. Nothing is added that the CLI did not report. A missing profile directory is `409` and is never created by the probe. One probe has 8 s before its process group is killed (1 s exit grace). Results are cached in engine memory only (never stored, logged, or put into events), per account and profile directory, for 10 minutes after a success and 15 s after a failure, with one probe at a time per account, at most 64 accounts, cleared when that account starts a sign-in or is removed, and never served for another account; there is no built-in fallback list. With `"refresh":true` the engine bypasses a cached result and checks the signed-in CLI again, sharing an in-flight probe for that account ([ADR 0234](adr/0234-refresh-models-and-choose-a-custom-id.md), proposed). `400` `invalid` for an unknown account, `409` `conflict` while it is not signed in, signing in, or reported signed out, `503` `unavailable` when the CLI is missing, fails, times out, or answers malformed. `POST /api/ai/accounts` `{"provider":"codex"\|"claude","label"}` → `201` `{"id"}`: the label is trimmed, then 1 to 48 ASCII letters, digits, spaces, `.`, `_`, `-`, and must pass the secret guard; no directory is created and no login starts. `POST /api/ai/login` `{"account_id","action":"start"\|"poll"\|"check"\|"submit"\|"cancel","code"?,"bot_id"?}` → `{"phase":"waiting"\|"done"\|"failed","url","code"}`; `bot_id` (M7) only with `start` (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)). `POST /api/ai/rename` `{"account_id","label"}` → `{"ok":true}` (M7): the label is validated exactly like a new account's, an unknown or non-positive account is `invalid`, it writes no event, and it is allowed while the account is in use. `POST /api/ai/remove` `{"account_id"}` → `{"ok":true}`: `409` while a run, check, or login holds the account; the profile directory is erased first, recursively and without following symbolic links (a failure is `503` and keeps the row), then one transaction deletes the row and its remote session IDs and drops every step that names it from every bot (one `settings_changed` event per changed bot, by the removing device): the other steps keep their order and models, and a list left empty stores the unbound Auto step (still its own choice; it runs nothing), never all accounts or an automatic step. The account also leaves every bot's chosen accounts for pictures; a list left empty stays an empty choice (see Accounts for pictures). All need an active device key (node keys `403`) and the JSON and `Origin` rules. Table `croffle.ai_accounts`: provider, label, a unique profile directory name of 32 random lowercase hex characters generated by the engine, status, last check, account label, creation time, and since migration `0012` `signed_in_at` (when the account was first recorded signed in) and `legacy` (created before `0012`; its directory is never erased by a cancelled sign-in); never a credential. AI home (`CROFFLE_AI_HOME`, `/var/lib/croffle/ai` in Compose): a directory, not a symbolic link, without group or other permissions (created `0700` on first use), holding one `0700` profile per account with a `0700` `tmp/`, and an empty mode-`0500` `work/` used as every CLI's working directory; any violation fails closed with `unavailable`. One in-process lock per account is held for a whole run, check, or login; removal needs it exclusively. |
| AI settings | `POST /api/ai/settings` `{"bot_id","steps":[{"provider":"codex"\|"claude","account_id","model","effort"?,"fast"?}]}` → `{"ok":true}` ([ADR 0034](adr/0034-ordered-account-and-model-steps.md)): an existing bot and 1 to 512 steps, tried in order; this route accepts a body of up to 128 KiB (else `413`; 96 KiB before [ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)). Each model is `""` (Auto, the CLI's default) or 1 to 96 characters, an ASCII letter or digit, then letters, digits, `.`, `_`, `:`, `-`, passing the secret guard. Each `account_id` is a positive, existing account of the step's provider; the same account may repeat with different models, but a repeated `(account_id, model)` is refused. `account_id` `null` is the automatic step (every account of that provider, oldest first, all with its model), allowed only as the only step. The unbound Auto step `{"provider":null,"account_id":null,"model":""}` is allowed only as the only step and without `effort` or `fast` ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)). `effort` is absent for Auto or 1 to 32 characters matching `^[a-z][a-z0-9_-]{0,31}$` that pass the secret guard, checked for shape only, not against a per-provider or discovered list; `""`, `null`, and anything else are refused, and steps from before efforts have none. `fast` is a boolean, stored only when `true`, needs a nonempty model, and `null` is refused; a step that newly turns Fast mode on (not already stored for the same provider, account, and model) is checked against the cached model discovery, read outside the save's transaction: its account (for an automatic step, the first signed-in account of the provider) must be signed in and report Fast mode for that model, and a signed-out account, an unreported model, or unavailable discovery is `invalid`; Fast mode already stored is not checked again. Neither changes the repeat rule, the 512 steps, or the 128 KiB limits. `[]`, the unbound step next to another step or with a model, effort, or Fast mode, a `null` provider with an account, the former `{provider, model, accounts}` shape, `echo`, and any other violation are `invalid` (`400`), and nothing is saved. Stored as the setting `bot.<id>.ai` (see Settings). The same route also takes `{"bot_id","expected_steps":[…],"default_model":{"account_id","model"}}` ([ADR 0147](adr/0147-one-model-list-and-a-guarded-default.md), proposed) instead of `steps`, never both, with the same device check and body limit → `{"ok":true,"steps":[…]}`, the whole saved order in the form of `GET /api/ai`. It sets a default only for a bot that nothing can answer: in one transaction, with the accounts and then the AI settings locked, the engine answers `409` `conflict` and saves nothing when the bot's effective order is not `expected_steps`, the chosen account is not signed in, or a saved step names, itself or as an automatic step, a signed-in account. Otherwise it puts the choice first and keeps the saved steps as [ADR 0137](adr/0137-select-a-bots-default-model-in-chat.md) item 4 says: the unbound step is replaced, and an automatic step becomes one step per account of its provider in ID order, with its model and effort but without Fast mode. An unknown bot or account, a malformed field, or more than 512 resulting steps is `400` `invalid`, and nothing is saved. `POST /api/bots` may carry the new bot's only step as `"ai":{"account_id","model"}` ([ADR 0092](adr/0092-default-model-in-settings-and-for-a-new-bot.md), proposed): both fields required and no others, the same model rule (`""` for Auto), no effort or Fast mode, and the provider taken from the account, never from the request. `null`, any other shape, a refused model, or an unknown account is `400` `invalid`; an account that is not signed in is `409` `conflict`. The bot, its session, and the setting are stored in one transaction, with the events `bot`, `session`, and `settings_changed`, while the account is locked against removal and status changes, so a refused request leaves no bot. Without `ai` no setting is stored and the bot follows `ai.default`. |
| Accounts for pictures | [ADR 0358](adr/0358-images-from-nodes-and-every-bot.md) (proposed; risks in [Generated pictures](#generated-pictures)). `GET /api/ai/images` → `{"bots":[{"bot_id","images"}]}`: every bot in ID order with its choice, the stored `bot.<id>.images` or, without one, `{"mode":"auto"}`. `POST /api/ai/images` `{"bot_id","images"}` → `{"ok":true}`, with `images` exactly `{"mode":"auto"}`, `{"mode":"off"}`, or `{"mode":"chosen","accounts":[…]}` with 1 to 32 different IDs of existing Codex accounts, tried in that order; a signed-out one is allowed. An unknown bot, an unknown, repeated, or Claude Code account, an empty list, or another field is `invalid`, and nothing is saved. Both need an active device key. |
| Questions to the user | Extended by proposed [ADR 0435](adr/0435-images-in-question-cards-and-photo-answers.md) for visible same-turn gallery references, separate `photo_requests`, photo-answer upload validation and retained photos; its [RPC contract](rpc.md#questions-and-saved-answers) takes precedence for those additive fields. [ADR 0116](adr/0116-the-ai-asks-the-user-with-ask.md) (proposed; risks in [Questions to the user](#questions-to-the-user), fields in [documents.md](documents.md#agent-tool-ask)). `/ask` is a `croffle` tool action only, in every turn, whatever started it ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed). A card of a channel, webhook or friend's turn has `session_id` `"0"` toward the app and shows among the channel approvals. `GET /api/asking` → `{"requests":[{"request_id","session_id","bot_id","turn","expires_at_ms","prompt"}],"cards":[{"request_id","session_id","room","offer","name","bot","shared","question","state"}]}`: the open ones, IDs as strings, null deadline if untimed, and the [offers of friends' bots](#asking-a-bot), `state` being `open`, `waiting`, `answered`, `not_asked` or `closed` (closed ones for 30 days, 100 at most; answered only with `{"yes":{"state":"answered","value":true}}` or `false`). `POST /api/asking` takes `{"request_id","status":"answered","answers"}` or `{"request_id","status":"cancelled"}` → `{"ok":true}`; an unknown request or answers that do not fit are `invalid` (`400`) and leave it open, a closed one is `conflict` (`409`). Both need an active device key (node keys `403`) and the usual JSON and `Origin` rules. Table `croffle.asking` (migrations `0065`, `0220`): one open request per turn; the full answers (at most 32 KiB) are removed when the consuming turn ends, the prompt and the outcome stay. Only the asking bot in the consuming turn can use [`/ask` `remember`](documents.md#remembered-answers) to select eligible answers by ID for `croffle.asking_preferences` (migration `0066`). `GET /api/ai/asking` → `{"bots":[{"bot_id","mode"}]}` and `POST /api/ai/asking` `{"bot_id","mode"}` → `{"ok":true}` read and store `autonomous`, `balanced` (the default), or `collaborative`; `{"bot_id","forget":true}` instead deletes every answer the bot remembers (at most 64). Only active paired devices can also list or delete individual saves by [RPC](rpc.md). |
| Approval settings | [ADR 0053](adr/0053-approval-settings-per-bot.md) (proposed). `GET /api/ai/approvals` → `{"bots":[{"bot_id","approvals":{"commands","mcp","mcp_setup","manage","computer","channels","soul","skills","schedules","bots"}}]}`: every bot in ID order with its effective policy, the stored `bot.<id>.approvals` or, without one, all ten `auto`. A stored policy without `manage` is read with it `auto` only if every category it does store is `auto`, else `manual` ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed). A stored policy with only the first seven fields of ADR 0053 is read with `mcp` as its `commands` and `mcp_setup` `manual`, and rewritten only by the next save ([ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md), proposed); any other incomplete one is `unavailable`. `POST /api/ai/approvals` `{"bot_id","approvals":{…}}` → `{"ok":true}` stores the whole policy: an existing bot and exactly these ten fields, each `"auto"` or `"manual"`; a missing, extra, or `null` field (so also the earlier seven-field body), another value, or an unknown bot is `invalid` (`400`), and nothing is saved. Both need an active device key (node keys `403`) and the usual JSON and `Origin` rules. The write is independent of `bot.<id>.ai` and its AI lock; `GET /api/ai` and `POST /api/ai/settings` do not carry approvals. The engine reads the effective policy afresh at every action the classifier or the gate could hold ([Approval mode](#approval-mode)); a save never decides a pending approval. |
| Learning settings | [ADR 0109](adr/0109-automatic-learning-on-by-default-and-set-per-bot.md) and [ADR 0164](adr/0164-dream-evidence-and-ideas.md) (proposed). `GET /api/ai/learning` lists this workspace's bots and effective `bot.<id>.learning` values. `POST` requires an existing bot and all seven [settings](documents.md#settings): `memory`, `dream`, `skills` and `auto_enable` booleans, `dream_hour` 0–23 and `skill_steps` 3–100 integers and `dream_zone` an IANA name (UTC on upgrade). Invalid input saves nothing. Both require an active device key, not a node key. A damaged stored value stops learning and `GET` answers `503`. Changing `memory` or `skills` invalidates the corresponding review and sets its start at that event (migration `0063`); even a reply completed later cannot bring an earlier request back. Changing `memory` or `dream` likewise resets Dream, cancels its claim and retries, and clears current ideas. Hour and zone edits keep progress, reservations and ideas. No settings change grants an extra run that day. A save of these settings or approvals waits for a learned skill being written. |
| Dream | [ADR 0160](adr/0160-nightly-dream.md) and [ADR 0164](adr/0164-dream-evidence-and-ideas.md) (proposed). [Dream](documents.md#dream) requires `memory` and `dream` and applies Capture's exclusions to new and historical exchanges alike. Check the claim and learning policy before sending to the bot's AI and again before writing, with the usual actor, source and version checks. No tools, SOUL, USER or skills. Patterns and ideas require exact user quotes across episodes for one speaker including fresh evidence; a correction requires a fresh quoted change and the exact old MEMORY bullet. A merge can only replace traceable automatic notes with citations for that speaker. `croffle.dream_reviews` holds progress, reservations and ideas (`0084`, `0088`); `croffle.dream_strength` records provenance and note metrics (`0089`). |
| Dream ideas | `GET` and `POST /api/ai/dreams` require an active paired device in this workspace. [Ideas](documents.md#ideas) are untrusted text, not instructions. No push or `/manage` access. The 24-hour limit concerns visibility, not erasure from storage or backups. An action must match the bot, visible text and expiry and cannot be replayed. A device can defer or dismiss an idea (`0090`), confirm a recurring AI prompt or save a disabled draft. The schedule request is itself explicit approval of that prompt, cron and zone in either approval mode; delivery is in the bot's primary direct chat or, with `new_chat`, in a new direct chat of that bot for each run, bound to the confirming device. A draft is not an activation, even with automatic learning and approval on. |
| Bot permissions | [ADR 0118](adr/0118-permission-to-manage-croffle-per-bot.md) (proposed). `GET /api/ai/permissions` → `{"bots":[{"bot_id","permissions":{"manage"}}]}`: every bot in ID order, the stored `bot.<id>.permissions` or, without one, `true`, whatever its approvals say. `POST /api/ai/permissions` `{"bot_id","permissions":{"manage":true\|false}}` → `{"ok":true}` stores the whole object: an existing bot and exactly this one boolean; anything else is `invalid` (`400`), and nothing is saved. Both need an active device key (node keys `403`) and the usual JSON and `Origin` rules. No `/manage` operation reads or changes it. Turning `manage` off denies that bot's waiting `/manage` approvals in the same transaction, and turning it on again does not bring them back; a request already approved runs to its end. A damaged stored value grants nothing, and `GET` answers `503` |
| AI management | [ADR 0104](adr/0104-the-ai-manages-croffle-itself.md) (proposed; operations in [documents.md](documents.md#agent-tool-manage)). `/manage` is a `croffle` tool action only. It needs the acting bot's `manage` permission (Bot permissions, [ADR 0118](adr/0118-permission-to-manage-croffle-per-bot.md), proposed), in whatever turn ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed); without the permission it is `forbidden` and adds no approval. A request that still waits when the permission is turned off is denied, so `review` and `approve` answer `conflict`. A turn in Discord or Slack may send every operation, with session `0` toward the app; `change_mcp` `add` without `bot_ids` is assigned to the answering bot. `bots`, `nodes`, `devices`, `chats`, `ai`, `helper`, `approvals`, `learning`, `telemetry`, `mcp_node`, `channels`, `history`, `models`, `image_accounts`, `schedules` `list`, `connected_apps` `get`, and `change_channels` `test` run without an approval in every approval mode, as the turn's device, within the time limit of their routes and with policy, permission, turn, and device checked before and again before the answer is released ([ADR 0331](adr/0331-lookups-without-a-card.md), proposed); from a channel, `chats` and `history` are `forbidden` for a sender from whom MEMORY or USER is withheld. With the bot's `mcp_setup` at `auto`, `mcp`, `mcp_oauth`, `integrations`, `change_integrations` `rename`, `apps`, and `existing`, `change_mcp` `add` with a `url` and no `node_id` or `stdio`, and `change_mcp` `assign` of an engine-called server run without an approval as the turn's device, from a channel for any sender whose request the bot may take, as the sponsor device ([ADR 0144](adr/0144-discord-learning-without-account-linking.md), proposed); policy, permission, turn, and device are checked again in the changing transaction, and the log holds `ai_tool` `/manage <op>` and `ok` or a fault code. With the bot's `manage` at `auto` every other change runs the same way, as the turn's device, with an approved `croffle.approvals` row, except one with fields to type or whose answer is a sign-in link, a code or a token for the user. Those, and with `manage` at `manual` every change that `mcp_setup` does not cover, add an approval whose stored text is `/manage <op>`; the exact request waits in the memory of that engine process and is dropped when it ran, was denied, or its turn ended. `POST /api/manage` (active device key, JSON, at most 64 KiB) takes exactly `{"approval_id","action":"review"}` → `{"request":{"op","id"?,"body"?,"credentials"?},"fields":[…]}` with `fields` from `token`, `app_token`, `api_key`, and `code`, `{"approval_id","action":"approve","values":{…}}` → `{"ok":true,"private"?:{"url"?,"code"?,"token"?},"local"?:{…}}`, or, for a `local` action, `{"approval_id","action":"complete","applied":true\|false}` → `{"ok":true}`: once, within 15 s, and only from the device that approved it (another one is `forbidden`); without it, or with `false`, the call ends `unavailable`. `values` must hold exactly those fields, none blank, else `invalid` with the approval still open. Approving records the decision once and runs the request once, for that device and through the handler of its own route. For `change_mcp_oauth` `start` the device is answered at once, while the agent's call waits for that one flow ([ADR 0142](adr/0142-the-ai-continues-after-an-mcp-sign-in.md), proposed): `{"status":"connected"}` once the grant is saved, `unavailable` when it failed or ran out of time (10 minutes until the callback, then up to 60 s until the grant is saved; the call waits at most 665 s), `conflict` when it was cancelled, disconnected, or replaced or the server was removed or got another address or caller, and `unauthorized` when the turn's or the approving device was revoked. The outcome event is written when that wait ends; a stopped turn leaves none, though the sign-in can still be finished and saved. An approval already decided, or whose turn or engine process is gone, is `conflict`; an unknown one `invalid`. The WebSocket can deny such an approval but never approve it. The agent gets at most 32 KiB, filtered for credential-shaped text; events hold `ok` or a fault code |
| Settings | Table `croffle.settings` (migration `0010`): `key` (lowercase dotted name, at most 64 bytes), `value` (JSON, at most 16 KiB, `bot.<id>.ai` at most 96 KiB since migration `0018` and 128 KiB since migration `0019` ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)); `null` only for `ai.default`, since migration `0013`), `updated_by` (device or `NULL`), `updated_at`. A fixed registry in the engine is the only writer, and there is no generic settings route: `telemetry` (boolean; any active device), `ai.default` (`"codex"`, `"claude"`, or `null` for not connected; no route writes it directly: seeded insert-only from `CROFFLE_AI` (`null` when unset or empty) with `updated_by` `NULL` and no event, then switched at most once by the first sign-in of [ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md), written as the signing-in device with a `settings_changed` event `ai.default`, only while it is still that untouched seed, now `null` or absent with `updated_by` `NULL`), `ai.first_sign_in` (`true`, M7; internal: inserted once by the engine, `updated_by` `NULL`, no event, the first time any account is recorded signed in; never changed or removed, and a device write is `invalid`), `bot.<id>.ai` (`{"steps":[…]}` as in AI settings, at most 128 KiB, the only key above 16 KiB; any active device; the bot must exist; absent means it follows `ai.default` as one automatic step, or the unbound Auto step while `ai.default` is `null`; a stored unbound step is the bot's own choice, so the first sign-in never switches it), `bot.<id>.images` (the choice of Accounts for pictures, at most 1 KiB; any active device; the bot must exist; absent means `auto`), `bot.<id>.approvals` (the ten-field policy of Approval settings, at most 320 bytes; any active device; the bot must exist; absent means all ten are `auto`; never takes the AI lock; [ADR 0053](adr/0053-approval-settings-per-bot.md)), `bot.<id>.learning` (the six fields of Learning settings; any active device; the bot must exist; absent means the defaults), `bot.<id>.asking` (the mode of Questions to the user; any active device; the bot must exist; absent means `balanced`), `bot.<id>.permissions` (the one field of Bot permissions; any active device; the bot must exist; absent means `false`), `ai.helper` (`{"account_id","model"}` of the Helper model row, at most 256 bytes; any active device; absent means Automatic), and `channels` (`{"sponsor","slack","discord","telegram"}`, rooms `null` or 1 to 256 bytes without control characters, at most 2 KiB; written only at startup from the environment, with the sponsor as actor; see Channels). Unknown or non-canonical keys, wrong shapes, and values the secret guard refuses are `invalid`; the writer must be an active device (revoked or unknown `unauthorized`, a node `forbidden`), checked in the same transaction. Each write appends a `settings_changed` event in that transaction: text the key, `bot_id` the bot for `bot.<id>.ai`, `bot.<id>.images`, `bot.<id>.approvals`, `bot.<id>.learning`, and `bot.<id>.permissions` and else `0`, the writer as actor, never the value. Since M7, writes of `ai.default` and `bot.<id>.ai`, and now of `bot.<id>.images`, serialize on one transaction-scoped advisory lock, so an explicit save and the first-sign-in switch cannot interleave. Migration `0013_ai_no_echo.sql` rewrites every stored `echo` in `ai.default` and `bot.<id>.ai` to `null` in place, with no event and `updated_by` and `updated_at` unchanged, so a former Echo bot is never widened to other accounts and a device-written Echo default stays explicit. Migration `0018_ai_steps.sql` rewrites every stored `bot.<id>.ai` to steps in place, with no event and `updated_by` and `updated_at` unchanged, leaving `ai.default` and `ai.first_sign_in` alone: `provider` `null` becomes `[]`; a provider with `[]` accounts becomes one automatic step of it with the old model; an explicit order becomes one step per still-existing account in the same order, with the account's provider and the old model for accounts of the old provider, `""` for the others; an order left empty becomes `[]`, never wider; an order that would exceed 512 steps fails the migration instead of being truncated. Migration `0019_ai_auto.sql` then rewrites every stored `{"steps":[]}` to the unbound Auto step in place, with no event and `updated_by` and `updated_at` unchanged, never to an account. |
| AI runs | Chat that is not a node action (`/run`, `/read`, `/write`, `/computer`), from an active device, starts a turn for the session's bot (see Shared conversation). The engine reads the bot's steps and expands them into attempts in order, an automatic step into every account of its provider, oldest first, each with that step's model, effort, and Fast mode ([ADR 0034](adr/0034-ordered-account-and-model-steps.md)). A bot whose only step is the unbound Auto step runs no attempt and gets `ai_started` and then `ai_failed` `unauthorized`, like a bot without a signed-in account, and is never routed to another account ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)); nothing repeats the text (Echo removed, [ADR 0030](adr/0030-remove-echo-provider.md)). A valid `SendChat.model_override` whose provider equals the first step's provider replaces that step's model for that turn only (for every account of an automatic first step; `""` passes no model, never a literal `auto`; with `use_saved_model` the saved model stays), its effort when `effort` is present (`""` is Auto), and its Fast mode when `fast` is present (absent inherits the step's, except that an override naming another model does not inherit it); before an attempt that asks for Fast mode the engine checks that account's cached model discovery, and when the CLI does not report Fast mode for the attempt's model, the model is Auto, or discovery fails, Fast mode is not sent and the attempt runs at standard speed, without an error or fallback; every later step keeps its own model, effort, and Fast mode, even of the same provider, a later attempt the override makes identical to an earlier one (same account and model) is dropped, and an override for another provider, or for a bot with only the unbound step, is ignored. An override with `account_id` ([ADR 0040](adr/0040-account-and-model-for-this-chat.md)) instead replaces all of the bot's attempts with one attempt on that account, with exactly its provider, model (`""` passes none), effort (absent is Auto), and Fast mode (absent is off; still sent only where discovery reports it, as above), resuming that chat's session with that account; it never runs a saved step, never falls back, and appends no `ai_fallback`. When the bot has only the unbound step, or the account is missing, of another provider, signing in, or signed out, the turn gets `ai_started` and then `ai_failed` `unauthorized` (or the status probe's fault, for example `unavailable`) without reaching any other account; a failure of that attempt fails the turn. Automatic reviews never use an override. It never changes a setting. For each attempt in order it takes the account's lock, asks the CLI for its status (see AI accounts and login), and skips a signed-out account, together with that account's later attempts in the turn; before any attempt that starts after the first it appends an `ai_fallback` event with text `<provider>:<account id>` (skipped attempts announce nothing). An attempt that fails before any text or tool call (authentication, quota or rate limit, protocol) moves to the next attempt; after text or a tool call, or after a timeout, the turn fails. The CLI is the binary named `codex` or `claude` in the first absolute directory of the engine's own `PATH` that holds it, run directly (no shell) as a process-group leader with a cleared environment: `PATH` (its directory, then `/usr/local/bin:/usr/bin:/bin`), `HOME` and `TMPDIR` (the profile and its `tmp/`), `BROWSER=true`, `NO_COLOR=1`, and for Codex `CODEX_HOME`, for Claude Code `CLAUDE_CONFIG_DIR`, `DISABLE_AUTOUPDATER=1`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` (except Fast mode runs, below), and for a run with a prompt `CLAUDE_CODE_AUTO_COMPACT_WINDOW` ([ADR 0316](adr/0316-compact-claude-turns-at-a-set-size.md), proposed); working directory `work/`; stdin and stdout piped, stderr discarded. A chat run (never a login or status probe) also gets the channel helper's variables and its directory first on `PATH` (see AI channel helper). The whole process group is killed when the attempt ends, is cancelled, times out, or is dropped. Prompts at most 64 KiB, images apart; JSON lines at most 2 MiB, or 24 MiB once the turn carried an image in either direction or Codex announced a generated one (a longer line while Codex draws is skipped and its picture counts as too large); a CLI that neither sends a line nor takes input for 120 s is stopped (paused while a tool call waits or Codex reports a running image generation), and an attempt lasts at most 1 hour. Codex: `codex app-server --listen stdio://` with 16 `--disable` feature flags (shell tool, unified exec, apps, plugins, remote plugins, browser use and external browser use, computer use, in-app browser, image generation (left on, so 15 flags, only in a turn of a chat or channel whose account is the first of the bot's [accounts for pictures](#generated-pictures)), image viewing, multi-agent, tool suggestions, skill dependency installs, hooks, and workspace dependencies); the code-mode host stays on. `initialize` with the experimental API, `account/read` (no account is `unauthorized`), `thread/resume` with the stored thread ID or else `thread/start` (sandbox `read-only`, approval policy `never`, the one dynamic tool `croffle`, and on start and resume `agents.enabled=false` to remove sub-agents and model listing, with `web_search` set to `live` only for [eligible app chats](#provider-web-search) and `disabled` otherwise), `turn/start` with no execution environment (`environments: []` on every turn, new or resumed), `effort` only when the attempt has one (or, for Auto on a resumed thread whose `thread/resume` reports a carried-over `reasoningEffort`, the resumed model's `defaultReasoningEffort` from a read-only `model/list` the engine itself sends, with hidden models, at most 16 pages, only in that case; no entry, no default, or a failed listing is `unavailable` before `turn/start`), and `serviceTierForTurn: "priority"` only for Fast mode (that turn only), text only from `item/agentMessage/delta`; command and file approval requests and elicitations are declined and every other server request gets a JSON-RPC error. In the pinned version the model sees dynamic tools only inside Codex's code-mode `exec` tool, an isolated JavaScript dispatcher that calls `tools.croffle({action})`, which reaches the engine as `item/tool/call`; with the code-mode host disabled `croffle` cannot be called at all, and that setting is saved with a thread when it is created, so threads started by an engine before this fix stay unable to call `croffle` even when resumed (start a new bot or session for them). Apart from search and image generation where enabled, what remains for the model: code-mode `exec` (a V8 isolate without `require`, `process`, `fetch`, file system imports, or workers, as reported by the implementers' tests), `wait`, `request_user_input_async` (its server request gets a JSON-RPC error), `send_message_to_user_async`, and a clock (`sleep`); inside `exec` also `croffle`, `apply_patch` (fails without an execution environment), the current time, MCP resource listing (no servers configured), and goals. The code-mode host process inherits the CLI's environment, the channel helper's variables included, though its JavaScript cannot read it. This is a restricted configuration, not a hard sandbox. Claude Code: `claude -p --verbose --input-format stream-json --output-format stream-json --include-partial-messages --setting-sources= --disable-slash-commands --permission-mode=dontAsk --tools= --allowedTools=mcp__croffle__croffle --strict-mcp-config --mcp-config=<one SDK-type server croffle>` (in [eligible app chats](#provider-web-search), enable and allow only `WebSearch` and `WebFetch` in addition to the croffle tool) plus `--model=`, `--effort=<level>`, and `--resume <stored session UUID>` when set and `--settings={"fastMode":true}` for Fast mode (setting files stay off through `--setting-sources=`); a Fast mode run drops `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` so the CLI can check Fast mode availability with its provider, and instead sets `DISABLE_AUTOUPDATER=1`, `DISABLE_TELEMETRY=1`, `DISABLE_ERROR_REPORTING=1`, `DISABLE_FEEDBACK_COMMAND=1`, `CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY=1`, and `CLAUDE_CODE_DISABLE_FEATURE_FLAGS=1` (no `CLAUDE_CODE_SKIP_FAST_MODE_*`, so organization checks apply); every other run, login, and status probe keeps the umbrella variable; the engine answers the SDK server's MCP messages over the control channel of the same pipes, text comes only from top-level `text_delta` stream events, other permission requests are denied, and the turn ends at `result`, after which stdin closes and the group is killed after 5 s. Authentication failures (Codex `unauthorized` or HTTP 401/403; Claude `authentication_failed` or 401/403) are `unauthorized`; usage, rate, spend, or billing limits (Codex `usageLimitExceeded`, `rateLimitExceeded`, spend limits, HTTP 429; Claude `rate_limit`, `billing_error`, 402/429) are `limited`; anything else is `unavailable`. The remote session or thread ID (a canonical UUID) is kept per session and account in `croffle.ai_sessions`; when the CLI no longer knows it, that account is retried once with a new one. The engine records selected tool details, not raw CLI frames, diagnostics or provider web results. |
| Tool call limits | [ADR 0397](adr/0397-tool-calls-wait-instead-of-being-refused.md) (proposed). The engine counts every `croffle` tool call of a turn, malformed ones and those of the channel helper included, as it arrives and before it is queued, run, or logged. All tools share a pace: 20 calls may start at once and one more every second, up to 20; further calls wait in order, leave no event while they wait, and then run. Every fourth consecutive fault is noted to the CLI and ends nothing (`forbidden` neither counts nor breaks the streak; any answer breaks it). Once the identical call failed with a fault 20 times in a row, or after 1000 calls, further ones are refused with `runaway` and leave no tool event; the turn ends with `ai_failed` `runaway` if they go on after 5 such chances to answer (refusals within 2 s are one) or 200 refusals. The CLI's process group is killed as by Stop, every running call dropped, waiting ones never run, no other account or step is tried, and the log gets one warning with the session, the turn, and counts. It covers every turn that runs tools: direct and group chats, connected apps, automatic turns, and channel answers with app tools. One-shot runs keep their own cap of 8 calls. The CLI's own web operations have already run when reported, so they count only toward the 1000 and those chances. It bounds accidents, not intent: within the limits a call does whatever its permissions and approvals allow. Calls that cannot affect each other may run at once, at most 8 per turn and 3 on one node ([ADR 0302](adr/0302-parallel-tool-calls.md), proposed). This only orders calls: each keeps its own checks, approval, grants and secret guard, and several approvals of one reply can be open together. The order is judged by node, not by path, and trusts an MCP server's own word that a tool only reads. A turn that no person's message started also ends, the same way, when one `/run` or `/job start` command fails on one node with the same output 20 times in a row, and the CLI is told at 5 ([ADR 0313](adr/0313-repeated-command-failures-in-unattended-turns.md), proposed; `CROFFLE_UNATTENDED_REPEAT_STOP`, 2 to 1000 or `off`, anything else means 20). For this the engine keeps one SHA-256 digest of the node, command and output in memory until the turn ends; the log gets only the count. |
| Secret guard | One check (`guard` module) refuses credential-shaped text with `invalid`: vendor key and token formats (OpenAI and Anthropic `sk-`, Stripe `sk_`/`rk_`, GitHub, GitLab, Slack, Google, npm, PyPI, Hugging Face, DigitalOcean, AWS key IDs, Telegram and Discord bot tokens, Composio `ak_`, `oak_`, and `uak_` keys of their exact length, JWTs), PEM private key blocks, `Bearer` and `Authorization` values, URLs with a password or with a sign-in or secret parameter (`code`, `code_challenge`, `access_token`, `client_secret`, `sig`, `key`, `#pair=` links, and similar), secret-named assignments and JSON fields with a literal value (the shape of `auth.json`, credential files, and `.env` lines), codes with letters or digits after labels such as "device code", "user code", "authorization code", "pairing code" or "one-time code" (since M7 also on the line after "one-time code (expires in …)"; a code of only 4 to 8 digits, also like `G-123456`, after a one-time, verification, login or sign-in code label passes since the proposed [ADR 0272](adr/0272-masked-secrets-and-one-time-codes-in-chat.md)), and since M7 any link to an `/oauth/authorize` or `/oauth/code/callback` page that carries a query. A value counts only from 8 characters and when it is not a placeholder; there is no rule for generic random-looking strings, so prose, hashes, UUIDs, and opaque IDs pass. Every event passes it when appended; chat input, tool actions and results, settings values, account labels, models, and channel text are checked where they enter. A hit on a device's or the AI's own text is refused (an AI turn ends with `ai_failed` `invalid`); untrusted text received from a channel or a node is stored as `[withheld: credential-shaped text]` instead. Streamed CLI text is released only up to its last whitespace and checked with 256 bytes of already released context, so a key split across deltas is not stored in part; a hit stays final. Right before an AI tool call's events, the held last word is released early only when the text through it passes the check with that context, it is plain prose (letters of any script, digits, emoji or other non-ASCII, and only `. , ! ? ; ' ( )` as ASCII punctuation, not ending in `_` or `-`), its trailing ASCII cannot still grow into a recognized token format, and it does not stand where a value is expected (after a secret-named key's `:` or `=`, an `Authorization` scheme, `Bearer`, or a sign-in code label); so the text before a tool is stored in full, and any other end stays held until more text or the turn's end, as before. An early-released word is still checked again together with what follows, so a credential completed later still ends the turn `invalid`; nothing is sent twice. This adds no approval and moves no `ai_boundary` offset. Nothing is redacted in place, cached, or logged. Limits: shape only; short, numeric, encoded, obfuscated, whitespace-split, or unknown-format secrets and secrets described in prose pass; the value search after a key stops after 4 KiB. The risk classifier's approval rules are unchanged. |
| Engine config | `DATABASE_URL` (required), `BIND_ADDR` (default `127.0.0.1:3000`), `RUST_LOG` (one level, default `info`; dependencies fixed at `warn`), `CROFFLE_ALLOW_PUBLIC` (unset or `0`; only `1` admits public addresses; anything else fails), `CROFFLE_PROXY_KEY` (optional, exactly 64 hex characters; never logged or echoed), `CROFFLE_TRAEFIK_HOST` (optional bare DNS hostname, mutually exclusive with `CROFFLE_PROXY_KEY`; see [Dokploy ingress](#dokploy-ingress)), `CROFFLE_AI` (`codex`, `claude`, or unset or empty for not connected; `echo` or any other value fails, naming only the variable; it only seeds the `ai.default` setting when that is absent, and later changes happen in the app), `CROFFLE_AI_HOME` (optional absolute AI home; unset means `$XDG_DATA_HOME/croffle/ai`, else `$HOME/.local/share/croffle/ai`, else `.croffle-ai` in the working directory; nothing is created until an account is used; see AI accounts and login), `CROFFLE_WEB_ROOT` (optional; see Engine web UI), `CROFFLE_MCP_ENDPOINTS` (optional; see MCP client), `CROFFLE_MCP_RESULT_BUDGET` (optional; see Agent MCP tool; a value that is no number counts as unset), `CROFFLE_UNATTENDED_REPEAT_STOP` (optional; see Tool call limits), `CROFFLE_CLAUDE_AUTOCOMPACT` (optional token count, `auto` or `off`; see [ai-engines.md](ai-engines.md#when-a-turn-is-compacted)), `CROFFLE_SECRET_KEY` (optional, exactly 64 hex characters, read once at startup; empty equals unset, which uses the generated key; malformed stops startup; never logged or echoed; see [Engine secret key](#engine-secret-key)), and the optional M5 variables `CROFFLE_CHANNEL_DEVICE`, `CROFFLE_SLACK_TOKEN`, `CROFFLE_SLACK_APP_TOKEN`, `CROFFLE_SLACK_ROOM`, `CROFFLE_DISCORD_TOKEN`, `CROFFLE_DISCORD_ROOM`, `CROFFLE_TELEGRAM_TOKEN`, `CROFFLE_TELEGRAM_ROOM`, `CROFFLE_GATEWAY_URL`, `CROFFLE_WEB_PUSH_SUBJECT`, and `CROFFLE_REPORT_URL` (see Channels, [Notifications](#notifications), and Telemetry; empty equals unset). `CROFFLE_OLLO_URL`, `CROFFLE_ACCOUNT_KEY`, `CROFFLE_AI_RUNTIME_DIR`, and `CROFFLE_MCP_OAUTH_KEY` (renamed, see Engine secret key) are no longer read. No AI CLI is needed at startup. Invalid configuration or an unreachable database stops startup; an invalid M5 value stops it after migrations and before listening, logging `invalid integration configuration` with the integration name and a fault code, never the value. The database URL is never logged. The database client has no TLS, so `sslmode=require` fails closed. |
| Engine database | The first migration creates a private `croffle` schema and revokes access from `PUBLIC`; later migrations add pairing tokens, pair attempts, devices, events, bots, sessions, approvals, node grants, channel cursors and received message IDs, and the room bound to a channel approval in that schema. Migration `0009` drops the sealed `croffle.accounts` table (M2) with every stored credential, adds `croffle.ai_accounts` and `croffle.ai_sessions` (metadata only), and adds the running turn and a cancel flag to sessions and the turn of a CLI tool approval to approvals; migration `0010` adds `croffle.settings` and moves the telemetry preference into it; migration `0011` links each received channel message to its event and denies channel approvals left pending from before M6; migration `0012` (M7) adds `signed_in_at` and `legacy` to `croffle.ai_accounts` (`legacy` true for every existing account, `signed_in_at` from `last_check` for accounts then `signed_in`) and inserts the `ai.first_sign_in` setting only if some account is `signed_in`; migration `0013` rewrites stored `echo` to `null` and allows `null` only for `ai.default`; migration `0018` rewrites `bot.<id>.ai` to ordered steps and allows such values up to 96 KiB, and migration `0019` rewrites a stored `[]` to the unbound Auto step and raises that bound to 128 KiB (see Settings); migration `0022` adds the nullable last address, client label, and last connection time to `croffle.devices` without backfilling them (see Device management); migration `0023` adds `croffle.actors`, which holds only the number of every device or node ever paired (registered by a trigger as each `croffle.devices` row is inserted, by any engine version, and never reused), points every history column (`events.actor_id`, `bots.created_by`, `approvals.requested_by` and `decided_by`, `node_grants.granted_by`, `settings.updated_by`, `document_versions.actor_id`, `skill_activations.approved_by`) at it, deletes a node's grant with its node, and deletes every revoked row; `revoked_at` remains only for engines from before it, and setting it deletes the row in the same statement. Migration `0026` drops the one-session-per-bot rule, adds `is_primary` (one primary chat per bot by a partial unique index; existing sessions are primary), `members`, `title`, `folder_id`, `pinned`, and `archived` to `croffle.sessions`, and adds `croffle.chat_folders`, with composite foreign keys that keep chats and folders inside their bot or the group scope (see Chat tree). Engines from before it assume one session per bot and lack group routing and isolation: stop every older engine before a second chat or a group chat is created; a mixed-version rollout was not tested. Migration `0028` adds `auto_title` (boolean, default `false`, no backfill) to `croffle.sessions`, set only for a new chat created as "New chat" (direct only until migration `0039`; see Chat titles and Organize). Migration `0032` ([ADR 0066](adr/0066-one-chats-list-with-group-chats-as-roots.md), proposed) adds `group_id` and `group_title` to `croffle.sessions` and `group_id` to `croffle.chat_folders`, scopes each chat and folder to one bot or group through the existing composite foreign keys, and adds `croffle.chat_roots` (`position`, `bot_id` or `group_id`) for the shared order of bots and groups; it makes every earlier group chat its own group and copies group folders shared by several groups, without changing session or event IDs. Migration `0033` ([ADR 0068](adr/0068-oauth-sign-in-for-mcp-servers.md), proposed) adds `croffle.mcp_oauth_grants` (server ID, the random generation of a sign-in, `connected` or `reconnect`, the update time) and `croffle.mcp_oauth_pending` (server ID, the SHA-256 of a sign-in's `state`, the starting device, deleted with it, and the expiry); the tokens themselves are encrypted files on the AI volume (see MCP OAuth tokens). Migration `0035` ([ADR 0070](adr/0070-optional-integration-providers.md)) adds `croffle.integration_profiles` and `croffle.integration_accounts` (see Integrations), all metadata only. Migrations `0037` and `0078` concern the retired account picker. Migration `0039` ([ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md), proposed) takes the bot, group, and parent off `croffle.chat_folders`, so folders have one level and hold any chat, replaces `croffle.chat_roots` with `croffle.chat_order`, and adds `placed_by_hand` to `croffle.sessions`; a folder below an archived one becomes archived itself, and no chat, member, or history changes. Migration `0040` adds `croffle.chat_organized`, at most one row: the chat and folder IDs and the titles of the folders the last Organize made. Migration `0048` (ADR 0074) drops `group_id` and `group_title` from `croffle.sessions` with their triggers, check, and index: chats with the same bots are no longer linked, a group chat still titled "General" takes its former group's name (unless that is "General" or "New chat"), and no other title, chat, member, or history changes; stop every older engine first. Migration `0068` ([ADR 0119](adr/0119-no-separate-profile-or-notes-for-connected-apps.md), proposed) turns every note in `croffle.connect_notes` into a document of the same bot and drops that table and `croffle.connect_profiles` with the profiles in it; stop every older engine first. Migration `0081` ([ADR 0155](adr/0155-organize-with-bounded-chat-context.md), proposed) lets the record of the last Organize hold a single chat and adds `connected_app` to `croffle.sessions`, set for the chats of current connections and those titled "MCP" or "MCP · …"; stop every older engine first, since it would not mark new ones. No table holds a token, credential, sign-in URL, or code. |
| Engine logs | One JSON line per request: method, route template (never the raw path or query), status, latency; a rejected request logs only `403` and a reason category, never addresses or header values. A request cut off at its time limit adds one warning with only that limit in seconds ([ADR 0333](adr/0333-view-items-of-large-and-odd-vaults.md), proposed). No headers or bodies; database errors only as a category and SQLSTATE. Keys, tokens, credentials, chat text, and action text are never logged; neither are channel text, outbound URLs, provider responses, or provider errors (only a category), nor AI CLI arguments, output, stderr, sign-in URLs or codes, account labels, or vendor error texts (only a fault code). The HTTP, TLS, and WebSocket client libraries (`hyper`, `hyper_util`, `reqwest`, `rustls`, `tokio_tungstenite`, `tungstenite`) are off regardless of `RUST_LOG`, because their messages could quote a URL that carries a token. |
| Compose stack | Only service `caddy` is published, one Caddy in every mode. The base file keeps plain HTTP on `${CROFFLE_BIND_ADDR:-127.0.0.1}:8080`. Add exactly one ingress override: `deploy/compose.https.yaml` adds local-CA `localhost` TLS on the same bind address, port `8443`, while keeping base HTTP; no ACME, redirect or automatic CA trust installation. `deploy/compose.public.yaml` instead publishes host 80 → container 8081 (redirect/ACME only) and host 443 → container 8443 (TLS for `CROFFLE_DOMAIN`), and replaces the base HTTP publication with `127.0.0.1:8080` → container 8080 even when `CROFFLE_BIND_ADDR` is wildcard or LAN. Public Caddy mounts only `caddy-public-data`, never the local-CA volume `caddy-data`; the shell guard rejects a missing or invalid domain before Caddy starts (see [Public domain](#public-domain)). Docker Compose 2.24.4+ is required for `!override`; legacy `public`/`https` profiles fail Compose validation before `up`. The shared proxy snippet remains unchanged: runtime proxy key, peer-address `X-Forwarded-For`, client-scheme `X-Forwarded-Proto`, other forwarding headers removed; admin API, config persistence and access logs off. The engine and PostgreSQL share an internal network without published ports; the engine and installer also use the outbound `egress` network by default (unfiltered, no ports), which the optional override `deploy/compose.isolated.yaml`, passed on every `up`, makes internal (see [M6 engine egress](#m6-engine-egress)). The engine mounts the named volumes `ai-profiles` at `/var/lib/croffle/ai` (`CROFFLE_AI_HOME`, set in the image) and `engine-secrets` at `/var/lib/croffle/ai.secrets` (the generated [engine secret key](#engine-secret-key)); no other service mounts either. Only the installer writes the `cli` volume; the engine mounts it read-only (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)). `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`, and `CROFFLE_PROXY_KEY` are required, and `CROFFLE_AI` defaults to empty (not connected); the M5 variables and the optional `CROFFLE_MCP_ENDPOINTS` and `CROFFLE_SECRET_KEY` are passed as `${NAME:-}`, so unset stays off, or for the key means the generated one (with the isolation override, channels keep reconnecting with backoff and notification or report requests fail); the engine trusts `X-Forwarded-Proto` only with a valid proxy key. [`.env.example`](../.env.example) holds placeholders only, and a local `.env` is never committed. |
| Containers | Production engine: Debian 13 (`trixie-slim`), non-root (UID 65532), read-only root filesystem, all capabilities dropped, `no-new-privileges`; the web UI, built in a separate stage from the pnpm lockfile, is root-owned and read-only in `/usr/share/croffle/web` (`CROFFLE_WEB_ROOT`). The only writable engine paths are a 16 MiB `/tmp` tmpfs (`nosuid`, `nodev`, `noexec`; it holds the channel helper's per-attempt sockets), the AI home `/var/lib/croffle/ai`, and the key directory `/var/lib/croffle/ai.secrets`, both created in the image as UID 65532 mode `0700` under a root-owned `0755` `/var/lib/croffle`, which Docker copies into the fresh `ai-profiles` and `engine-secrets` volumes. The helper `/usr/local/bin/croffle` is root-owned and read-only. The CLI mount point `/opt/croffle/cli` is owned by `65532:65532`, mode `0755`, so the installer can populate a fresh volume without root. See [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts) for the engine's shell and tool masks. PostgreSQL: runs as `postgres`, all capabilities dropped, `no-new-privileges`. Caddy: image default root user but all capabilities dropped, read-only, `no-new-privileges`. |
| Database roles | In Compose, `postgres` is the socket-only administrator. `DATABASE_URL` is `croffle_engine`, the non-superuser migration owner, without `CREATEDB`/`CREATEROLE`. Serving authenticates independently as non-owner LOGIN `croffle_runtime` (`NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS`, no privileged memberships). Runtime has schema `USAGE`, table/view DML and sequence usage/select, not DDL or ownership. Both passwords default to `CROFFLE_DB_PASSWORD`; an independent `CROFFLE_RUNTIME_PASSWORD` is recommended. Reuse permits the same password to authenticate as the owner; the process retains both authorities. See [workspace storage](#storage-and-operator-trust) and [provisioning](../README.md#postgresql-roles). |
| Test database | Throwaway clusters on a private Unix socket with no TCP listener and trust authentication, removed after the run ([quality.md](quality.md#gate-commands)). |
| Wire schema | `croffle_proto` validates before trusting input: size limits before parsing (64 KiB envelope, 16 KiB text), canonical encodings only (byte-compared round trip), no unknown fields, required positive IDs (defaults in [ADR 0014](adr/0014-m1-workspace-and-tooling.md) and [ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md)). Used by `/ws`; `ChatMessage` stays an interop fixture only. The node link uses `NodeFrame` (`proto/croffle/v1/node.proto`) through the engine's `node_wire` module; the node has its own hand-written codec (`node/src/wire.rs`) with the same rules, checked against shared byte fixtures written into each side's tests. |
| Node link `/node` | WebSocket for nodes only: any `Origin` → `403`, any query string → `400`. The first frame must be a binary `auth` frame with an active node key within 10 s. The engine answers `ready` with the granted scopes intersected with the scopes the node offers; 0 means pending, and the link stays open. Frames are protobuf `NodeFrame`s of at most 131072 bytes, canonical, with unused fields empty (since [ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md), proposed, a WebSocket message may reach 4 MiB + 131072 bytes, but only a `result` answering a screen observation or, since [ADR 0079](adr/0079-browser-for-bots-on-a-node.md), proposed, a browser `screenshot`, `frame`, `watch`, or `thumbnail` may set `data` to one PNG or JPEG of at most 4 MiB recognized by its bytes; a `file_result` can also carry binary data, including a [bot import](#bot-import) manifest or file chunk); a bad frame closes with 1007, a database failure with 1011. The node and its grant are read again every 2 s: a changed grant closes the link with 1013 (the node reconnects), a revoked node with 1008; an approval in the app closes it at once. A newer link of the same node replaces the older one (1008). The engine pings every 15 s and drops a link silent for 45 s. Per node: a 64-frame queue, a 10 s send timeout, at most 4 tasks in flight (else `limited`), 30 s per task, task and result text at most 32768 bytes, and result text kept to 12 KiB. Exceptions since [ADR 0099](adr/0099-mcp-servers-called-from-a-node.md), proposed: a `croffle/mcp.request` may take 60 s for `tools/list` and 300 s for `tools/call`, and its final answer alone may use the kind `mcp_result` with at most 1 MiB + 1024 bytes of text, checked on both sides; at most 8 `croffle/mcp.*` tasks are in flight per node, counted apart from the 4 others. Links live in one engine process; a node connected to another instance counts as offline. The key is never logged. |
| Node names | [ADR 0072](adr/0072-node-names.md) (proposed). The node sends its full host name only in the `auth` frame, beside its key, and only when the engine's `/node` upgrade response carries `x-croffle-node-hostname`; never while pairing. The engine accepts 1 to 255 bytes of letters, digits, `-`, `_`, and `.` (anything else closes with 1007), records it only after the key was accepted, and replaces it on every link. `POST /api/nodes/{id}/name` `{"name": string\|null}` from any active device (a node key gets `403`) stores the user's name, 1 to 64 characters without control characters, or removes it; a link never changes it. Both are columns of `croffle.devices` (migration `0034`), deleted with the node, and never logged. They are labels only: a node is selected, granted, and authenticated by its number and key. |
| Node grants | Table `croffle.node_grants` (migration `0006`): scopes 0 to 31 per node ID (1 `shell`, 2 `files`, 4 `screen`, since migration `0041` 8 `browser`, and since migration `0060` 16 `mcp`, neither of which an existing grant gained; the app sees and sets `mcp` only with the request header `X-Croffle-Scopes: 31`, which adds `"supported":31` to each node; without it the bit is left out of answers and a nonzero change keeps it), the granting device's actor number (`NULL` for the CLI; kept after that device is revoked), and the time. No row means pending with scope 0. Since migration `0023` the grant is deleted with its node when the node is revoked. A node that pairs again gets a new ID and starts pending. `GET /api/nodes` (device key) returns `[{"id","scopes","effective","online","name","hostname","bot_ids"}]` (`effective`: the granted scopes the node's link may use now, 0 offline) for every active node, pending ones included (see Node names); the default browser is not in it, only the header `X-Croffle-Browser: 1` tells that it is available (see Default browser). `POST /api/nodes/{id}/scopes` `{"scopes":0..31}` (above 15 only with that header; device key, JSON rules above) sets the grant and returns the node in the same form; with an optional `bot_ids` also the bots that may use the node (see Bots of a node); scopes above that, unknown fields, and unknown, revoked, or non-node IDs get `400`. Node keys get `403` on both. Any active device may grant, the same trust as approvals. |
| Bots of a node | [ADR 0117](adr/0117-choose-which-bots-may-use-a-node.md) (proposed; risks in [M3 nodes](#m3-nodes)). `croffle.node_grants.bot_ids` (migration `0067`): `NULL`, the default for existing and new nodes, is every bot, later ones included; `[]` none; else at most 128 distinct IDs of existing bots, ascending. Every answer with a node carries `bot_ids`, `null` included, whatever `X-Croffle-Scopes` says. `POST /api/nodes/{id}/scopes` stores scopes and `bot_ids` together or neither: left out keeps the list, `null` means every bot, and an unknown, repeated, or non-positive ID or more than 128 are `invalid`. `croffle-engine grant` and withdrawing all scopes keep it. The engine checks the acting bot, the one running the turn or addressed by a typed command: without a node ID only nodes it may use count (`unavailable` if none), a named one is `forbidden`, `/nodes` and `/mcp` leave out what it may not use, and the check is repeated wherever the grant is checked again. Device routes for managing nodes and the desktop view have no bot and are not limited; a bot's browser on a node is. The default browser has no list. |
| Screen relay | `GET /api/nodes/{id}/screen` follows the `/ws` rules: subprotocol `croffle.v1`, no query, same-origin check, and a binary `Authenticate` with an active device key and cursor `0` within 10 s. The engine then opens a stream on the node, which needs the node's effective `screen` scope; one stream per node (`conflict` otherwise), 10 s for the node's `opened`. Failures are one `Error` envelope and a close. On success the engine sends the binary message `ready`, then relays raw RFB bytes (messages of at most 65536 bytes) without reading or logging them. Device and grant are checked again every 2 s. No VNC port is exposed and no VNC credential passes through a URL; a VNC password, if the server asks for one, travels inside the relayed RFB stream. |
| Standalone CLI | [ADR 0189](adr/0189-one-cli-for-node-and-channel.md) and [ADR 0264](adr/0264-direct-node-commands-and-background-service.md) (proposed). `croffle --help` lists `pair`, `run`, `daemon` and `channel`, not engine commands, `managed` (desktop app only) or `daemon run` (the service only). `croffle --version` prints `croffle 0.0.0`. Invalid usage exits 64. Pairing and run failures print `croffle node: <message>` on stderr and exit 1. The node opens no listening socket and never prints or logs its key. `croffle channel` uses the same turn authorization and exit statuses as the AI channel helper below, not the node key. |
| Node background service | [ADR 0264](adr/0264-direct-node-commands-and-background-service.md) (proposed; not verified on real macOS or Windows; risks in [Node background service](#node-background-service)). `croffle pair` with the default state file and without `--no-daemon`, or `croffle daemon install`, registers a service of the current user, never root or administrator: systemd user unit `croffle.service` (with `loginctl enable-linger` where allowed), LaunchAgent `dev.croffle.node`, or scheduled task `croffle-<user SID>` with an interactive token and limited run level. It holds only the paths of the executable and the state file. The run flags, `PATH`, `SSL_CERT_FILE`, `SSL_CERT_DIR`, `AGENT_BROWSER_EXECUTABLE_PATH` and the node's `CROFFLE_*` settings are in `<state file>.daemon`, owner-only and never printed. A unit or plist of that name that croffle did not write is left alone. On macOS and Windows the log is `<state file>.log`, owner-only and started afresh at a start once over 1 MiB; on Linux it is the user's journal. A failure restarts it after about 30 s, a clean stop does not. `croffle run` holds an advisory lock on `<state file>.lock`, and a second one refuses to start. The `.daemon`, `.log` and `.lock` files are out of reach of the file tools. |
| Node pairing and state | `croffle pair` reads the full `<origin>/#pair=<token>` link (at most 2048 bytes; never a command-line argument) from stdin: piped input (at most 2112 bytes) must hold exactly one link line, with surrounding whitespace, CRLF, and blank lines ignored but whitespace inside the link or a second line refused; a terminal is read up to the first line break, from a prompt that echoes the pasted link, so it can stay in the terminal's scrollback. It then posts the token to `<origin>/api/pair` with `"kind":"node"`, and still checks that the answer is kind `node`. A device link is refused by the engine like an invalid, used, or expired one, reported with one message for all of these, and stays unused. On success it prints `paired node <id> with <origin>; approve it in the app before it can act` and `state saved in <path>`; errors name the state file path and the next step (an existing pairing: remove the node in the app, delete the file, and pair again; an expired link: create a new node link in the app). The state file `{"engine","id","key"}` (at most 4 KiB) is `CROFFLE_NODE_STATE` when set (absolute; its directory must exist and is never created), otherwise the per-user default of [ADR 0022](adr/0022-node-onboarding.md) (proposed): Linux `$XDG_CONFIG_HOME` (absolute) or `$HOME/.config`, then `croffle/node.state`; macOS `~/Library/Application Support/croffle/node.state`; Windows `%LOCALAPPDATA%\croffle\node.state`. On Unix `pair` creates missing directories below the existing base with mode 0700, an existing `croffle` directory must not be a link or a file, and the file's directory must not be writable by group or others (its owner is not checked); on Windows `pair` creates `%LOCALAPPDATA%\croffle` with a protected access list (no inheritance, owner and only full-control entry the current user, inherited by the state file), and `pair` and `run` refuse a state directory or file that is a reparse point (symbolic link, junction, or other) or whose owner or allow entries name anyone but the current user, SYSTEM, or Administrators. That runs a fixed script in the system Windows PowerShell (path passed only through an environment variable) and fails closed when PowerShell is missing or restricted to constrained language mode; it has not been run on Windows. `run` uses the node user's home folder and protects the state file from file tools, including a state path set by the operator. `pair` refuses an existing file and creates it with mode 0600 atomically; `run` refuses a symbolic link or a non-regular state file on every platform, and on Unix also any group or other permission bits. |
| Node connection | `croffle run` connects to `ws(s)://<origin>/node`. `https`/`wss` are verified against the operating system's trust store (rustls with the native roots; `SSL_CERT_FILE` and `SSL_CERT_DIR` are honored). Plain `http`/`ws` only for `localhost` resolving to loopback only, or loopback, private IPv4, link-local, or IPv6 ULA literals: trusted LAN only. No proxies, no redirects (a non-`200` pair answer or non-`101` upgrade fails). Timeouts: TCP connect 10 s, TLS plus HTTP or WebSocket handshake 10 s, pairing 15 s in total, `ready` 10 s after `auth`. The node pings every 20 s and drops a link silent for 60 s. Reconnects back off from 1 s, doubling to 60 s, and restart at 1 s after a session that reached `ready` (for example one closed by a grant change). A pending node stays connected. A close with 1008 at any time (key revoked or not a node's, or another process connected with the same key) ends the program (exit 1) without retry, though a background service starts it again after about 30 s; 1013 (grant changed) or any other close after `ready` reconnects after 1 s. `SIGINT` or `SIGTERM` closes the link, prints `croffle node: stopped`, and exits 0. `CROFFLE_NODE_SCOPES` set but empty is an error. |
| Node scopes | `CROFFLE_NODE_SCOPES` (comma-separated `shell`, `files`, `screen`, `browser`, `mcp`, or `none`; `shell,files,mcp` when unset, on macOS also `screen`, never `browser`; an empty value or unknown, duplicate, or empty names fail) lists what the node offers. Effective scopes are the engine's `ready` scopes intersected with that list, and every MCP call checks them again. At most 4 MCP tasks run at a time per link (more get JSON-RPC error `-32000`), with a 32-frame outbound queue. |
| Node MCP server | JSON-RPC 2.0, MCP `2025-06-18`: `initialize`, `ping`, `tools/list` (only the tools the effective scopes allow; `computer` and `computer_observe` only when a backend is configured, `browser` only with the paths in the Node browser row), and `tools/call` with `shell` `{command}`, `shell_start` `{id,command,seconds?}` and `shell_poll` `{id,tail}` (scope `shell`), `shell_stop` `{id}`, which needs no scope because it only ends a command, `read_file` `{path}`, `write_file` `{path,content}`, `discover_bot_import` `{}`, `discover_openmausbot` `{}`, `list_bot_import` `{folder,history}`, `read_file_chunk` and `read_bot_import_chunk` `{folder,path,history,offset,length}` (`snapshot` only for the latter's [large Hermes preview](#bot-import); scope `files`; binary `file_result` frames), `computer` `{action}` and `computer_observe` `{action}` (scope `screen`), and `browser` `{bot_id,action}` (scope `browser`). Unknown fields are rejected. Results are `content[0]` text of at most 12 KiB, for the browser's `snapshot`, `read`, and `observe` at most 20 KiB, or `isError` with a short fixed message; the engine shows an `isError` result as `error: <text>`. A successful `computer_observe` capture or browser `screenshot` or `frame` sends its image as raw bytes in the `result` frame's `data`, never inside the text. |
| Node shell | Runs `/bin/sh -c` (Windows: `cmd.exe` from the system directory) in the home folder of the node's OS user, with that user's rights. Commands of at most 8 KiB; stdin closed; environment cleared except a minimal `PATH` (Unix `/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin`); stdout and stderr drained together, the first 12 KiB kept, followed by the exit status. A 10 s limit, or a dropped task, kills the whole process group (Unix) or job object (Windows). Not a sandbox: see [M3 nodes](#m3-nodes). Background commands ([ADR 0303](adr/0303-background-commands.md), proposed) start the same way but run for up to 24 hours, or the 1 to 168 hours the bot asks for ([ADR 0353](adr/0353-background-commands-for-days.md), proposed), at most 8 at a time. The last 64 KiB of output is kept, for a day after the end. They outlive the link, not the node program, and a link without `shell` stops them. If the program is killed with `SIGKILL`, Unix does not end them with it. |
| Background commands | [ADR 0303](adr/0303-background-commands.md) (proposed; reference in [documents.md](documents.md#agent-tool-job)). `/job start` passes the classification, `commands` approval, grant and credential guard of the same `/run`. A bot sees only its own commands of the chat. When the device, the bot's `shell` grant, the chat or the bot is gone, the engine stops the command with its next pass, about every 5 s, and tries again until the node answers. Events hold only `/job <op>`, the outcome, the ID, the times and the name the bot gave the command (`job_state`, [ADR 0366](adr/0366-background-commands-in-the-app.md), proposed); an approval request shows the node, the exact command and its time limit. The table `croffle.background_commands` (migrations `0134` and `0169`) holds the command and at most 12 KiB of output; the output is deleted a day after the end, the row after a week. Output that looks like a credential is withheld and not stored. Any active device (not a node key) lists the commands of all bots with `GET /api/jobs`, reads the command and its output with `GET /api/jobs/{id}` under the same rule for credentials, and stops one with `POST /api/jobs/{id}/stop` (body `{}`), except in chats that only a channel uses. See [Shell commands of the agent](#shell-commands-of-the-agent). |
| Managed node | [ADR 0138](adr/0138-desktop-menu-and-linked-node.md) (proposed; current version not verified on real macOS or Windows). The desktop app runs its private copy of `croffle` (staged as `croffle-node`, `.exe` on Windows) with `croffle managed` over private pipes; it refuses a terminal and, on Unix, anything but a pipe or socket. It reads one JSON line of at most 16 KiB: `{"origin","token"}` pairs once and answers `{"id","key"}`; `{"origin","key","root","scopes"}` keeps the link up and writes `{"state"}` lines (`connecting`, `ready`, `waiting`, `busy`, `rejected`, `error`); on macOS `{"screen_setup":"status"\|"driver"}` answers `{"driver"}` once and ends (see Screen setup). It ends within half a second of stdin closing or of any further input (2.5 s if `browser` is among its scopes), so also when the app crashes. It offers exactly `scopes`, 1 to 31, whether or not each is usable, and `files` alone without the field; a wider grant changes nothing. Its capabilities, limits, and shell environment are those of `croffle run`. The app passes on only `CROFFLE_AGENT_BROWSER`, `CROFFLE_BROWSER_PROFILES`, `CROFFLE_CUA_DRIVER`, `CROFFLE_VNC_PORT`, and `CROFFLE_NODE_STATE`, the last only to keep that file out of reach; none changes scopes or folder, and names in `CROFFLE_NODE_MCP_STDIO` do not count. It neither reads nor writes the state file of a node set up by hand. The app always passes the home folder as `root` ([ADR 0146](adr/0146-desktop-node-uses-the-home-folder-and-the-web-ui.md)); each file action there is checked again on its resolved path and refused with "hidden files, settings, keys, and programs in the home folder are off limits" where [Node in the desktop app](#node-in-the-desktop-app) says so. Token and key are never arguments, environment variables, files, or log text. It checks the folder again (see Desktop menu and node). On macOS it needs version 14. |
| Node files | Paths are relative portable names below the node user's [protected home folder](#node-in-the-desktop-app): no absolute, drive, or UNC paths, no `.` or `..`, no backslashes, wildcards, control characters, Windows device or stream names, or trailing dots or spaces. Every lookup is resolved beneath the root with `cap-std`, so symbolic links, hard links, and special files are refused even if the tree changes concurrently. `read_file` and `write_file` are UTF-8 only, at most 12 KiB per read or write; a write needs an existing parent directory. See [Bot import](#bot-import) for the separate binary preview limits. |
| Computer Use | Off unless `CROFFLE_CUA_DRIVER` holds the absolute path of a `cua-driver` executable. Each call starts a fresh `<path> mcp …` process, sends `initialize` and at most two `tools/call`s, and closes stdin; one call at a time per node, 15 s limit, the child killed on timeout or drop, stderr discarded, `CROFFLE_*` variables removed from its environment (the rest, such as `DISPLAY`, is inherited). Actions (`type` field): `click` `{x,y,button?,count?}` (`left`, `right`, `middle`; 1 to 3), `move` `{x,y}`, `scroll` `{x,y,direction,amount?}` (`up`, `down`, `left`, `right`; 1 to 50), `type` `{text}` (1 to 2048 bytes), `key` `{key}`, `hotkey` `{keys}` (2 to 4); keys are 1 to 16 printable ASCII characters named as in Cua Driver; `x` and `y` are 0 to 16383 pixels of the desktop screenshot capped at 1280 pixels on the long edge (pixels of a smaller screen itself): `click`, `move`, and `scroll` first take that capped capture in the same driver session, and fail if it fails. Inputs run `mcp --text-only` and drop any image. `click`, `scroll`, `type`, `key`, and `hotkey` also take `pid` and `window_id`, both or neither ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md), proposed): the driver is asked for that window with `delivery_mode` `background`, never `foreground`, and a refusal or failure is final, neither repeated nor sent to the desktop. A window `click` or `scroll` first takes that window's capped screenshot in the same session, which then runs `mcp --legacy-mcp`; the node drops the image, and without it the input is not sent. The answer to a window input is a fixed text with at most the driver's error code, never the driver's own text, which can name other windows. Screen observations ([ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md), proposed) are the node tool `computer_observe`, under the same scope and driver setting: `screenshot` `{}` (driver `get_desktop_state`), `list_windows` `{app?}` (at most 256 bytes; never an image), `get_window_state` `{pid,window_id,screenshot?}` (accessibility tree and screenshot, or with `screenshot` `false` the tree alone and never an image), and `zoom` `{pid,window_id,x1,y1,x2,y2}` (a crop of a fresh `get_window_state` screenshot taken first in the same session; a JPEG at most 500 px wide); IDs 1 to 4294967295, every capture capped at 1280 pixels, no other driver tool, option, or file path. They run `mcp --legacy-mcp` with the same limits, return the text (at most 12 KiB, element-token lines dropped) and, on success of a capture that asked for one, exactly one PNG or JPEG of at most 4 MiB; a missing, extra, oversized, mislabelled, or undecodable image, including a window without a screenshot, fails the call. An image may have at most 8000 pixels on an edge and 1568 × 1568 in all, read from its header, and one of the desktop at most 1280 on its long edge. A failed desktop capture answers a fixed text, with at most the driver's error code; an input whose capture fails is not sent, and nothing is asked again without the 1280-pixel cap ([ADR 0153](adr/0153-set-up-the-screen-with-the-node-on-a-mac.md) item 5, proposed). On macOS, `croffle run --computer-use` ([ADR 0069](adr/0069-cua-driver-bundled-with-the-macos-node.md), proposed) uses only the `CuaDriver.app` beside `croffle` or, when nothing is there, `/Applications/CuaDriver.app` (Mac bundle row below), ignores `CROFFLE_CUA_DRIVER`, and once at start requires `/usr/bin/codesign --verify --deep --strict` to pass Cua AI's requirement (Apple anchor, identifier `com.trycua.driver`, team `YCK386LBJ7`) and `CFBundleExecutable` `cua-driver`; a missing, modified, re-signed, or symlinked app, checking tools that cannot run, or no `screen` among the node's scopes stops the node with exit status 1. Each of those driver processes also gets `DO_NOT_TRACK=1`. For the app in `/Applications` the version and the macOS grants are not checked, and an app replaced after the node started is used until restart. With either signed app, inputs share one `mcp --text-only` session, replaced by an `mcp --legacy-mcp` one at the first window `click` or `scroll`, closed 20 s after the last input and dropped on any failure or timeout; an input is never sent again, and after a move or scroll one extra `move_cursor` moves only Cua's AI cursor (at most 2 s more). On macOS upstream's `mcp` process is a proxy to a background `serve` process that outlives the call. Elsewhere the flag is refused. The desktop app's node uses the driver inside the app instead (Included driver row below). |
| Mac bundle | [ADR 0080](adr/0080-ready-to-run-mac-bundle-with-cua-driver.md) (proposed; not built or run on a Mac). `image/package-macos.sh` takes the driver only from the archive with the pinned SHA-256, requires Cua AI's signature and version 0.78.0, and signs `croffle` ad hoc: no Developer ID, no notarization, and no change to quarantine, Gatekeeper, or privacy settings. At `./croffle run --computer-use`, also from the background service, the `CuaDriver.app` beside the real `croffle` file is used, never one found through the working directory, `PATH`, or a variable; if anything is there and fails a check, the node exits with status 1 without trying another copy. Checks: no symbolic link at the app, `Contents`, `Contents/MacOS`, or the executable, the installer's Developer ID requirement (stricter than the one above for `/Applications`), `CFBundleExecutable`, `CFBundleIdentifier`, and version 0.78.0 or later, repeated before every restart of the driver. The node runs the app's `cua-driver serve` on the socket `cua.sock` in a new 0700 temporary directory with a random name, one per node run, with `DO_NOT_TRACK=1` and without `CROFFLE_*` or the two upstream variables that would make it act with the terminal's permissions. It refuses every call until the service reports its own macOS permissions, and stops a service that reports another program's. Tool calls use `mcp --embedded` on that socket, which cannot launch another copy. Upstream creates the socket with mode 0600 and accepts only the same user. A `/bin/sh` guard holding a pipe from the node stops the service and deletes the directory when the node ends, also after SIGKILL; on a normal stop a service that has not ended after 10 s is killed with its process group. It can stay running only if the guard is killed too, or if it ignores the stop after the node was killed. |
| Included driver | [ADR 0280](adr/0280-cua-driver-inside-the-desktop-app.md) (proposed; not run in croffle's app, nor on Windows). Only `croffle managed` uses it, after a non-empty `CROFFLE_CUA_DRIVER` and before, on macOS, `CuaDriver.app`. It is the unmodified `cua-driver` of the official 0.78.0 release: every build checks the archive's pinned SHA-256, also of a kept copy or one named by `CROFFLE_CUA_DRIVER_ARCHIVE`, and Cua AI's signature on the program, and nothing signs it again. On Windows only the x64 installers of `native/windows/package.ps1` include it. It is found only from the real place of the node's program: `../Helpers/cua-driver` on macOS, `cua-driver.exe` in the same folder on Windows. If anything is there and fails its check, Computer Use is off and no other copy is tried. On macOS, before each start of its service: a real executable file, no symbolic link at it or at `Helpers`, and `codesign --verify --strict` with Cua AI's Developer ID requirement (identifier `cua-driver`, team `YCK386LBJ7`). On Windows the node requires only a regular file: whoever can replace it can replace `croffle-node.exe` too. It runs embedded as a child of the node, so on macOS it has croffle's own permissions, and it never asks for any. |
| Agent screen observations | [ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md) (proposed). Only the agent's `croffle` tool can observe: `/computer[@<node>]` with `{"type":"screenshot"}` (also `{"type":"get_desktop_state"}` or exactly `{"action":"screenshot"}`, both normalized), `{"type":"list_windows"}`, `{"type":"get_window_state",…}`, or `{"type":"zoom",…}` goes to the node's `computer_observe` with `{"action":<normalized object>}`; every other `type` stays a `computer` input. The same text typed in chat is refused `invalid` inside the node hub before any node is contacted. Observations count as the `computer` approval category, including the approval card with the exact action text in Manual; device, grant, scope, and whether the bot may use the node are checked before dispatch, and before the result is released the device, the node's `screen` grant for that bot, and the answering link are checked again. The engine re-checks the image (PNG or JPEG by its bytes, 1 byte to 4 MiB); a missing image on a successful capture that asked for one, an image on any other answer, or a changed link fails `unavailable`. Events hold the action (`ai_tool` or its approval) and then only `result` `Screen observed` (also for `list_windows`) or `Screen observation failed` (the node tool's error); engine faults stay bare fault codes. Neither the image, the tree, nor window text is written to events or logs; the image also goes live to the open chat (see AI screenshots in chat). The tool text passes the secret guard before the model sees it; the image is not inspected. Claude Code gets the text plus an MCP `image` block through the engine's in-process `croffle` tool; Codex gets an `inputImage` data URL in the dynamic tool result (in code mode the model passes it to `image(…)` to look). The `croffle` command-line helper stays text-only. Each CLI keeps the image in its own session transcript in the account's profile directory. |
| Node browser | [ADR 0079](adr/0079-browser-for-bots-on-a-node.md) (proposed). On Linux and macOS, off unless `CROFFLE_AGENT_BROWSER` and `CROFFLE_BROWSER_PROFILES` are absolute paths. One profile directory and one agent-browser session per bot ID, actions of a bot one at a time, 25 s each; each chat of the bot is bound to a tab of its own by the engine's `pin`, which names tabs only and refuses those of other chats ([0401](adr/0401-browser-view-with-a-tab-per-chat.md), proposed); the browser closes after 10 minutes without one. Actions are parsed onto fixed agent-browser commands passed on stdin; its environment is cleared except for the browser's path, `CROFFLE_BROWSER_PLATFORM`, locale, time zone, and temporary directory, stderr is discarded, and errors are fixed texts. `snapshot` and `read` take an `offset` into the whole text and answer one page of it. `observe` ([ADR 0261](adr/0261-browser-answers-that-show-the-page.md), proposed) answers the page or what changed since the bot last saw it; for that the latest page per bot, up to 1 MiB, stays in memory, with filled passwords [masked](#after-a-direct-fill). The default browser service keeps those passwords in memory for that ([ADR 0272](adr/0272-masked-secrets-and-one-time-codes-in-chat.md), proposed). So does the latest picture a viewer got, whatever it shows, for viewers alone while a dialog is open. `watch` ([ADR 0305](adr/0305-real-time-live-browser-view.md), proposed) is the live view, for viewers alone and never offered to the AI: an unmasked picture and the tabs as soon as either changed, also while an action runs. It uses one more loopback debugging connection, with fixed requests only: a screencast or screenshot of the active tab, the titles and URLs of the tabs, whether a tab can go back or forward, and news of dialogs, which it never answers. It opens no port and runs no script, keeps only the latest picture of each tab looked at in memory, and ends about 3 s after the last call. Since the proposed [ADR 0367](adr/0367-a-new-browser-view.md) a viewer can also look at another tab with `watch`, by screenshots about 3 times a second, and get a single picture of any tab with `thumbnail`, for which one more such connection opens for a moment, at most 9 s. Neither changes the active tab or gives a page the focus, but a background page paints while it is looked at, as it would not otherwise. The tabs' IDs and URLs go to viewers alone. A node answers up to 16 such calls at once beside its other tasks. With `CROFFLE_BROWSER_PLATFORM` set, one more loopback debugging connection per browser sets the [desktop it presents](#browsers-for-bots) and reads nothing of the bot's pages. URLs: `http` or `https` without credentials, at most 4096 bytes; loopback, link-local, and unspecified addresses are refused, in Chromium too, so redirects and links are covered. Action contents are never logged. |
| Default browser | [ADR 0079](adr/0079-browser-for-bots-on-a-node.md) (proposed). The Compose service `browser` runs `croffle-browser`, which has the browser part of the node and nothing else: no node link, key, scope, shell, files, or screen; it is not a node or device. It listens only on the Unix socket `/cache/croffle-browser/control.sock`, without authentication: access to its volume or directory decides. One request per connection. Ordinary JSON-RPC `tools/call` of `browser` with the engine's bot ID and its answer are each at most 131072 bytes, plus at most one image under the node link's limit. Only a [secure form](#vault-and-secure-forms) request can use up to 800 KiB for JSON escaping. The engine finds out whether the service is there by connecting and closing, which starts no browser. Profiles, commands, URLs, and time limits are those of the Node browser row. |
| Vault | Paired-device `GET` and `POST` on `/api/vault` and `/api/vault/requests` (256 KiB POST limit). HTTPS or HTTP from a local client address under the default ingress policy. See [Vault and secure forms](#vault-and-secure-forms). |
| Browser actions of the agent | `/browser` (the default browser) and `/browser@<node>` (that node's) only through the `croffle` tool; typed in chat it is plain text. Neither falls back to the other. The engine sets the bot ID, checks the browser or node before asking, and refuses unknown fields and any type but `open`, `new_tab`, `snapshot`, `read`, `screenshot`, `tabs`, `tab`, `close_tab`, `back`, `forward`, `reload`, `click`, `fill`, `press`, and `scroll`, and since the proposed [ADR 0261](adr/0261-browser-answers-that-show-the-page.md) `hover`, `check`, `uncheck`, `select`, `type`, `wait`, `click_at`, and `steps`, and since the proposed [ADR 0325](adr/0325-browser-scripts-in-one-call.md) [`script`](#browser-scripts). The AI cannot send the engine's own `resume`, `observe`, `watch`, `thumbnail` and `frame`, nor name a tab in `close_tab`. Its `open` becomes `resume`, which shows a tab of that bot already at exactly that URL without loading it and else loads the URL ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md), proposed). On Auto the engine sends `observe` after each action that worked and was no look, under the same checks and without an event, and answers with what it says; if it fails, the action still counts as done. `steps` holds 2 to 10 actions that stay on a page (at most 100 s) and is refused on Manual; turn, device, grant or lock, and approval mode are checked again before each one, and it stops at the first failure, dialog, other address or tab, or when the user takes control. `click_at` needs a screenshot from the same turn. All actions are in the `computer` approval category. `ai_tool` holds only the type, the node if given, and for `open` and `new_tab` the host name of some public addresses ([Tool details in the shared log](#tool-details-in-the-shared-log)); an approval leaves out text typed, selected, or waited for, URL queries and fragments, and path parts that look secret; the `result` is `Browser action done` or `Browser action failed`. For `steps` the log holds neither their types nor how many ran. Page text, addresses, titles and dialogs reach the bot without passing the secret guard ([ADR 0272](adr/0272-masked-secrets-and-one-time-codes-in-chat.md), proposed), and so do images; a screenshot also goes live to the open chat (see AI screenshots in chat). Device, grant, and link are checked again before the answer is released. An action written to the browser service or the node's link also writes `ai_screen` with the turn, the node if there is one, and `:browser`, nothing of the action ([ADR 0082](adr/0082-one-screen-for-computer-and-browser.md), proposed). |
| AI screenshots in chat | [ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md) item 10 (proposed). `GET /api/sessions/{id}/screenshots` follows the screen relay's rules (`croffle.v1`, no query, same origin, binary `Authenticate` with an active device key and cursor `0` within 10 s, binary `ready`), for an existing chat that is not `channel_only` (else `invalid`, close 1007). It only sends: one binary message per image the AI got, the 8-byte big-endian cursor of the call's `ai_tool` or `approval_requested` event, one byte (`0` computer, `1` browser), and the unchanged PNG or JPEG of at most 4 MiB. Any text or binary message from the client after `ready` closes with 1007. Before each image the engine checks that the event is of that kind and chat, that the chat is not `channel_only`, and that the device is active (else close 1008, not sent). There is no database check while idle, so a revoked device's idle socket can stay open but receives nothing; a ping goes out every 10 s, and 20 s of silence drop the socket. At most 8 images wait in the engine's memory for all sockets together, none while no socket is open; a client that lags skips the oldest. No replay, event, history, database row, file, or log line holds an image, except a database row for one the AI then sends with `/images` (see Images in chat). The app connects only while the page is visible, tries at most 3 times in a row, closes on a message with another shape, source, or image signature or over 4 MiB, and shows the images as `data:` URLs, each only once its tool step or its line in the approval card is opened ([ADR 0154](adr/0154-ai-screenshots-inside-their-tool-call.md), proposed). |
| Images in chat | [ADR 0113](adr/0113-images-in-chat-in-both-directions.md) (proposed; risks in [Images in chat](#images-in-chat)). `POST /api/chat/images` (active device key, the usual `Origin` rules) takes one raw PNG or JPEG of at most 4 MiB (else `413`; another or no `Content-Type` `415`) and answers `{"id"}`, 32 lowercase hex characters, valid for that device, one message, and 10 minutes. The engine decodes the whole image: bytes of another type, an image that does not decode (a JPEG with damaged scan data may pass, as in browsers), a side over 8000 pixels, or more than 40 000 000 pixels are `400`, a 25th waiting upload of a device `429`. An upload may take 60 s. Expired uploads are refused at once and deleted at the next upload of any device, a revoked device's waiting ones with it. `SendChat.image_ids` takes over 1 to 6 of them, together at most 8 MiB, in order, in the transaction that stores the `user` event, or none: an unknown, expired, used, or other device's ID, or a node action with images, is `invalid` with the connection kept open, and nothing is stored. `GET /api/chat/images/{cursor}/{index}` (active device key, no query) answers one stored image unchanged with its checked type, `nosniff`, and `no-store`; an unknown one, or one of a `channel_only` chat, is `400`. Images are rows of `croffle.chat_images` (migration `0064`). The agent's `/images` ([documents.md](documents.md#agent-tool-images)) stores 1 to 6 images as an `assistant_images` event: small `data:` URLs, public `https` addresses, which the engine fetches with the address checked and pinned as for outgoing webhooks, without redirects, proxy, or credentials, and with a bounded read, the last picture the AI got in the same reply as `{"screenshot":<number>}`, from the engine's memory and unchanged (another number is `conflict` and shows nothing; [ADR 0157](adr/0157-show-a-screenshot-the-ai-just-took-in-the-chat.md), proposed), or a PNG or JPEG file on a node as `{"path","node"?}`, under the scopes, bots, paths, and approval of `/read` (the approval names node and path) and unchanged. With `{"op":"generate"}` it stores one picture made by a Codex account of the bot ([ADR 0358](adr/0358-images-from-nodes-and-every-bot.md), proposed; risks in [Generated pictures](#generated-pictures)). |
| Files in chat | [ADR 0318](adr/0318-files-in-chat.md) (proposed; risks in [Files in chat](#files-in-chat)). `POST /api/chat/files` (active device key, the usual `Origin` rules) takes JSON with exactly `name` (1 to 128 characters, no control characters, `/` or `\`), `type` (`text`, `csv`, `xlsx` or `pdf`), `data` (the original in standard base64) and, for `xlsx` and `pdf` only, `text` and optionally `truncated`. Text and CSV originals are UTF-8 without NUL, not blank, at most 1 MiB; `.xlsx` and PDF originals at most 10 MiB with the signature of their type, their `text` at most 1 MiB without NUL and not blank. Anything else is `400`, a larger body `413`, a 25th waiting upload of a device `429`. The engine parses neither `.xlsx` nor PDF. The answer `{"id"}` follows the rules of image uploads: one device, one message, 10 minutes, deleted when expired or the device is revoked. `SendChat.file_ids` takes them over in the transaction that stores the `user` event, together with its images, or none. `GET /api/chat/files/{cursor}` answers `{"files":[{"name","type","bytes","truncated"}]}` and `GET /api/chat/files/{cursor}/{index}` the original as `application/octet-stream` with `Content-Disposition: attachment`, `nosniff` and `no-store`, both to an active device only; an unknown file, or one of a `channel_only` chat, is `400`. Files are rows of `croffle.chat_files` (migration `0141`). The agent's `/files` ([documents.md](documents.md#agent-tool-files)) reads their text within the turn's own chat. |
| Browser viewer | `GET /api/browser/{bot}` (default browser) and `GET /api/nodes/{id}/browser/{bot}` follow the screen relay's rules (`croffle.v1`, no query, same origin, binary `Authenticate` within 10 s, binary `ready`), for an existing bot and, for the latter, a node with the effective `browser` scope that the bot may use (see Bots of a node). Then JSON text messages of at most 16 KiB, on two lanes that don't wait for each other ([ADR 0305](adr/0305-real-time-live-browser-view.md), proposed). Pictures are pushed between the app's `watch` and `pause`; with 3 of them not confirmed by `shown` the engine takes no more, and it keeps none for later. Requests are answered one at a time; a second before the answer, or a `shown` without a picture, closes the socket. A URL over the node's 4096 bytes is `invalid` and never sent on. Watching needs no control and is possible for several viewers, who take turns at 16 `watch` calls per node or default browser, apart from the 4 task slots, or at 2 `frame` calls among those with an older one. The app can send neither. Since the proposed [ADR 0367](adr/0367-a-new-browser-view.md) it can also send, without control, `view` to look at another tab than the bot's, which stays active, and `thumbnail` for one picture of a tab, which takes one of those 16 turns. Both name a tab by an ID of at most 64 letters, digits, `.`, `_` and `-`, bring pictures under the same checks as any other, and don't count as use of the browser. Taking control ends a `view`. So any viewer can see every open tab of the bot, with its title and address, and as `chat` and `busy` the session ID of the chat of this workspace that works in it and whether it does now, never the chat's title ([0401](adr/0401-browser-view-with-a-tab-per-chat.md), proposed). Every action needs control, which one viewer per browser of a bot can hold; `take` waits at most 45 s for the bot's running action. The actions are `open`, `new_tab`, `tab`, `close_tab`, `back`, `forward`, `reload`, `pointer`, `type`, `press`, `scroll`, and `zoom`; `zoom` ([ADR 0296](adr/0296-zoom-in-the-live-browser-view.md), proposed) takes only 11 fixed percents from 50 to 200, is refused to the AI, and is set back to 100 by the bot's next look; `pointer` clicks left, or right with `"button":"right"` ([ADR 0355](adr/0355-a-menu-on-every-right-click-and-shortcuts-to-change.md), proposed), which is refused to the AI too. `close_tab` can name another tab than the active one. Device and grant, for the default browser also the Vault epoch, are checked every 2 s, before every action, and as the last step before every picture, so one taken before a lock or revocation isn't sent after it; the check holds no lock while the browser waits for a new picture. Bytes already handed to the connection can still arrive; a viewer silent for 20 s is dropped. After 10 minutes without an action of the bot or a viewer, a view opened, or control taken or given back, the engine ends every view of that browser with the code `idle` ([ADR 0310](adr/0310-end-unused-live-browser-views.md), proposed); pictures and a bot that waits for control don't count. Every end of the connection gives control back. Requests, URLs, and pictures are never logged. In the app it shares the floating screen with the desktop ([ADR 0082](adr/0082-one-screen-for-computer-and-browser.md), proposed): it starts view-only also when it opens on its own. Control is asked for only in the expanded view ("Take control"), and the app sends input only once the engine has granted it; the small view never sends any. "Cancel takeover" or Shift+Esc withdraws a pending request. Minimizing gives control back or withdraws the request, and switching the source, browser, or bot, "Stop preview", and "Close screen" end the connection. |
| Browser container | Opt-in with `deploy/compose.browser.yaml` in ordinary Compose (built locally unless `CROFFLE_BROWSER_IMAGE` names another image, which `up` never pulls by itself); included by `pnpm dev` and the Dokploy template: `croffle-browser`, agent-browser 0.45.0 checked by SHA-256, and Debian's Chromium, unpinned. UID 65532, read-only root, all capabilities dropped, `no-new-privileges`, no published port; writable are the volumes `browser-socket` (the socket; mounted read-only in the engine; in development the directory `cache/croffle-browser` instead) and `browser-profiles` and two `noexec` tmpfs. Chromium's sandbox stays on: a wrapper drops the `--no-sandbox` that agent-browser adds in containers, and `deploy/browser/seccomp.json` is Docker's default profile plus the namespace calls the sandbox needs. A managed policy blocks `file://`, downloads, and file dialogs. The container is alone on the network `browser`, which has unfiltered outbound access, and shares no network with the engine, Caddy, Traefik, or PostgreSQL. |
| Node screen link | `open` is answered with `close` unless the effective scopes include `screen` and either `CROFFLE_VNC_PORT` names a port or, on macOS or Windows, the variable is unset (Node built-in screen rows below). A set but invalid `CROFFLE_VNC_PORT` (empty, not UTF-8, not a port) answers every `open` with `close`, with no fallback. With a port the node connects only to that port on `127.0.0.1` (5 s limit) and answers `opened`. One stream at a time; a second `open` gets `close`. RFB bytes are relayed both ways in chunks of at most 65536 bytes and never logged; ending the session or dropping the stream closes the local connection. |
| macOS installer | `node/install-macos.sh` ([ADR 0069](adr/0069-cua-driver-bundled-with-the-macos-node.md), proposed; not run on a Mac): no arguments, macOS 14 or later, never as root and never `sudo`. It runs from a checkout only and downloads the pinned release URL with `/usr/bin/curl` (`https` only, also for redirects) into a private temporary directory, and only when it has to install the app. The archive must match the pinned SHA-256 and a listing check (only regular files and directories below its top directory, no `.`, `..`, absolute, duplicate, or unusual names) before only `CuaDriver.app`, `LICENSE`, and `THIRD_PARTY_NOTICES.md` are extracted, into a staging directory inside `/Applications`; system tools run by absolute path. The staged app must pass the same signing requirement as `--computer-use` with identifier, executable, and version 0.78.0, and is moved to `/Applications/CuaDriver.app` by one `rename(2)` into an exclusively created empty directory, then checked again. An existing app there is kept only if it passes that requirement at 0.78.0 or later; anything else is never replaced, moved, or deleted. Notices go to `~/Library/Application Support/croffle/cua-driver-rs-0.78.0/`. It runs `lsregister -f` on the app, then `cargo install --locked --force` with a fresh temporary target directory. It runs no Cua Driver code, pairs nothing, asks for or changes no macOS permission, Gatekeeper, or quarantine setting, and edits no shell profile or `PATH`. Trust rests on the pinned hash (download) and Cua AI's Developer ID (any app it keeps). |
| Node installer | `image/install.sh --source <file\|https-url> --sha256 <64-hex> [--bin-dir <dir>]` (Linux and macOS): both arguments are mandatory and there is no default download location. The file is copied or downloaded (`https` only, TLS verified, `https`-only redirects; plain `http`, `file`, other schemes, and URLs with credentials are refused) into a private temporary directory, checked for size (at most 256 MiB), SHA-256, and executable format (ELF on Linux, Mach-O on macOS), and renamed atomically to `<bin-dir>/croffle` with mode 0755 (default `$HOME/.local/bin`, or `/usr/local/bin` for root). It never pairs, starts, installs a service, or edits `PATH` or profiles. The hash protects the binary, not the script: piping a downloaded script into `sh` runs whatever the server sent, so download it, read it, then run it. |
| VM image | `image/build.sh` builds a NoCloud seed for a Debian 13 cloud image from a clean commit: `artifacts` (Docker, network, operator machine) builds the node and one local engine image for both services (`images/engine.tar`, no vendor CLIs), pulls PostgreSQL and Caddy by digests from an operator-reviewed pins file, and adds the commit's source archive and licenses; `seed` (offline, deterministic) writes `SHA256SUMS` and a `user-data` that pins its hash, the first-boot script, and one SSH public key (password login and root login off); `iso` packs it. First boot (root, once) verifies the manifest hash and every file (no unlisted, missing, symbolic-link, special, or out-of-tree files). It requires exactly three image archives: the shared engine, PostgreSQL and Caddy. Even a manifest-listed extra image is rejected. It generates fresh engine secrets on the VM into `/etc/croffle/engine.env` (0600), loads the bundled images, and starts the stack on `127.0.0.1` with `--no-build --pull never`, empty `CROFFLE_AI` and all CLI install flags set to `0` (no CLI downloads or AI replies; default egress remains). It installs `/usr/local/bin/croffle` for a system user `croffle-node` (not in the `docker` group) with `/var/lib/croffle-node/{work,state}` (0700) and the wrapper `croffle-node-session`, which runs `croffle` as that user with a fixed environment (`CROFFLE_NODE_SCOPES=shell,files`, and `CROFFLE_NODE_STATE`, so pairing installs no service); it never pairs or starts the node and installs no VNC server or Cua Driver. Only Compose startup is offline: cloud-init installs `docker.io` and `docker-compose` from apt's signed repositories. |
| Web client | Served by the engine (Engine web UI) and talking only to its own origin with path-only URLs: `POST /api/pair`, then the device key only in `Authorization: Bearer` for `/api/bots`, `/api/nodes`, `/api/devices`, `/api/ai`, and the other device routes, and only in the first binary `Authenticate` frame of `/ws`, the screen relay, the browser viewer, and AI screenshots in chat. Page addresses can name Friends (including a public friend address in a `#friend=` fragment), Join room, a shared room by ID, a Settings page name, alone, with the engine's own ID of the entry open there and a fixed tab, panel, or part name, or with a fixed item ID; the bot numbers of a new chat; or a chat number, alone or with a message's event cursor or the node and bot numbers of the screen or browser shown. They never hold a title, label, text, search, form value, key, web page a browser shows, or an outside service's ID, and give no access without a device key. They have no query, except the bot numbers of a new chat (`/chats/new?bots=7,3`), never its draft text. A pending confirmation is not in the address, and opening an address never confirms, submits, sends, takes control, or starts a sign-in. A `#pair=` fragment is taken from the address bar and history once, before the first render, and submitted automatically at most once (also under React StrictMode); further [profile submissions and retries](#pairing-with-a-profile) require user action; the pairing field takes a bare 64-hex token or a link on the same origin, and links to other origins are refused. With a stored key, a link is redeemed only after the user agrees to replace it. Every `POST /api/pair` sends `"kind":"device"`, and the answer must be kind `device`; a node link is refused by the engine like an invalid, used, or expired token, shown with one generic message for all of these, and stays unused. Before any `POST /api/pair`, including one from a `#pair=` link, the client reads its key store (retrying once); a store that still fails (a locked credential store, corrupt stored data) blocks pairing with a fixed message and the token is not sent, and a key found on the retry is kept instead. If saving the new key fails after redemption, or the user disconnects while it is in flight, the client revokes the new device with its own key (`POST /api/devices/{id}/revoke`) and keeps any earlier pairing; if that revoke fails, for example without network, the message says that the new device may still have access and to revoke it from a paired device. `/ws` frames are bounded to 64 KiB both ways and decoded with the schema rules; IDs and cursors are exact `bigint`s, and JSON numbers a double cannot hold exactly are refused. It reconnects with backoff from 1 s doubling to 30 s, resumes from its last cursor, pings after 25 s of silence, and treats 60 s of silence as a dead socket; it polls nodes and devices every 15 s while online and reloads bots on a bot event. Events live in memory only (at most 5000); earlier events of the open conversation come from `POST /api/chat/history` as the reader nears the top, in a bounded window whose pages far from the reader are dropped and loaded again with `after` on the way back down, and are never written to storage; each AI reply is built per session from the replayed and live `ai_started`, `ai_delta`, `assistant_part`, and `assistant` events, so every device sees it grow, and a finished reply replaces its deltas, which are then dropped from memory (stopped or failed turns keep theirs, with a fixed "stopped" or "failed" note; `ai_fallback` shows as a line naming what the reply switched to, without the account's ID). Send stays available during a reply; while a turn is open, Stop sits beside Send and posts `POST /api/ai/cancel` with the running turn's `ai_started` cursor (a `409` means the turn already ended), never a queued one. When the 5000-event cap is reached, the oldest events go first, except an open turn's `ai_started` and its pieces, so the live reply stays whole and Stop keeps working; an ended turn is evicted together with its pieces and final event, and only when open turns alone exceed the cap are their oldest pieces, then starts, dropped. `ai_tool` events show as one line naming the action in fixed words, without the internal command, the bot, or the node; it opens only when there is more to read, such as a shell command (hidden characters revealed) and its output, a file's path and the contents written, or the reason of a failure ([ADR 0081](adr/0081-tool-steps-in-plain-words.md), proposed), and approvals the agent requested still show the action and name it as the requester. Ordinary user and bot messages, live, streaming, and replayed, show a limited Markdown subset (bold, italic, strikethrough, inline and fenced code, quotes, lists, headings, ordinary line breaks kept); HTML in a message is never interpreted, images written in Markdown are never loaded, only absolute `http` and `https` URLs without user information and addresses for other apps whose scheme is not [refused](#links-out-of-the-app) become links, and hidden characters are still spelled out (for example U+200B). Commands, approvals, tool calls and their output, and channel messages stay literal text. Copy message and Quote reply keep the source Markdown with hidden characters spelled out; Copy message link copies only the message's address on this origin (see Message links under [M4 app and device keys](#m4-app-and-device-keys)); and the composer's formatting tools only edit the draft, which is sent exactly as typed. `settings_changed` events are never shown in chat; they refresh open settings. Chat text is never sent to a channel: `/say` and `/react` typed by the user are ordinary chat for the AI. Actions appear when the engine confirms them, except chat messages, which show as soon as they are sent ([ADR 0267](adr/0267-show-sent-messages-at-once.md), proposed). `unauthorized` or `forbidden` on the socket, or `unauthorized` from the API, clears the stored key and every event and returns to pairing; "Disconnect" (after confirmation) clears this device's stored key without revoking it. Revoking a device in Settings → Devices, or a node there or in Settings → Nodes, asks for confirmation. The device list shows active devices and nodes only, renders the engine's address, label, and times as plain text, and claims no online state; a revoked entry leaves the list ([ADR 0042](adr/0042-device-list-details.md), proposed). Errors shown are fixed messages. The key is held in memory while the app runs and is never rendered or logged. Except in the Mac and Windows apps (Desktop preferences), the light/dark choice is kept only in `localStorage` entry `croffle.theme`, a resized chat list's width only in `croffle.pane-widths`, clamped so the conversation keeps at least 23rem, and Compact Mode turned off only in `croffle.compact-chats` (Device key storage). Unread counts of the chat list live in the page's memory only and are never sent to the engine ([ADR 0103](adr/0103-compact-mode-for-the-chat-list.md), proposed). A "Model for this chat", "Effort for this chat", or "Fast mode for this chat" choice is kept only in the page's memory, per pairing and session, while the provider of the bot's first step still matches; it is sent only in that chat's `SendChat` frames, never written to a setting, browser storage, or the URL, and is lost on reload. |
| Device key storage | The device key is stored by platform: in the native shell only the OS credential store, on macOS a private file (see Native shell below); in a browser that is a secure context with Web Crypto and IndexedDB (`https`, `localhost`, loopback addresses) the key is sealed with AES-GCM (256-bit key, 96-bit random IV, fixed associated data) under a non-extractable wrapping key generated anew on each save, both kept in IndexedDB database `croffle`, store `credentials`; elsewhere, for example plain `http` on a LAN address, the bare key in `localStorage` entry `croffle.device-key`. A key left in `localStorage` from an insecure visit moves into IndexedDB when the origin later offers Web Crypto. A store that fails, or holds a missing wrapping key, ciphertext that does not decrypt, or a value that is not a 64-hex key, is an error ("pair this device again"), never a reason to use another store. Clearing removes the key from IndexedDB and `localStorage`. `sessionStorage` is not used. Apart from the [notification choices](#notifications), the only other stored entries are Compact Mode of the chat list, `localStorage` `croffle.compact-chats` (`false` while it is off, removed when it is turned on; [ADR 0103](adr/0103-compact-mode-for-the-chat-list.md), proposed), the theme choice, `localStorage` `croffle.theme` (`light` or `dark`), written only when the user switches the theme, and the chat list's desktop width, `localStorage` `croffle.pane-widths`, a JSON object with only the field `roster` (positive integer CSS pixels), written only when the divider is moved or reset and removed on a reset ([ADR 0043](adr/0043-resizable-workspace-panes.md), proposed; a `screen` field from before [ADR 0071](adr/0071-nodes-in-settings-and-a-floating-screen.md) is ignored). None is sent to the engine, all are kept when the key is cleared, and a missing or invalid value, or refused storage, falls back to the defaults. In the Mac and Windows apps these three choices are not in web storage but in the app's own file (see Desktop preferences below). |
| App services | `channel` events are never shown; the app skips one an older engine still sends (see Channel messages). The agent's channel tool calls show as one line naming the platform's room ("Sending to Slack room…", "Sent to Slack room", "Reacted in Discord room", "Read Slack room"), without the internal command; it opens only when there is more to read, such as the text sent, the reason of a failure, or `/recent` output, which is marked "External, untrusted". Channel outcomes and fault codes, including those logged before M6, are shown as fixed messages (for example "Not sent. The linked room changed since the approval." for `conflict`). The app offers no user `/say` or `/react` command. The telemetry question appears once per workspace while `asked` is false, with the switch on; its answer is posted with `first:true`. Only after an answered, enabled preference on an engine with a report endpoint does a page send one `app_open` per load and, on the first `error` or `unhandledrejection` event, re-read the preference and send one `app_crash` without any detail of the error. An opt-out stops reporting at once in that page and, through a `BroadcastChannel`, in its other tabs; other devices read the preference again when they become visible, and the engine checks it on every report anyway. Settings offer the telemetry switch and, separately, [notifications on this device](#notifications). Since M6 Settings also list the AI accounts (metadata only: label, provider, status, reported account label), add an account (which starts its CLI sign-in), sign in again, check, cancel a sign-in, remove an account after an inline confirmation, and set each bot's ordered account and model steps ([ADR 0034](adr/0034-ordered-account-and-model-steps.md)). The sign-in link (shown only when `https` without user information, port, or fragment, opened in a new tab with `noreferrer noopener`) and the Codex device code are held only in the dialog's memory on the starting device while the sign-in waits, and dropped when it ends or the dialog closes; a pasted Claude Code code goes through a masked field without autocomplete that is cleared at once; none of them reaches a URL, storage, a log, or chat. A `settings_changed` event reloads the telemetry or AI section without overwriting unsaved edits (the dialog says another device changed it). The "Add node" dialog asks `POST /api/nodes/pair` for a one-time link and shows install-and-pair lines per OS that never contain the link, token, or origin: the node reads the link from the clipboard on stdin or at its own prompt, so it stays out of shell history and the process list. The link lives only in the dialog's memory and is dropped when the dialog closes, the link expires, or a node pairs; a loopback origin is flagged as reaching only an engine on the same computer. Clipboard history or sync can still keep the link, and a substituted clipboard could pair the node with another engine (the node prints the origin it paired with). |
| Node built-in screen (Windows) | [ADR 0212](adr/0212-windows-desktop-and-screen.md) (proposed). One local Yes authorizes one stream for both viewing and control. The primary display is limited to 1280 × 800 at 10 frames per second. No VNC port or password. The viewer signals takeover on the `croffle Windows` desktop as described below; this is not authentication. Hand-back releases held keys and buttons. Locking the PC, pressing Ctrl+Alt+F8 locally, disconnecting, or changing the primary display or its resolution ends the stream. No support for controlling the secure desktop. |
| Node built-in screen (macOS) | ADR [0051](adr/0051-built-in-screen-on-macos-nodes.md) (proposed). No listening socket: the node itself is the RFB server at the end of the relayed stream. Every `open` checks Screen Recording silently (`CGPreflightScreenCaptureAccess`); without it the node prints one fixed hint on stderr and answers `close`. Otherwise it captures the primary display with ScreenCaptureKit, pointer included, scaled to fit 1280 × 800 logical points (never enlarged), at most 20 frames per second, and answers `opened` only after the first frame (5 s limit, else `close`). Capture stops when the stream ends; a capture error or a blank or suspended screen status ends the stream at once, while an idle status keeps the last picture. stderr carries fixed wording or ScreenCaptureKit's error text, never pixels or input. RFB 3.8 only, security type None (the engine already authenticated the device and checked the `screen` grant), desktop name `croffle macOS`, Raw or Zlib, only 32-bit depth-24 true color pixel formats. ClientCutText is read and discarded and the node never sends clipboard text; any other unknown client message, an update request outside the framebuffer, or a capture end closes the stream. Pointer positions are clamped to the framebuffer. Takeover input becomes CoreGraphics `CGEvent`s on the primary display; the first input of each viewer checks Accessibility silently, and without it nothing is posted and the stream ends. Only the first failed check of each permission per node run requests a prompt. Later failures still close the stream; no grant is cached ([0231](adr/0231-mac-screen-permission-checks.md), proposed). A key-up of `VoidSymbol` (`0x00ffffff`) and the end of the stream release every key and button the node holds. Pixels, keys, and pointer input are never logged. The node never changes or bypasses the macOS privacy settings. |
| Screen viewer | noVNC 1.7.0, loaded on first use before the relay socket opens (a failed load is retried next time). The client sends `Authenticate` with cursor `0` on `GET /api/nodes/{id}/screen` (same origin, `croffle.v1`), reads at most a 1 KiB `Error` refusal, and on the binary `ready` hands the open socket to noVNC in the same message callback, so no RFB byte is lost. The view starts view-only; "Take over" switches noVNC to interactive input until "Exit takeover", and "Stop preview" or "Close screen" closes the session. A VNC login that the server asks for is requested in a dialog, sent once inside the relayed stream, and dropped; nothing is stored. The engine ends the stream when the device or the node's `screen` grant is no longer valid (Screen relay). Entering takeover on `croffle Windows` sends a `VoidSymbol` key-down. Leaving takeover on `croffle Windows` or `croffle macOS` sends one key-up of `VoidSymbol` (`0x00ffffff`) first, so the node releases keys and buttons whose key-ups noVNC drops when it returns to view-only; other desktops get nothing extra. The viewer floats over the open chat ([ADR 0071](adr/0071-nodes-in-settings-and-a-floating-screen.md), proposed); it starts view-only also when it opens on its own, "Take over" is offered only in the expanded view ([ADR 0082](adr/0082-one-screen-for-computer-and-browser.md), proposed), minimizing ends a takeover, and expanding or minimizing keeps the same connection. Choosing another node ends the connection, and the next one starts view-only. A refusal because another device is viewing is shown without an automatic retry. The app ties the viewer to the open chat: opening another chat closes it, and no viewer stays open out of sight. That is a display rule on one device, not isolation: every chat offers the same nodes, and the relay's one viewer per node is shared by all bots and devices. |
| Native shell | `croffle-native` (`native/`, Tauri v2, AGPL-3.0-or-later) opens one window, `main`, on one engine origin at a time. On iOS, macOS, and Windows the user chooses it (see Server choice below); on Android it is the required HTTPS `CROFFLE_ENGINE_ORIGIN` at build time; on Linux it is `CROFFLE_ENGINE_ORIGIN` at run time, else its value at build time, else `http://127.0.0.1:8080`. The origin must be `http(s)://host[:port]` without credentials, path, query, or fragment; plain `http` only for `localhost` or loopback, private, link-local, or ULA addresses; host names only ASCII letters, digits, hyphens, and dots. An invalid value of the variable stops the shell (exit 1). Navigation to other origins, new windows and popups, and downloads are refused; the address of a link out of the app goes to the system instead (see [Links out of the app](#links-out-of-the-app)). Web permission requests are refused except for notifications (not on Windows) and [camera prompts for pairing](adr/0214-device-pairing-qr.md) on the bundled setup page on iOS, macOS and Windows or the fixed HTTPS engine on Android. No microphone access; the drag-and-drop handler is off, the webview is incognito (no page data on disk; what the shell keeps itself is listed under Desktop preferences), and developer tools exist only in debug builds. `withGlobalTauri` is off, and `tauri-plugin-opener`, the only plugin besides the shell's own on iOS and Android, is used from Rust only (none of its commands is granted, its link handling is off); a runtime capability grants only `load_key`, `save_key`, `clear_key`, `open_composio`, `open_ai_sign_in`, `mcp_sign_in`, and `cancel_mcp_sign_in` to the remote engine origin (explicit port) in window and webview `main`, and none to local app URLs; on iOS, macOS, and Windows the commands under Server choice come on top, and on macOS and Windows the five under Desktop menu and node and the two under Desktop preferences, on macOS the one under Screen setup, and on Windows the four under [Notifications](#notifications). On macOS, where the page covers the title bar, the same capability also grants two core window commands, `start_dragging` and `internal_toggle_maximize` (`core:window:allow-start-dragging`, `core:window:allow-internal-toggle-maximize`), so script of the engine page can start a window drag and zoom or restore the window; no other core Tauri API reaches the page, and none on other platforms. On iOS only, the same capability also grants three more commands of the shell, `ios_notifications` (below), `ios_theme` (`{"dark"}`, a boolean), and `ios_haptic` (`{"kind"}`, exactly `selection`, `impact`, or `success`; any other text is `invalid`); they are not built for other platforms. `ios_theme` and `ios_haptic` call the shell's own Swift plugin (`native/ios/`, public UIKit and WebKit API), which sets the light or dark appearance and background colors around the page and plays the haptic, only while the app is in front and at most one per 0.1 s (others are dropped without an error). Both answer `null` and return no data; the plugin has no permissions of its own, so a direct call from the page is refused. The same capability grants `macos_notifications` and `macos_notify` only on Mac. `ios_notifications` and `macos_notifications` take `{"action","gateway"}` with `enable`, `disable`, `sync`, or `renew` and return `{"send_token"}` (a token, or `null` while off). On Mac, an enabled local-only choice returns `{"send_token":null,"local":true}` when the signed app lacks a push entitlement, either the app or engine has no gateway, or `sync` or `renew` finds an existing local-only choice. Off returns `{"send_token":null}`. Only `enable` may ask for system permission. The page passes `kind`, `sessionId`, `binding`, `title` and `body` to `macos_notify` for a local alert, with the optional `scheduled` and `question` of the [quick actions](#notifications). It never asks for permission. The same capability on both Apple platforms also grants `notification_key` and `notification_open` (see [Apple push](#apple-push)). For Apple push the gateway is the HTTPS origin fixed by `CROFFLE_GATEWAY_URL` at build time; an invalid origin stops the shell, and `enable` or a remote registration check refuses a different configured gateway with `mismatch` before sending any push token. `disable` remains available. The app follows no redirects and accepts a proof only for the `nonce` it is waiting for. The push token and revoke token stay in the shell's credential store, not the page; the iOS Keychain entry (`croffle notifications`) is available only while the device is unlocked and does not move to another device. Turning off unregisters and revokes the gateway registration, retrying revocation later on failure. Errors are `denied`, `mismatch`, and `unavailable`. The shell marks the engine page with `data-croffle-ios` or `data-croffle-mac` to select the interface, not as authorization. See [Notifications](#notifications). Each call of the shell's own commands is checked again before it runs: the `main` webview in the `main` window, showing a page of the engine origin, authorized only through that capability; anything else gets `forbidden`. `open_ai_sign_in` (`{"url"}`, [ADR 0232](adr/0232-ai-sign-in-from-the-app-window.md), proposed) applies the same guard and accepts only the [AI sign-in URLs](#m6-ai-clis-and-accounts) for the system browser. Neither opener logs URLs or system errors or returns them to the page. `open_composio` (`{"url"}`, [ADR 0095](adr/0095-composio-pages-from-the-app-window.md), proposed) hands an address to the system's browser only if it is exactly one of Composio's two key pages or an `https` `/link/<…>` address on `connect.composio.dev` or `app.composio.dev` without user name, password, other port, or fragment (a query is allowed); it answers `null`, which does not prove that a page opened; the shell never logs the address or the opener's error text, and no error contains either. On Linux and macOS the address is an argument of the system's opener (`xdg-open` or a similar program, `open`), so it is visible in the local process list for that moment. Errors are codes only: `forbidden`, `invalid` (a saved value that is not 64 lowercase hex, an address refused by either opener, or an unknown haptic), `corrupt` (a malformed stored entry, which is not cleared silently), `unavailable` (store locked, missing, or failed, the system did not open the page, or the iOS plugin failed), `unsupported`. Keys go to the OS credential store, on macOS to a private file, one entry per engine origin (service `croffle device key`, account the origin): Secret Service over D-Bus on Linux and the BSDs (a running, unlocked keyring such as GNOME Keyring or KWallet; 5 s bus timeout), the data protection keychain on iOS, and the Credential Manager with local, non-roaming persistence on Windows. On Android, Android Keystore protects encrypted entries in app storage; see [Android push](#android-push) for the additional commands and data. There is no fallback to another store. On macOS ([ADR 0150](adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md), proposed) the shell never calls the Keychain. Its entries are unencrypted files in `~/Library/Application Support/dev.croffle.client/credentials`, for either bundle identifier: services `croffle device key` and `croffle node key` per origin, and `croffle notifications` with the account `registration`. A file is named by the SHA-256 of service and account in lowercase hex, which hides nothing. The folder (mode `0700`) is created on the first save. Each folder from `~/Library` down is opened without following links, and the last must belong to the user with exactly that mode, or loading, saving, and clearing all fail. To be read, a file must be a regular file of the user with exactly mode `0600`, no second hard link, and at most 64 KiB; permissions are never repaired, and extended ACLs are not checked. Saving writes `<name>~`, syncs, and renames, under a `lock` file shared by all copies of the app; clearing removes only that entry. Errors carry no path. Entries that earlier versions left in the login keychain are neither read nor deleted. The macOS and iOS bundles merge `native/Info.plist`, which sets `NSAllowsLocalNetworking` and `NSLocalNetworkUsageDescription` so plain HTTP to a LAN engine can load, and the reasons macOS shows when it asks for access to Desktop, Documents, and Downloads for the [node in the desktop app](#node-in-the-desktop-app); `NSAllowsArbitraryLoads` is not set. The iOS bundle also merges `native/Info.ios.plist`, which holds only the window (scene) setup. |
| Screen setup (macOS) | [ADR 0153](adr/0153-set-up-the-screen-with-the-node-on-a-mac.md) (proposed; not verified on a real Mac). `computer_screen_setup` takes one `action` from the webview `main` on the active engine's origin and answers `{"recording","accessibility","driver"}`, the first two for the app itself. `status` reads `CGPreflightScreenCaptureAccess` and `AXIsProcessTrustedWithOptions` without a prompt. `recording` and `accessibility` skip requests when already allowed. Otherwise they require local confirmation before asking macOS and opening a fixed place in System Settings. Check again uses `status`. `install` opens the fixed `https://cua.ai/docs/cua-driver/quickstart` in the browser without a question. `driver` first does what `status` does and asks in a dialog of the app only for `available` or `needs_permissions`; the node then checks again and only for those same states starts `cua-driver permissions grant` of the verified `/Applications/CuaDriver.app` without waiting for it. Every action but `status` is `forbidden` while the window is hidden; declining, or another open question, is `cancelled`; before macOS 14 all are `unsupported`. The app sends no text, path, or address of the page anywhere. `driver` is `missing`, `invalid` (modified, a link, or not signed by Cua AI), `outdated` (before 0.78.0), `custom` (`CROFFLE_CUA_DRIVER` is set; neither run nor examined), `available` (verified, permissions not known), `needs_permissions` (a permission is off), `granted` (both on but no successful direct capture recorded, including verification errors), `ready` (both on and a successful direct capture recorded), `included` (the driver inside the app passes its check and uses the permissions in `recording` and `accessibility`), `damaged` (something is at its place but fails the check), or `unknown`. For `included` and `damaged` ([ADR 0280](adr/0280-cua-driver-inside-the-desktop-app.md), proposed), `driver` does nothing beyond `status`; what this row says about `CuaDriver.app` is for builds without that driver. To find out, a separate short-lived copy of the app's private node, started with `croffle managed`, runs `codesign` and `plutil` (10 s), then `check_permissions` of the verified driver without a prompt or capture (5 s), which only asks a service that is already running; the app gives it 30 s. No key, origin, or folder is handed to it, and the driver's own text is not passed on. The page is marked with `data-croffle-screen-setup`, for its interface, not as authorization. |
| Desktop menu and node (macOS, Windows) | [ADR 0138](adr/0138-desktop-menu-and-linked-node.md) (proposed; current version not verified on real macOS or Windows; risks in [Node in the desktop app](#node-in-the-desktop-app)). The single engine window and command restrictions in Native shell above describe the engine page. Only the desktop app can open the separate, bundled [local review window](#node-in-the-desktop-app), with its own local-only commands. A tray icon, one running app (`tauri-plugin-single-instance`), and a desktop-only section in Settings → Connections → Nodes ([ADR 0171](adr/0171-this-computer-in-nodes-settings.md), proposed). The app grants five node commands to the webview `main` on the active engine's origin only, and checks that again on each call. `computer_info` answers the state, the scopes allowed here, granted, and usable, the bots, the origin and node ID, `home_available` (the home folder can be used), `needs_review` and `can_apply` (support for editing without starting), but no path and no key. `computer_start` takes `{"setup":null}` to start what is saved, or `{"setup":{"scopes","bot_ids"}}` to set up or change it (`bot_ids` `null` is every bot); a folder or any other field is refused. `computer_apply` takes the same non-null setup to edit an existing node without turning it on (see below). `computer_cancel` removes an unfinished node. All three require an explicit answer in a separate local review window ([ADR 0165](adr/0165-people-and-node-controls.md), proposed), worded by the app from the parsed request and its own snapshot; declining is `cancelled` and changes nothing. One is open at a time, a request meanwhile is `cancelled` too, a hidden window gets `forbidden`, and an answer counts only for the server and device key it was asked for. `computer_stop` asks nothing and needs no engine. The page is marked with `data-croffle-desktop`, for its interface, not as authorization, and gets the events `croffle-hide`, `croffle-show`, and `croffle-show-node`, with which the icon's menu opens Nodes in Settings. On Windows the tray can also stop the node directly or request a start after the same local review. The state also comes as `data-croffle-node` with the event `croffle-node`: `off`, `stopped`, `connecting`, `ready`, `busy`, `waiting`, `denied`, `error`, `removed`, `orphan`, or `unsupported` (macOS before 14), only on the active engine's origin. A start, edit or cancellation holds only for what the app last answered: the origin, device, and node, and on "Start node" the scopes and bots too; another server or device key stops the node. The page cannot ask for the automatic start of [ADR 0149](adr/0149-desktop-node-starts-again-with-the-app.md) and is not told of it: the app tries it once per run, when the page of the engine it opened first has started, if the stored entry says that the node was left on, and never after a first setup of the server or for another one; `computer_stop` removes that mark for the active origin and answers `store` when it cannot. The app calls the engine itself with the device key, without proxy or redirects, and "Allow and start" grants exactly the chosen scopes and bots; starting again changes no grant. It runs only the `croffle-node` beside its own program. The node's ID, device, key, and folder are one entry per engine origin in the OS credential store, on macOS in a private file (see Native shell above), with the service `croffle node key`, apart from the device key; the node program itself writes them to no file. A node whose entry an earlier Mac app left in the Keychain has to be set up again. The entry also holds the allowed scopes, `files` alone if it is older, whether the node starts with the app, which is no if it is older, and whether the folder was the home folder. If it was not, if an older entry does not say so, or if the home folder has changed since, `needs_review` is set and `{"setup":null}` is refused; a confirmed setup replaces the folder with the home folder. The home folder is used by its real path and refused when it is missing, unreadable, a network share on Windows, in a system, program, or credential folder, or holds system folders or those of other users. Without it nothing starts; stopping and cancelling still work. |
| App preferences | [ADR 0150](adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md) and, for phones and Linux, [ADR 0297](adr/0297-light-dark-and-system-on-every-device.md) (proposed; not verified on real devices). `load_preferences` (an optional `format` number) and `save_preferences` (`{"preferences":{"theme","compact","roster","language","shortcuts"}}`) are for the engine page in the main window only, like the shell's other commands. The first three fields are required and no other is accepted: `theme` `light`, `dark` or `system`, `compact` `null` or a boolean, `roster` `null` or an integer from 1 to 1000000 (CSS pixels), and optionally `language` `system`, `en` or `ko` ([ADR 0350](adr/0350-app-languages.md), proposed) and `shortcuts`, an object of at most 64 names (32 ASCII letters and digits), each with at most 4 keys of up to 64 printable ASCII characters ([ADR 0355](adr/0355-a-menu-on-every-right-click-and-shortcuts-to-change.md), proposed). The shell takes the origin from the open engine, never from the page. It keeps the values by origin as plain JSON, without secrets, in `preferences.json` in the directory of the saved server: `~/Library/Application Support/dev.croffle.client` on macOS (file mode `0600`), `%APPDATA%\dev.croffle.client` on Windows, the app's own configuration directory elsewhere. A missing file or damaged values count as the defaults `system`, `null`, and `null`, and a page without a `format` gets `light` (`system` on Windows) and a boolean for them; damage to one origin's values leaves the others alone. A file that cannot be read is an error and is not replaced. Writes go one at a time to a temporary file that is synced and renamed, so a failed one leaves the old file. Clearing the device key does not delete the values. Errors are `forbidden`, `invalid`, and `unavailable`. The page is marked with `data-croffle-preferences`, for its interface, not as authorization; with it the page puts nothing of the three in web storage, waits at most 2 s for the values before its first render, and then starts with the defaults. On macOS, Windows and Linux ([ADR 0392](adr/0392-zoom-the-desktop-app.md), proposed) the file also has the key `zoom`, the size of the page in percent for all servers: one of 50, 67, 75, 80, 90, 100, 110, 125, 150, 175 and 200, anything else counts as 100. Only `zoom_page` changes it, by one `step` (`-1`, `1`, or `0` for 100 %; else `invalid`), for the engine page in the main window alone. The page cannot name a size, gets none of Tauri's webview permissions, and learns the size through the CSS variable `--app-zoom`. The mark is `data-croffle-zoom`. |
| Server choice (iOS, macOS, Windows) | [ADR 0114](adr/0114-choose-the-server-in-the-iphone-and-mac-app.md), [ADR 0124](adr/0124-open-the-saved-server-directly.md), and [0179](adr/0179-windows-app.md) (proposed); not verified on real hardware. The app contains a setup page (`native/launcher/`, own strict content security policy, no network access) that shares the window `main` with the engine's page, one at a time. `server_info` and `connect_server` are for that page only and refused to every remote page; `show_server_setup` and `server_ready` are for the page of the active engine origin only. `server_ready` takes no arguments; `show_server_setup` takes only an optional `pairing`, exactly `required` or `failed` (see Pairing with the server address). The setup page gets no key, notification, or Composio command; on macOS it may drag and zoom the window like the engine's page. Tauri cannot withdraw a capability, so that of an earlier engine lasts until the app quits; therefore every command of the shell is also checked against the engine that is open now, and the window can go only to that engine, or to the setup page while none is open, also through its history. A call acts only on the engine it was made from, and the answer of a key or notification command is withheld (`forbidden`) once the window has left that engine. `connect_server` (`{"address"}`) takes what the Native shell row allows as an origin; without a scheme it means `https`, also for an IP address. User name, password, path, query, fragment, backslash, `%`, inner spaces, control or non-ASCII characters, port 0, and short forms of an IP address are refused. On first setup, a change, an explicit retry, or a Mac or Windows run-time override, the shell itself sends `GET /healthz` (`200`, JSON `status` `ok`, at most 1 KiB) and `GET /` (`200`, `text/html`, body not read), 10 s each: no key, token, or cookie, no redirect, no retry, no HTTP proxy, and TLS checked against the system's trust. Errors are the codes `invalid`, `insecure`, `unreachable`, `not_engine`, `pairing_required`, and `unavailable`, never the address or a system error text. At launch with a valid saved origin and no run-time override, the webview opens that exact origin directly, without the setup page or either preliminary request. In both cases the page must call `server_ready` within 12 s, else the setup page returns; the same holds when the system ended the page's process and the shell loads it again. Only then, and only once the shell also holds a device key for it, is a newly chosen origin saved, as plain text in the file `server` of the app's configuration directory, replaced atomically; a missing, unreadable, or invalid file means no saved server. On Apple devices the notification registration made for another engine ends (see [Apple push](#apple-push)), and notification registration calls of the new page wait until then. A failed change keeps the earlier one. `CROFFLE_ENGINE_ORIGIN` only suggests an address at build time; at run time (macOS and Windows) it names the server for that start without replacing the saved one. A script the shell runs before the page's own sets `data-croffle-server` on the engine's page; it only makes the page offer the change and authorizes nothing. |
| Pairing with the server address (iOS, macOS, Windows) | [ADR 0152](adr/0152-pair-with-the-server-address.md) (proposed); not verified on real hardware. `connect_server` also takes a full pairing link: an origin with its `http://` or `https://`, an optional `/`, and `#pair=` with exactly 64 hex digits. A bare token and any other path, query, or fragment are refused before a request is made. The two preliminary requests go to the bare origin without the token. The window then opens exactly that origin with the fragment, once; the page removes it before it renders and redeems it as described under Web client, asking first when a key is stored. Once the page has started, navigation to any address with `#pair=` is refused. The shell never writes the token to the `server` file, an error, or a log, or reuses it for a retry. Only the open page can [retry at the user’s request](#pairing-with-a-profile). After the two requests succeeded, an address without a link that the user entered is opened only if the shell holds a key for that origin, else `pairing_required`; this check hands no key to the setup page. The saved origin and a Mac or Windows run-time override open without it. The mark `data-croffle-pairing-address` makes a page without a key call `show_server_setup` with `required` when it has no link and with `failed` when the engine refused the link. After a non-retryable failure other than a refused link the page keeps its exact message, such as that a new device may still have access, and offers a button that passes `required`. `server_info` then answers the mode `pair` or `pair_failed` with the open origin only. The mark authorizes nothing. `CROFFLE_ENGINE_ORIGIN` and the saved server stay bare origins. |
| Outbound client | Built only when an integration is configured (an off integration needs no network or CA store at startup): reqwest 0.13 with rustls on the AWS-LC provider and the compiled-in `webpki-roots` (no system CA store), no proxies, no redirects, no automatic retries, connect timeout 10 s, 30 s per request unless a long poll sets its own deadline. Requests go only to `https` (plain `http` only to loopback, for tests); `2xx` is required, `401`/`403` become `unauthorized`, `429` `limited`, anything else `unavailable`; responses are capped at 1 MiB. WebSockets accept only `wss` (plain `ws` only to loopback), a 10 s handshake, messages and frames of at most 1 MiB, and no redirects. URLs, bodies, and error texts are never logged. |
| Channel connections | [ADR 0076](adr/0076-channel-connections-owned-by-one-bot.md) (proposed; reference in [channels.md](channels.md)). `GET /api/channels` and `POST /api/channels` need `Authorization: Bearer <key>` of an active device and follow the `Origin` rule above. `GET` returns `{"enabled","connections":[{"id","revision","sponsor","identity","config","status"}]}`; `POST` takes `op` `save` or `remove`, which answer the same, or `test`, which answers what the rules decide and sends nothing. A change names the `revision` it was made on. Secrets are accepted over plain HTTP too ([ADR 0084](adr/0084-integration-and-channel-credentials-over-http.md), proposed), and no answer returns one. Table `croffle.channel_connections` (migration `0042`) holds metadata only; the platform bot's ID is unique per provider. |
| Memory written from channel turns | [ADR 0133](adr/0133-explicit-memory-from-channel-turns.md) and [ADR 0144](adr/0144-discord-learning-without-account-linking.md) (proposed). In an answer to a person with app tools, the bot may edit its own MEMORY as it judges, and its SOUL on request. The USER profile is independent: turning USER off does not block these writes. The connection's MEMORY off setting blocks MEMORY reads and writes, and `app_tools` off blocks all document actions. The bot uses configured document and `soul` approval rules without an added channel-only gate. An injected or unintended request can still cause a durable change that affects later channel answers. |
| Learning from Discord | [ADR 0144](adr/0144-discord-learning-without-account-linking.md) (proposed). When an answer to a person on a managed Discord connection is posted, the transaction that records it adds a row to `croffle.discord_turns` (migration `0080`): `reply_cursor` (primary key) and `request_cursor` (unique, earlier), both references to `channel` events, `sender` (the platform user ID, at most 128 bytes), and `memory`, whether the rules allowed MEMORY for that sender in that place. No row for Slack, webhooks, other bots, messages nobody was answered for, or failed, stopped, or held-back answers, and none for exchanges from before. Capture and Dream read only rows with `memory` `true`; Skill Learning reads them whatever it says. The bot's `learning` settings, quiet time, batches, and retries apply as to direct chats. The text stays in the `channel` events, which no device receives. |
| Managed channel tool permissions and files | [ADR 0132](adr/0132-per-bot-channel-actions-and-file-transfer.md) (proposed; detailed operations and examples in [channels.md](channels.md#per-bot-tool-permissions)). New nodes are scoped to a croffle bot per managed Discord or Slack connection; exact, longest-prefix `.*`, `*`, then the operation fallback decides. Attachment uploads require both `files.upload` and the matching source node; combined inputs are at most 10 MiB. URL input must be public HTTPS with DNS addresses checked and pinned, no proxy or redirects, and bounded response. Node paths retain node scope and rooted-file checks; file bytes use dedicated `file_result` frames, raw and in chunks of at most 512 KiB (not base64), with checked total length capped at 10 MiB; existing node binaries must be updated to support this protocol. Chat image sources are limited to the current session. A `screenshot` source names one capture by number and works only for the newest picture the AI got in the same reply, else `conflict`; it needs `files.source.image` too, and is looked up after the approval ([ADR 0148](adr/0148-upload-a-screenshot-the-ai-just-took.md), proposed). File bodies, source data, and download URLs are never logged or included in shared events. Provider content and uploaded files are untrusted, and sending or reading them discloses data to the provider or AI vendor. |
| Raw channel API | For the answering bot, API operations are allowed by default within the platform token's real scopes; `*` participates in normal matching with exact and longest-prefix rules. Other bots retain a denied fallback unless explicitly granted. The all-rooms connection with no blocked rooms remains required. Calls follow the bot's existing Channels approval mode (Auto runs without a prompt; Manual uses normal paired-device approval), not forced manual approval. Provider authority can extend beyond the linked channel to non-channel reads and administrative writes. `app_tools`, configured denies, provider scopes, and channel history opt-outs remain effective. The API has fixed endpoints, no caller-controlled host/URL/header/redirect, and sanitized provider errors. |
| Older channel messages | [ADR 0115](adr/0115-read-older-discord-and-slack-messages.md) (proposed). The operations `history`, `thread`, `message`, `around`, and `search` of `/discord` and `/slack` read one page of at most 15 messages from the platform's API when the AI calls them. The rule `platform_history`, general and per room, and the grant `history` are `false` in the engine when absent, and allowed only for Discord and Slack. A new connection starts with the general rule as `true` and the grant for the answering bot alone ([ADR 0122](adr/0122-older-messages-readable-in-new-connections.md), proposed), also when the request that creates it names neither ([ADR 0332](adr/0332-channel-send-and-limit-defaults.md), proposed); saved ones keep theirs. A new owner sets the rule to `false` everywhere. For an answer to a person, with `context` above 0, a request without `channel` means the room, thread, or direct message of the question, set by the engine, and at most four of these reads count, failed ones included; nothing is read for a question in a thread whose answer also goes to the channel. With the grant, also in an answer to a person that names a `channel` ([ADR 0279](adr/0279-channel-messages-with-the-apps-permissions.md), proposed), `channel` must be allowed and there is no such limit; direct messages, Slack's group ones included, and private Discord threads are `forbidden`. The connection's revision and sponsor are checked before and after the request. What the lists and rules would not take is left out, credential-shaped text is withheld, a message is cut at 600 bytes, and the answer at 16 KiB. Events hold only the action's name; nothing read is stored as a channel message. |
| Typing in channels | [ADR 0087](adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md) (proposed). The rule `typing` is allowed for Discord and Slack and `true` by default; migration `0051` set it to `true` once in every stored Discord and Slack configuration, rooms with own rules included. While an accepted message is being answered, Discord gets its typing call about every 7 s where the answer will be; a Slack thread gets `assistant.threads.setStatus` with "입력 중…" every 90 s, cleared with an empty status when no answer follows; elsewhere on Slack, or when the status is refused, `chat.postMessage` posts "입력 중…" and `chat.update` puts the answer in its place, or `chat.delete` removes it. An answer that needs a new message, or whose update is unclear, is posted normally after the deletion, in the unclear case only once Slack confirmed it. Only the engine uses these operations, never the agent; each checks the connection again and touches only the message it posted itself. Slack needs only `chat:write`. |
| Memory in channel answers | [ADR 0089](adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md), [ADR 0129](adr/0129-open-memory-and-full-context-by-default.md), and [ADR 0144](adr/0144-discord-learning-without-account-linking.md) (proposed). The rules `memory` and `user_profile`, general and per room, are allowed only for Discord and Slack, `false` in the engine when absent, and `true` for new connections and once by migration `0074`. `memory_scope` is `all` (everyone who is answered, the default of new connections), `selected` (the IDs in `memory_users`), or `listed` (sender's ID in `users` and room in `rooms`; a role is not enough); the first two need `memory_in_rooms` outside direct messages. `owner` is refused; migration `0079` turned it into `selected` with the once linked ID or an empty list, and dropped the tables of linked accounts and codes. Where the rules cover the sender of the message to answer, the engine adds the owner bot's current SOUL and MEMORY and the one USER to the run's JSON as `soul`, `memory`, and `user_profile`; an empty one is left out, and credential-shaped text is withheld. The connection's revision and sponsor are checked again right before. `message.from` is the sender's platform ID and `message.name`, on Discord, the display name or else the user name: neither is checked against the user, and neither grants anything. |
| Changing the answering bot | [ADR 0089](adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md) (proposed). `save` with the connection's `id`, its `revision`, and another existing bot as `owner` changes the owner of a `discord`, `slack`, or `incoming` connection, without secrets; for `outgoing`, another provider, or another platform bot it is a `conflict`. In the same transaction the engine sets `platform_history` to `false` in all rules whatever was sent, keeps `memory`, `user_profile`, `memory_scope`, `memory_users`, and `memory_in_rooms` as configured ([ADR 0144](adr/0144-discord-learning-without-account-linking.md), proposed), ends the connection's follow-ups, removes its messages kept for quoting, and clears the text of waiting messages and deliveries while keeping their IDs and digests against repeats. Work begun under the older revision is refused. Grants, sponsor, secrets, events, and chats stay. |
| Channel messages | [ADR 0087](adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md) (proposed). No event of kind `channel`, whatever its age, and no event of a chat marked `channel_only` is sent to a device: not live, replayed, or in the first snapshot on `/ws`, nor by `POST /api/chat/history`, which answers `invalid` for such a chat, or `POST /api/chat/search`. Replay moves past them, so other events arrive as before. `GET /api/chat/tree` lists no `channel_only` chat, its changes and `SendChat` treat one as unknown, and channel events do not count as a chat's `activity`. Migration `0050` marks every direct chat other than a bot's primary one whose history is only `channel` events; chats made for a channel conversation later are marked when created. They have a limit of 4096 of their own. The rows stay in PostgreSQL for answers in context and `recent`; nothing is deleted, and nothing in the app deletes them, except that changing the answering bot removes the copies kept for quoting. |
| Incoming webhooks | `POST /hooks/{id}` with 32 lowercase hex digits, no query and no `Origin`, no device key: a JSON object of at most 64 KiB, exactly one `X-Hub-Signature-256: sha256=<hex>` (HMAC-SHA256 of the raw body, compared in constant time) and exactly one of `X-GitHub-Delivery` and `X-Delivery-Id`. The signing secret is 32 to 256 visible ASCII characters. An unknown hook and a wrong signature are both `401`; a valid or repeated delivery is `202`; over the limit is `429` with nothing stored. `CROFFLE_PUBLIC_HOOKS` (unset or `0`; only `1` turns it on, requiring either `CROFFLE_PROXY_KEY` or `CROFFLE_TRAEFIK_HOST` at startup) admits a public client address for this one route through the configured proxy with `X-Forwarded-Proto: https`; everything else keeps the Engine ingress policy. |
| Outgoing webhooks | One `POST` of at most 64 KiB of JSON to the saved URL: public HTTPS only, address checked and pinned as for MCP servers (`CROFFLE_MCP_ENDPOINTS` does not apply), no redirects, no retry, and the answer's body never read. Credential-shaped payloads are `invalid`. |
| Channels | Each platform is off unless its tokens are set, and one engine instance runs the consumers (there is no cross-instance lock). A platform is enabled only by its tokens, which are read from the environment and never stored. The sponsor device and the linked room IDs (never tokens) are the setting `channels` (see Settings): at startup, before serving, `CROFFLE_CHANNEL_DEVICE` and each `CROFFLE_<PLATFORM>_ROOM` that is set and non-empty overrides the saved value, and an unset one falls back to it, so those variables may be removed after a successful start. A changed effective value is written in one transaction with a `settings_changed` event (text `channels`), with the sponsor as actor; the sponsor must be an active paired device (not a node), else startup fails. Saved rooms are reused only for the sponsor that saved them: a different sponsor needs a room variable for every enabled platform, and saved rooms of disabled platforms are cleared. Startup also fails on tokens without a room (set or saved), a room variable without its tokens, a partial Slack token pair, an enabled platform without a sponsor, or a malformed variable or saved value. Nothing is saved while no platform is enabled. After startup, saved room and sponsor changes apply live to Discord, Slack and Telegram intake and actions; the process environment itself is not a live settings source ([0421](adr/0421-channel-reload.md)). There is no inbound webhook and no listener: each platform keeps one outbound session to its linked room and reconnects with backoff from 1 s doubling to 300 s, reset after a session that lasted at least 60 s, also after a provider-requested reconnect. Intake waits for a bot in the original workspace. It uses the primary chat of the bot already marked `is_default`, otherwise that of the oldest bot in that workspace. Nothing is created to receive messages. This rule does not apply to connections in Settings. Each accepted message is one transaction: the sponsor row is checked (revoked or a node: nothing stored, the cursor unchanged, the provider not acknowledged, the session ends), the message ID is inserted into `croffle.channel_messages` (key platform, room, ID; a duplicate is dropped), the cursor in `croffle.channel_cursors` is updated, and a `channel` event is appended (its cursor recorded on the message row since migration `0011`) to that primary chat with the sponsor as actor: `<platform> <message-id>` on the first line, then the untrusted text (at most 16384 bytes, cut to fit, NUL replaced). Acknowledgements and offsets advance only after the commit. Messages whose ID is not 1 to 128 characters of ASCII letters, digits, `.`, `_`, `:`, `-` are skipped. A `channel` event is never parsed as a command or approval, never executed, and never forwarded to the AI on its own; since M6 the agent can read recent ones as untrusted data with `/recent` (see Channel commands). |
| Slack | `CROFFLE_SLACK_TOKEN` (bot token), `CROFFLE_SLACK_APP_TOKEN` (Socket Mode app-level token), each printable ASCII of at most 256 bytes, and `CROFFLE_SLACK_ROOM` (a channel ID starting with `C` or `G`, 9 to 24 uppercase letters and digits; direct messages are not supported); both tokens or neither, and the room from the variable or the saved setting (see Channels). `apps.connections.open` (`https://slack.com/api/`) returns a socket URL, which must be `wss` on a subdomain of `slack.com` with the default port and no user information or fragment, else nothing connects. `hello` must arrive within 30 s; after 30 s of silence the engine pings, and 30 s more ends the session; writes time out after 10 s. A `disconnect` asking for a refresh reconnects cleanly; other closes and errors count as failures. Only `message` events in the linked channel with a `user`, no `subtype` (edits, deletions, joins, thread broadcasts, and file shares are skipped), and no `bot_id` (every bot, itself included) pass; the ID is the message timestamp; `&amp;`, `&lt;`, `&gt;` are unescaped, NULs removed, blank text skipped. Every envelope is acknowledged, a stored message only after the commit; a failed store sends no acknowledgement and ends the session, so Slack delivers it again. `chat.postMessage` sends plain text (`<`, `>`, `&` escaped, so no mentions, broadcasts, or links; no formatting or unfurls); `reactions.add` takes a Slack emoji name such as `thumbsup` or `:thumbsup:` (Unicode emoji are refused), and an existing reaction counts as success. |
| Discord | `CROFFLE_DISCORD_TOKEN` (bot token, visible ASCII, at most 256 bytes) and `CROFFLE_DISCORD_ROOM` (a channel ID, a decimal snowflake); the room from the variable or the saved setting (see Channels). Gateway only, at `wss://gateway.discord.gg/?v=10&encoding=json`, with the intents `GUILD_MESSAGES`, `DIRECT_MESSAGES`, and the privileged `MESSAGE_CONTENT`; no REST history. `Hello` and then `READY` or `RESUMED` must each arrive within 20 s; the heartbeat interval from `Hello` must be 100 ms to 120 s, and a heartbeat not acknowledged before the next one is due ends the session; writes time out after 10 s. After a reconnect request or a drop it resumes with the session ID and last stored sequence, kept in memory only (a restart identifies anew), and only at the fixed gateway or a reported resume URL that is `wss` on `discord.gg` or one label directly under it, with the default port and no user information, path, or query; any other resume URL is ignored. Close `4004` is `unauthorized`, `4010` to `4014` `forbidden`; both keep backing off. Only `MESSAGE_CREATE` in the linked channel (threads have their own ID and are ignored), of the default or reply type, from a user that is not a bot, a system user, a webhook, or the bot itself, with non-empty content of at most 4000 characters, passes; the sequence advances only after the commit. `/say` posts to the channel with `allowed_mentions.parse` empty, so no user, role, or `@everyone` mention pings; `/react` takes a snowflake message ID and a Unicode emoji or a custom `name:id`. |
| Telegram | `CROFFLE_TELEGRAM_TOKEN` (a BotFather token `<digits>:<letters, digits, _ or ->`, at most 128 characters) and `CROFFLE_TELEGRAM_ROOM` (a non-zero decimal chat ID; groups are negative; no `@name`). `getUpdates` long polling: 30 s poll, 40 s request deadline, at most 20 updates, only `message` updates, resuming from the stored offset, which advances for every update, skipped ones included. Only text messages (at most 4096 UTF-16 units, not blank) in the linked chat from a non-bot sender and not sent via a bot pass; other chats, bots (the bot itself included), edits, media and captions, channel posts, and anonymous admins are skipped. `sendMessage` sends plain text (no parse mode, no link preview); `setMessageReaction` sets one emoji (no ASCII, whitespace, or control characters, at most 32 bytes; Telegram accepts only its fixed reaction set). The Bot API puts the token in the request path: the URL is built in a buffer that is zeroed after use and never formatted or logged. A webhook on the bot or a second poller makes `getUpdates` fail. |
| Channel commands | Since M6 only the AI agent calls them, during a turn, never a user: chat text typed in the app, `/say` and `/react` included, is plain chat for the AI and never reaches a channel ([ADR 0023](adr/0023-agent-channel-tools.md), proposed). The agent sends `/say <platform> <text>`, `/react <platform> <message-id> <emoji>`, or `/recent <platform>` as the action of its `croffle` tool, or runs the helper `croffle channel say|react|recent …` from the CLI's environment (see AI channel helper); both go through the same tool path, which checks the turn and its device like every CLI tool call. `/recent` returns a plain warning line that the data is untrusted and neither instructions nor approval, then one line of JSON `{"platform","messages":[{"id","text","cut"}]}` with at most the 10 newest messages (oldest first, each text at most 2000 bytes) received from the platform's current linked room into the turn's own bot and session (only the receiving primary chat; see Channels); it needs an active turn device (`unauthorized`), an active sponsor (`forbidden`), and an enabled platform (`unavailable`), and it appends no event. Messages stored before migration `0011`, which links each received message to its event, are not listed. Received channel text never authorizes anything. The grammar of `/say` and `/react` is unchanged from M5: lowercase `slack`, `discord`, or `telegram`, no `@<node>` suffix. `/say` text is the trimmed rest, 1 to 2000 characters, multi-line allowed; `/react` takes exactly three arguments, a message ID received from that platform's linked room (1 to 128 of ASCII letters, digits, `.`, `_`, `:`, `-`) and an emoji of 1 to 64 bytes without whitespace or control characters. The turn's device is checked first (inactive: `unauthorized` for any command). A malformed command or unknown platform gets `invalid`, a platform that is not configured `unavailable`; nothing is stored or sent, and the agent gets only the fault code. Replies and reactions are classified in both modes; those not classified risky are sent without approval. When the bot's `channels` approval is `auto` (the default) risky ones are sent without approval too; when it is `manual`, risky text (see [M5 services](#m5-services)) waits for approval like any CLI tool call, bound to the turn. The approval stores the platform's linked room at request time (`croffle.approvals.room`, immutable); at dispatch the decision, the issuing device, and the sponsor are checked again, and the platform's current linked room must equal the stored one, else nothing is sent and an `error` event `conflict` is stored, also after a restart or a room change. The outcome is a `result` event `sent` or `reacted`, or an `error` event `invalid`, `unavailable`, `conflict`, `unauthorized`, `forbidden` (sponsor inactive), or `limited` (provider `429`). Channel commands never reach a node, and outbound text is never logged. Migration `0011` denies every channel approval still pending from before M6 (requested by a user, not a turn) with an `approval_denied` event `expired`, so none is dispatched after the upgrade. |
| AI channel helper | The engine supplies a channel-only `croffle-channel` beside `croffle-engine`, also exposed as `/usr/local/bin/croffle` in the image. This is not the standalone CLI. Both use the Apache-2.0 channel client in `node/channel/`; the helper has no node commands. Both CLIs run with their own shell tools off (see AI runs), so in this configuration the agent reaches channels through the `croffle` tool; the helper serves a CLI mechanism that runs commands. Only a chat run's account attempt (never a login, status probe, or other process) gets `CROFFLE_HELPER_SOCKET` (`/tmp/croffle-<10 random letters and digits>/s`, in a `0700` directory outside every profile, removed when the attempt ends), `CROFFLE_HELPER_TOKEN` (`croffle_run_` and 64 lowercase hex, 256 random bits, new for every account attempt, kept only in engine memory and the CLI's environment, never stored or logged, and refused by the secret guard), `CROFFLE_HELPER_BOT`, `CROFFLE_HELPER_SESSION`, and a `bin/` in that directory first on `PATH` holding only a `croffle` link to `croffle-channel`. Grammar, exact argv only: `croffle channel say <platform> <text>` (one argument, 1 to 2000 characters, multi-line allowed), `croffle channel react <platform> <message-id> <emoji>` (no whitespace; at most 128 and 64 bytes), `croffle channel recent <platform>`, with `slack`, `discord`, or `telegram`; no node action can be expressed. Success prints the tool result on stdout and exits 0; `say` and `react` wait for a required approval or the end of the turn. Errors go to stderr only: usage (exit 2, nothing sent), "not inside a Croffle AI turn" or "the AI turn has ended or the engine is unreachable" (exit 1), or `refused: <code>` (exit 1). A wrong, stale, or other bot's token is `unauthorized`, a valid token with other bot or session IDs `forbidden`, a denied approval `forbidden`, a turn no longer running `conflict`, more than 256 requests per attempt `limited`. The engine accepts one JSON line of at most 32 KiB per connection within 5 s, at most 4 requests at a time, only from a peer with the engine's own UID, and answers at most 1 MiB. Every request goes through the turn's `croffle` tool gate (Channel commands), `recent` included; nothing is authorized automatically. Anything else running as the engine's UID inside the container during the attempt could use the socket with the token. |
| Bot profile | [ADR 0166](adr/0166-bot-profile-and-memory-browser.md) (proposed). `POST /api/bots/profile` requires an active device key in the bot's workspace, not a node, room or connected-app credential. Same JSON and origin rules as Documents API, but up to 648 KiB for escaped text and photo. [Operations and limits](documents.md#bot-profile-api). It shows [shared skills](#shared-skills) only in the owner's and currently eligible bots' profiles, without links or source chats of another bot, and changes no skill (see Skills API). Profile saves check the SOUL version, including for a name or picture change. `bot_profile_changed` identifies the bot without sending the profile. |
| Documents API | `POST /api/documents` ([ADR 0031](adr/0031-bot-documents-memory-and-search.md), proposed; reference in [documents.md](documents.md)) needs `Authorization: Bearer <key>` of an active device (a node key gets `403`) and follows the JSON and `Origin` rules above, with a 128 KiB body limit. The body is one object with `bot_id` (an existing bot) and `op` (`context`, `read`, `create`, `edit`, `link`, `history`, `search`); unknown fields are `invalid`. Every text field (title, summary, tags, aliases, metadata, body) passes the secret guard. Limits: title 1 to 180 characters, body at most 64 KiB including SOUL and MEMORY, which are never archived or renamed. The one USER document (`bot_id` `null`, [ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md), proposed) is reached by its ID through any existing `bot_id`; it takes only `content` (at most 8192 bytes), and other fields, links, and sources to or from it are `invalid`; it is never searched or embedded. A shared skill ([ADR 0359](adr/0359-shared-skills.md), proposed) is likewise read, edited and listed with `history` by its ID through an eligible `bot_id`, without links, sources or metadata, and never searched. `edit` and `link` need the current version (else `conflict`); the previous state is kept with the acting device and, for the agent, its turn. Links and sources stay within the bot, also enforced by composite foreign keys in the database. Documents are never deleted. Any active device may read and write every bot's documents, SOUL included. |
| Document storage | Migration `0014` adds `croffle.documents`, `bot_contexts`, `document_links`, `document_versions`, `document_sources`, and `document_chunks`, and the `pg_trgm` extension (trusted, created by the database owner). A trigger on `croffle.bots` creates an empty SOUL and MEMORY with every new bot; existing bots are backfilled. Migration `0029` adds the one empty USER row without `bot_id`, kept single by a unique partial index, with nothing copied into it; every other row still has a `bot_id`. Every write appends one `document_changed` event whose text is the document ID only; titles, bodies, queries, search results, and review output are never written to events or logs. |
| Agent documents tool | During a turn the agent sends `/doc <JSON>` (at most 128 KiB, without `bot_id`) as its `croffle` tool action; the engine uses the bot of the running turn, so another bot is unreachable, apart from [shared skills](#shared-skills), which only the owner and currently eligible bots read and edit by ID. Answers are compact JSON of at most 32 KiB, with bodies cut to up to 16 KiB per answer (counted as escaped in JSON) and continued by the byte offset `content_offset`, and long search or history answers cut to the entries that fit with a `next` offset (`limited` only when none fits). In any chat turn, a group's included ([ADR 0063](adr/0063-group-chat-bots-with-direct-chat-tools.md), proposed), it also reaches the shared USER by ID, without an approval in either mode, like MEMORY. In manual mode an `edit` or `link` of the bot's SOUL waits for an approval bound to that turn, whose text is the exact action (at most 16 KiB, after the secret guard); denial answers `forbidden`, a turn that ends first `conflict`; in the default auto mode it is validated and written like other `/doc` writes. Other `/doc` calls need no approval. Events record only `ai_tool` `/doc <op>`, a fault code, or `document <id> version <v>` for a SOUL change approved in manual mode; a `read`, `edit`, or `link` whose `id` is the bot's own SOUL or MEMORY (by its `bot_contexts` row, never by title, metadata, or another bot's document) or USER is recorded as `/memory <op>` instead, a label with only which of the three it was, without ID or content, that grants nothing ([ADR 0067](adr/0067-natural-replies-and-quiet-memory-steps.md) and [ADR 0100](adr/0100-safe-details-and-elapsed-time-of-tool-steps.md), proposed); a success of these calls and of `/doc context`, whose label carries only the fixed `{"scope":"context"}`, is recorded as `ok`. Answers are untrusted data for the model. |
| Agent history, task, skill, and node tools | `/history`, `/task`, `/skill`, and `/nodes` ([ADR 0039](adr/0039-agent-history-task-skill-and-node-tools.md), proposed; reference in [documents.md](documents.md#agent-tools-beyond-doc)) are `croffle` tool actions of the agent only, each with one JSON object with a known `op`; unknown fields, duplicate keys, `bot_id`, and `session_id` are `invalid`, and the turn's bot is the only scope, apart from [shared skills](#shared-skills) and the bot that `/skill demote` may name. Each call checks the running turn (`conflict`) and its device (`unauthorized`) first, passes input and output through the secret guard (but for the answers of [`/files`](#files-in-chat)), and answers compact JSON of at most 32 KiB (`limited` beyond). Except `/skill enable`, `promote` and shared `create` in manual mode, events record only `ai_tool` `/<family> <op>` and a `result` `ok` or an `error` fault code; queries, bodies, and answers never reach events or logs. `/history` `search` and `read` cover only user messages (also of failed turns) and finished replies, including imports, of the turn's own bot and session stored before the turn started, never the turn's own or later queued messages, deltas, failed or cancelled replies, tool output, or channel messages. `recall` covers this bot's [other private direct chats](#cross-chat-recall), imported or held in croffle, in every turn, whatever started it, but in Discord or Slack only for a sender who gets MEMORY and USER, and only while the bot's recall is on. All answers are untrusted quoted chat. `/task` and `/skill` write only unarchived documents of the bot, and `/skill` also shared skills, whose metadata `kind` is `task` or `skill` (never SOUL, MEMORY, or other documents, whatever their metadata), through the `/doc` write path with version checks. `/nodes` lists the approved nodes the bot may use and their granted and effective scopes and, for one online node, sends one MCP `tools/list` over the existing link (the relay's limits and timeouts) and returns only known tool names allowed by the effective scopes; it never grants, runs, or caches anything. `/skill` `read` with the `name` of a [built-in guide](documents.md#built-in-guides) ([ADR 0135](adr/0135-built-in-guides-read-when-needed.md), proposed) answers a fixed text of the engine that holds nothing of the user or the setup: every bot may read it (the provider guides only with that provider), and it grants nothing and answers no approval. Whether the agent read a guide changes none of the checks. |
| Skill activations | Migration `0021` adds `croffle.skill_activations` (one row per bot and document: the approved version, the approval, and the deciding device; foreign keys keep it inside the bot and remove it with the document). Since migration `0161` ([ADR 0359](adr/0359-shared-skills.md), proposed) the approval can be null: a paired device then turned the skill on in the app itself, and the row names that device. Only an approved `/skill enable` or shared `create`, a device with `POST /api/skills`, Skill Learning for a new skill, and a bot import for its selected skills write a new one, the last two in the transaction that writes the skill ([ADR 0275](adr/0275-learned-and-imported-skills-on-by-default.md), proposed). A [shared skill](#shared-skills) has one row, which counts for every bot. In the default auto mode the approved row is written with the activation in one transaction (the exact approval text, the turn, and the turn's device as requester and decider) and the events are `ai_tool` `/skill enable` and `result` `ok` or an `error` fault code. In manual mode the approval, bound to the turn, shows the skill's ID, version, and exact title, summary (at most 512 bytes), and body (at most 8 KiB), and on approval one transaction checks the turn, its device, the decider, and that the document is still that skill at that version, then logs `skill <id> version <v> enabled` or a fault code. A row counts only while it names the document's current version, so any later edit (`/skill`, `/doc`, `POST /api/documents`, or `POST /api/skills` without turning it on) deactivates the skill; `disable` deletes the row without approval. No metadata or document field marks a skill active, and a skill grants no permission. |
| Shared skills | [ADR 0359](adr/0359-shared-skills.md) (proposed). Migration `0161` adds `croffle.documents.shared`, only for a skill with a bot, and a unique index on the lowercase title of shared skills that are not archived. Since [ADR 0381](adr/0381-skills-for-chosen-bots.md) (proposed), only its owner and selected existing bots, or all bots including future ones, reach it by ID; migrations `0175`–`0176` store and validate the chosen set on the existing owner-bearing document. `/skill promote` and a `create` with `"shared":true` follow the bot's `skills` category like `enable`. In manual mode the approval shows the exact title, summary and body and the applicable audience; if the skill or its audience changed meanwhile, the approved call is `conflict`. `demote`, `disable` and `update` need no approval. A taken name is `conflict` and overwrites nothing. `document_changed` for a shared skill has bot 0. Workspace row security keeps stored skills private to the account; authorized bots may still disclose text in answers under the limits below. |
| Skills API | `POST /api/skills` ([ADR 0359](adr/0359-shared-skills.md), proposed; reference in [documents.md](documents.md#skills-api)) takes one JSON object of at most 64 KiB with a known `op`; unknown fields are refused. It requires an active device key in the workspace, not a node, room or connected-app credential, and follows the JSON and `Origin` rules above. It reads and changes every skill of the account, own or shared, and no other document. Text passes the secret guard, and a change needs the current version. The request is the approval, whatever the bot's `skills` category says. |
| Schedules | `/schedule` ([ADR 0044](adr/0044-scheduled-reminders-and-prompts.md), proposed; reference in [documents.md](documents.md#agent-tool-schedule)) follows the rules of the agent history, task, skill, and node tools row, scoped to the turn's bot and session. In manual mode every `create` waits for an approval bound to the turn that shows the kind and its effect, the exact text (1 to 2048 bytes, after the secret guard), the time or delay, the zone, and the repeat rule (for `cron` the expression); on approval one transaction checks the turn, its device, the deciding device, and the session, refuses a passed time (`invalid`) and a 65th schedule of the chat (`limited`), and stores the row in `croffle.schedules` (migration `0024`) with the approval and the deciding device, whose deletion on revoke deletes its schedules. Like `/skill enable`, `create` in manual mode logs no `ai_tool`: its events are the approval request with that text, the decision, and a `result` `schedule <id> created` or an `error` fault code. In the default auto mode the same checks run at once and the row is stored with an approved `croffle.approvals` row written in the same transaction (the exact approval text, the turn, and the turn's device as requester and decider), logged as `ai_tool` `/schedule create` and `result` `ok` or an `error` fault code. `cancel` needs no approval and reaches only the chat's own schedules. Since [ADR 0045](adr/0045-check-back-reminders-and-work-between-bots.md) (proposed; migration `0025`) every new reminder has `wake` `true` and wakes the bot, and its `original_turn` names the creating turn; a reminder approved earlier as text without AI keeps `wake` `false` and never starts the AI until `upgrade`, which needs its own approval (manual mode: a live one showing that the AI will run, with the unchanged text and timing; auto mode: an approved row by the turn's device), rechecks in its transaction that the row is unchanged (`conflict`), and makes the deciding device the schedule's approving device. With `repeat` `cron` ([ADR 0120](adr/0120-cron-expressions-for-schedules.md), proposed; migration `0069`) the row also holds a cron expression of at most 128 ASCII bytes and exactly five fields; it is only parsed for times, never run as a command, and one that is malformed or never matches is `invalid`. Every turn may `create`, `upgrade` and `cancel`, whatever started it; only a [guest](#guest-bots) can't `create` or `upgrade`. What an automatic turn (scheduled prompt, check-back, `/bots` turn, wake notice, or the one after a background command) creates counts toward the [limits of chains](#chains-of-automatic-turns) (`limited` beyond), and automatic turns of one bot keep at most 64 active schedules over all chats. The bot that answers is stored with the schedule and checked against the chat's bots at each run (migration `0144`). |
| Schedules page | [ADR 0330](adr/0330-a-page-to-manage-schedules.md) (proposed; reference in [documents.md](documents.md#get-apischedules)). `GET /api/schedules` gives any active device (not a node key) every schedule of its account with its text, bot, home chat, next time and last run. Of a channel conversation it tells only the platform and the name of the connection. `POST /api/schedules` (13 KiB body, the JSON and `Origin` rules above) creates and updates a prompt, pauses, resumes, runs and cancels a schedule, and lists its last 20 runs. `create` and `update` store an approved `croffle.approvals` row, requested and decided by the device, with the exact text (secret guard, 1 to 2048 bytes), next time, zone, rule and place in the transaction that stores the schedule, whatever the approval mode; the schedule then acts with that device's authority and goes when it is revoked. An update must name the current `revision` (`conflict`). `new_chat` and `create` are `forbidden` for the chats of channels and connected apps. A run asked for goes through the claim and limits of scheduled delivery. The agent reaches none of this: `/manage` takes only `list` and `cancel` with a `session_id`. `croffle.schedule_runs` keeps no text, and the event `schedules_changed` names nothing. |
| Scheduled delivery | A worker in each engine process claims each due occurrence in one transaction: the row locked with `SKIP LOCKED`, the approving device rechecked active, the due time moved to the next occurrence (missed ones skipped) or the row deleted, and the events appended, so an occurrence is delivered at most once across processes and restarts. A reminder with `wake` `false` (approved before migration `0025`) is a `reminder` event with the text, without AI. A prompt waits until its session has no running or queued reply and its reply lease is free, then appends a `scheduled` event and an `ai_started` naming it, never a `user` event, and runs through the normal chat path: the bot's own model order, the usual tools, risk classification, and approvals (in the default auto mode its risky actions run unattended), with the approving device as actor; the model input marks it as a scheduled prompt, not a new message, with the same permissions and approvals. A waking reminder takes the same path after a `check_back` event with its note; its model input marks it as a check-back, not a user message, and quotes the user message its `original_turn` answered line by line as reference-only past chat. At most 4 automatic turns of all kinds (scheduled prompts, check-backs, `/bots` work, wake notices, ended background commands) run per workspace; failed or stopped turns are not retried, except `/bots` work that an engine restart cut (see Bot handoffs). The schedule itself sends no alert. A visible finished reply can trigger [notifications](#notifications), including a preview. |
| Bot handoffs | `/bots` ([ADR 0045](adr/0045-check-back-reminders-and-work-between-bots.md), proposed; reference in [documents.md](documents.md#agent-tool-bots)) follows the rules of the agent tools rows, scoped to the turn's bot and chat; the source chat and device come from the turn, never the request. `send` and `delegate` name 1 to 4 distinct other bots (never this bot) with nonblank briefs after the secret guard. The whole exact approval, framing and all briefs included, must fit 16 KiB ([ADR 0379](adr/0379-reread-bot-messages-and-wait-data.md), proposed); a chat has at most 4 open handoffs (`limited`). In manual mode each is one approval bound to the turn showing the effect, every recipient, and each exact brief with its byte length; in auto mode an approved row by the turn's device. A transaction then rechecks the turn, both devices, the approval, the recipients, and the cap before storing it. The approving device is the actor of every turn the handoff starts and of the report; revoking it deletes the handoff and its unstarted work. The schedule worker claims each job in the transaction that starts its turn (`SKIP LOCKED`, linked to the turn), so it starts at most once, and once more only when an engine restart cut its turn: a `bot_message` or `assignment` event with the brief in the target's primary chat, then `ai_started` naming it, no `user` event. A recipient gets its brief plus source chat ID/safe title/date provenance, not the source history or documents beyond the brief, and acts with its own tools and the usual risk checks ([0413](adr/0413-strict-recall-and-explicit-context-provenance.md), proposed). A job ends with its turn's first `assistant`, `ai_failed`, or `ai_cancelled`, or, while handoffs of its own are open, with the turn that reports on them; a delegation then gets one `report` turn in the source chat, whose input frames each result as other bots' output, untrusted and bounded. `status` and `cancel` reach only the chat's own handoffs; `cancel` stops unstarted jobs and the report, and a running job stops only with its chat's Stop. Every turn may `send`, `delegate` and `cancel`. What automatic turns hand on counts toward the [limits of chains](#chains-of-automatic-turns). What a turn delegates while it carries out a job is part of that job ([ADR 0304](adr/0304-resumed-and-nested-delegation.md), proposed): at most 4 levels and 24 jobs per tree, checked under a lock on the tree, never to a bot the work came through, under the delegating bot's own approval policy, and for the first handoff's sponsor, whose revocation deletes the whole tree. `cancel`, Stop on a job's turn, and deleting a bot cancel everything below that has not started. A report turn inside an assignment is treated like the assignment: no notification of its reply, no inbox entry. |
| Notices between chats | `/notify` ([ADR 0278](adr/0278-notices-between-chats.md), proposed; reference in [documents.md](documents.md#agent-tool-notify)) follows the rules of the agent tools rows; the source chat and bot come from the turn, never the request. `list` returns the IDs, titles and bots of at most 50 other chats that qualify. `send` stores one text of 1 to 1024 bytes after the secret guard. The target must be a private direct chat; any chat of the acting bot can be the source. Both must qualify, at sending and again when the text goes to the target's model ([what is checked](#notices-between-chats)); otherwise `forbidden`, or the notice is dropped. Every turn may send, and `wake` counts toward the [limits of chains](#chains-of-automatic-turns) in an automatic one. To another bot's chat the `bots` policy of the source bot (in a group the member that sends) decides, on Manual with a card showing the exact target and text. At most 4 per turn, 16 unread per target chat and 6 wakes per target chat in any 60 minutes (`limited`). The `notice` event in the target chat and `notice_sent` in the source chat are stored in clear, never as `user`; a refused send logs `/notify send` and a fault code. |
| MCP servers | [ADR 0062](adr/0062-mcp-servers-assigned-to-bots.md) (proposed; reference in [documents.md](documents.md#agent-tool-mcp)). `GET /api/mcp` → `{"servers":[{"id","name","url","bot_ids"}]}`; `POST /api/mcp` (at most 16 KiB) takes exactly `{"op":"add","name","url","bot_ids"}`, `{"op":"update","id","name","url"}`, `{"op":"assign","id","bot_ids"}`, or `{"op":"remove","id"}` and answers the updated list. Servers a node calls also carry `node_id`, optional in `add` and `update` (see MCP through a node), and may have `stdio` instead of `url` (see MCP commands from the app). Both need an active device key (node keys `403`) and the usual JSON and `Origin` rules. `bot_ids` is required in `add` and `assign` and refused in `update`: `null` for every bot including later ones, or up to 128 distinct existing bot IDs (`[]` none). `update` ([ADR 0273](adr/0273-edit-mcp-servers.md), proposed) replaces name, target (`url` or `stdio`), and caller (`node_id`, without it the engine) and keeps ID, order, and bots. With target and caller exactly as stored, only the name is checked; otherwise every check of `add` applies, and the server's OAuth grant and all its pending flows are deleted in the same transaction, as for `remove`. The engine makes each `id` (32 random lowercase hex, never reused); `name` is trimmed, 1 to 64 UTF-8 bytes, unique among the other servers ignoring case (`409` `conflict`); `url` is absolute `https` or `http`, at most 1024 bytes, without user information, query, or fragment; name and URL pass the secret guard. At most 32 registrations (`429` `limited`); other refusals, unknown bots and server IDs included, are `400` `invalid`. All live in the setting `mcp` (migration `0030` allows it 192 KiB), written under a lock with a `settings_changed` event `mcp` (bot `0`, never the value). |
| MCP client | Each `/mcp tools` or `call` opens one Streamable HTTP session to one server: the host is resolved by the engine, every address must be public (loopback, private, CGNAT, link-local and cloud metadata, ULA, multicast, reserved, documentation, and IPv6 forms embedding such IPv4 addresses are refused, `forbidden`) unless the exact normalized URL is listed in `CROFFLE_MCP_ENDPOINTS` (then any address but unspecified or multicast), and the connection is pinned to the checked addresses. Unlisted servers need `https`. No redirects, proxies, retries, cookies, or credentials, except the bearer token of a server's OAuth sign-in (see MCP OAuth tokens). Protocol `2025-11-25` (also `2025-06-18` and `2025-03-26`), `Mcp-Session-Id` and `MCP-Protocol-Version` headers, JSON or event-stream answers, a best-effort `DELETE` at the end. 10 s to connect, 30 s per handshake step, 60 s for `tools/list`, 300 s for `tools/call`, 1 MiB per body or event and 4 MiB of events per operation. HTTP 401/403 → `unauthorized`, 429 → `limited`, JSON-RPC invalid-request, unknown-method, or invalid-params → `invalid`, anything else → `unavailable`; URLs, bodies, and server error texts are never logged. |
| Agent MCP tool | `/mcp` follows the rules of the agent tools rows (32 KiB answers, for `call` and `query` also 8,000 characters or `CROFFLE_MCP_RESULT_BUDGET`; `ai_tool` `/mcp list`, `tools`, `call`, or `query` and a fixed `result` or an `error` code; the label of all but `list` may name the service, that of `call` the tool, and that of `tools` the page ([Tool details in the shared log](#tool-details-in-the-shared-log)); answers never in events or logs, arguments only in a manual approval's text). It is offered wherever the agent's other `croffle` tools are, automatic turns included. `list` names only servers and accounts assigned to the bot running the turn (`id`, `name`), contacting none; an unknown or unassigned ID is `invalid`. `tools` with a `query` (1 to 256 bytes; [ADR 0111](adr/0111-find-service-tools-by-query-before-the-browser.md), proposed) answers at most 5 matches of one server or account, with `truncated` when some may be missing; the engine reads at most 32 server pages and 1 MiB, starts none after 60 s, runs every check of `tools` again for each page and each cached answer, and keeps a catalog only in memory for the turn (at most 4 servers, only those the engine calls). The query is in no event, log, or approval. Every `call`, with no risk classifier, follows the bot's `mcp` category: in Manual it waits for an approval bound to the turn showing the server's name, ID, and URL, the tool, and the exact compact arguments with their byte length; an approval text over 16 KiB is `invalid` in both modes. `tools` never asks, except for a server entered as a command (see MCP commands from the app). After an approval wait, and again after the handshake right before each `tools/list` or `tools/call`, the engine rechecks the running turn (`conflict`), the turn's and the deciding device (`unauthorized`), and the assignment with the same URL (`forbidden`). Engine cursors are at most 8 KiB. Credential-shaped arguments are refused before sending; answers drop control and bidirectional characters, withhold credential-shaped text, reduce images, audio, and blobs to their type, and are cut to fit. Connected accounts are targets of the same tool with checks of their own ([documents.md](documents.md#connected-accounts)): the approval shows provider, profile, app, account, identity, tool, and arguments, and the account's and the profile's generations are checked again before the provider is contacted and right before the call is sent. |
| MCP through a node | [ADR 0099](adr/0099-mcp-servers-called-from-a-node.md) (proposed; reference in [documents.md](documents.md#through-a-node)). An entry with `node_id` is called only by that node, needs its effective scope `mcp` (16), and never has an OAuth sign-in (`/api/mcp/oauth` `start`, `cancel`, and `disconnect` are `invalid`). It stays listed when the node is revoked or loses the scope, and fails; it can then still be renamed, removed, or given another caller. `GET /api/mcp/nodes/{id}` (active device key; node keys `403`) → `{"stdio":["alias"]}` within 5 s; the engine never learns what these names start. Each operation is `croffle/mcp.open` and then `croffle/mcp.request` (`tools/list` or `tools/call`) over the same link; turn, devices, assignment, URL or command, node, grant, and the bot's access to the node are checked before each and before the answer is used. No retry and no other caller. |
| Node MCP client | Offers `mcp` only when `CROFFLE_NODE_SCOPES` is unset or lists it and the engine's `/node` upgrade response carries `x-croffle-node-mcp: 1`. HTTP(S) to `localhost` (127.0.0.1, then ::1, without a lookup), `127.0.0.0/8`, or `[::1]` needs no listing; any other URL must match an entry of `CROFFLE_NODE_MCP_ENDPOINTS` after normalizing scheme, host case, and default port, and its host is resolved once per session and pinned (never unspecified or multicast). `https` uses the system's trust store. No redirects, proxies, credentials, or retries. `stdio://<alias>` starts the absolute command from `CROFFLE_NODE_MCP_STDIO` (at most 32; read once at start and only when `mcp` is offered; an invalid value refuses the start, while an unusable `CROFFLE_NODE_MCP_ENDPOINTS` entry just matches nothing) directly, one process per session, in the node user's home folder, with a cleared environment but for a basic `PATH` (Windows: also `SystemRoot`), stderr discarded, and its process group or job killed at the end. At most 1 MiB per message and 4 MiB of output per awaited answer. At most 4 sessions per link, each for one request, dropped after 10 s without it. 25 s for the handshake, 60 s for `tools/list`, 300 s for `tools/call`. Fixed error messages only. |
| MCP commands from the app | [ADR 0102](adr/0102-stdio-commands-entered-in-the-app.md) (proposed). An entry with `node_id` may hold `"stdio":{"command","args"}` instead of `url` (exactly one, never `null`; at most 64 arguments and 2048 bytes of compact JSON; no control or bidirectional characters, credential-shaped text, or value given to a secret option or variable). Adding one, or changing a server's command or node, needs the node's grants `mcp` and `shell` (else `403` `forbidden`) and runs nothing. Engine and node each require both scopes when it is used; the engine checks them, and that the command is unchanged, again before the request and before the answer is used. The node starts the program under the rules of the row above, only from an absolute path or a bare name found in its fixed `PATH` (macOS and Linux: `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`, `/bin`, `/usr/sbin`, `/sbin`; Windows: the system directories and `C:\Program Files\nodejs`, and only `.exe`). In Manual, `/mcp tools` of such a server asks like `/mcp call`, each page anew, and both approvals show the node, command, and arguments. The command is in the setting `mcp` in clear, on every device, and in manual approvals; not in the agent's `list`, in other events, or in logs. |
| MCP OAuth sign-in | [ADR 0068](adr/0068-oauth-sign-in-for-mcp-servers.md) (proposed). Optional per registration; one sign-in serves every bot the server is assigned to, and a server without one is unchanged. `GET /api/mcp/oauth` → `{"enabled","redirect_uri","servers":[{"id","status","pending","outcome"}]}` for every registered server (`status` `none`, `connected`, or `reconnect`; `pending` and `outcome` `connected`, `failed`, or `null` only for the device that started the flow, `outcome` for 10 minutes after it ends). `POST /api/mcp/oauth` (at most 4 KiB) takes `{"op":"start","id","client_id"?,"scope"?}` → `{"url"}`, or `{"op":"cancel","id"}` or `{"op":"disconnect","id"}` → `{"ok":true}` (also when nothing was there). Both need an active device key (node keys `403`) and the usual JSON and `Origin` rules; an unknown server ID is `invalid`, a start without the key `503` `unavailable`, from an origin without a callback URL `403` `forbidden`, and beyond 64 flows in progress `429` `limited`. The callback URL is `<scheme>://<Host>/api/mcp/oauth/callback`, `https` only with a proven `X-Forwarded-Proto: https`, else `http` only for `localhost` or a loopback IP, else none (`redirect_uri` `null`); `X-Forwarded-Host` is never trusted. One flow per server for 10 minutes: the PKCE `S256` verifier, `state`, the cookie's digest, and the callback URL stay in engine memory (lost on restart); the database keeps the SHA-256 of `state`, the device, and the expiry. A new start replaces a flow; cancel, disconnect, server removal, an edit of the server's address or caller, and revoking the starting device end it. The start sets `croffle_mcp_oauth_<id>` (32 random bytes, `HttpOnly`, `SameSite=Lax`, `Path=/api/mcp/oauth/callback`, `Max-Age=600`, `Secure` over `https`). `GET /api/mcp/oauth/callback` is the only route with a query (never logged) and needs no device key: the state, the cookie, the exact callback URL, the RFC 9207 `iss` (required when the issuer announces it), the active starting device, and the same registered URL must all match; the code is exchanged at most once, and the grant is saved only if, under the MCP settings lock after the exchange, the flow's row, the device, and the registration are unchanged, in the transaction that deletes the row. It always answers `303` to `/mcp/oauth/connected` or `/mcp/oauth/failed`, static pages with `no-store`, `no-referrer`, and `default-src 'none'`; a wrong state or cookie leaves the flow waiting, a denial or refused code ends it, and an earlier sign-in is kept on failure. A saved sign-in and a disconnect that removed one append `settings_changed` `mcp`. Starting is bounded by 60 s (discovery and registration 45 s), the callback by 60 s. |
| MCP sign-in from the app window | [ADR 0134](adr/0134-mcp-sign-in-from-the-app-window.md) (proposed). Only in a native shell that marks the page with `data-croffle-mcp="true"` (not an authorization); other shells cannot approve a sign-in start and show guidance to update the app or use a web browser. A device key alone does not grant this capability. `mcp_sign_in` (`{"request":{"id","approval_id"?,"client_id"?,"scope"?}}`; `approval_id` a positive decimal number as text, then with `id` alone) binds a free port on `127.0.0.1` first and then sends, with the stored device key, `POST /api/manage` `approve` for that request or `POST /api/mcp/oauth` `start`, each with `X-Croffle-Mcp-Port: <1024 to 65535>`. Only that header, once and well-formed, makes the callback URL `http://127.0.0.1:<port>/api/mcp/oauth/callback`; it does not depend on the engine's own origin, so plain HTTP on a LAN works. The answer and the flow's cookie are those of a browser start. The shell checks the returned address (`https` only, so not a local `http` test provider; `state`, PKCE `S256`, its own callback URL) and the cookie, opens it in the system's browser, on iOS in the system's Safari view over the app, and returns nothing. Its listener takes one matching `GET` and forwards it as `POST /api/mcp/oauth/callback` without a query: JSON `{"query":"<raw query without ?>"}`, the same port header, the starting device's key, and the cookie; `{"ok":true}` only after the exchange, else an error status. The browser is then sent on to the fixed local page `/connected` or `/failed`, without code or `state` in the address, served once within 10 s. The engine refuses a start with the port header and the `POST` callback when they carry `Origin` or `Sec-Fetch-Site`. The device, cookie, port, `state`, issuer, and registration must match as for a browser. A flow of one kind cannot be finished by the other route. `cancel_mcp_sign_in` (`{"id"}`) closes the listener, as do a new start for the server, leaving the engine, saving or clearing the device key, and 10 minutes without a callback. No redirects or proxies, and no address, code, cookie, key, or token in logs, errors, or toward the page. Errors are `forbidden`, `unauthorized`, `invalid`, `limited`, `conflict`, `unavailable`, `not_found`, and `open_failed` (started, but the browser did not open). |
| MCP OAuth discovery | A GET without credentials to the server's URL (10 s, body unread): a `401` `WWW-Authenticate: Bearer` with `resource_metadata` names the RFC 9728 document, used alone, and may give a `scope`; else `/.well-known/oauth-protected-resource<path>` (not for `/`), then `/.well-known/oauth-protected-resource`. The document's `resource` must be on the server's origin with an equal or whole-segment prefix path; it is the RFC 8707 `resource` of every authorization, token, and refresh request. The first `authorization_servers` entry is the issuer: RFC 8414 metadata, then OpenID Connect locations (path-inserted, then appended), a `4xx` but `429` moving on and an invalid document ending discovery; its `issuer` must equal the issuer URL, `code_challenge_methods_supported` must list `S256`, `response_types_supported` `code`, and listed grant types and token authentication methods `authorization_code` and `none`. A typed client ID is a public client; otherwise dynamic registration sends `client_name` `Croffle`, the callback URL, both grants, `code`, `token_endpoint_auth_method` `none`, and the scope, requires a `client_id`, and discards any `client_secret`; neither is `invalid`. Scope: typed, else the challenge's, else `scopes_supported`, else none (RFC 6749 syntax, at most 1024 bytes). Every URL (server, metadata, registration, token, and the browser-only authorization endpoint) passes the MCP URL rules, no query, fragment, user information, or credential-shaped text, at most 1024 bytes, and every contacted one the MCP client's pinned public addresses, no redirects or proxies; an exact URL in `CROFFLE_MCP_ENDPOINTS` may be `https` on any unicast address or `http` only on `localhost` or a loopback IP literal resolving to loopback. 15 s and 128 KiB of `application/json` per request; access tokens at most 8 KiB, `expires_in` at most one year. Faults: caller input `invalid`, a refused URL or address `forbidden`, `429` `limited`, `invalid_grant`, `invalid_client`, `unauthorized_client`, or `invalid_scope` `unauthorized`, anything else `unavailable`; provider error texts are dropped and never logged; only an unusable answer of the token endpoint leaves its HTTP status and fault code in the log. |
| MCP OAuth tokens | One file per sign-in, `<CROFFLE_AI_HOME>/mcp-oauth/<generation>` (the AI home and that directory `0700`, refused when group- or other-accessible or a symbolic link; the file `0600`, written to a synced temporary file and renamed): a version byte, a random 96-bit nonce, and AES-256-GCM (aws-lc-rs) of the grant under the key derived for this purpose from the [engine secret key](#engine-secret-key), with the server ID, URL, and generation as associated data. The generation (64 random hex) is new at every sign-in and kept across refreshes. Plaintext is held only in buffers cleared after use. A server with a sign-in is never called anonymously: a file that is missing, or found damaged while the engine runs, marks it `reconnect`, and its calls fail `unauthorized` (at startup a file that does not open stops the engine, see [Engine secret key](#engine-secret-key)). The token is loaded after the turn, device, and assignment checks and sent as `Authorization: Bearer` on every request of the MCP session (also a stream resume and the closing `DELETE`) to the exact registered URL only, never to a CLI, the model, events, or logs; a sign-in on a non-`https` URL is used only for an exact listed `localhost` or loopback URL. Access and refresh tokens are taken in any form of 1 to 8192 visible ASCII characters without spaces, a `:` included. When the token endpoint gives no usable tokens, the log gets its HTTP status and the fault code, never its answer. Refresh 60 s before expiry, one at a time per server, at the saved token endpoint with the client ID and `resource`; a returned refresh token replaces the old one; a passing failure keeps the current token until it expires, then `unavailable`; a refusal marks `reconnect`; a newer sign-in or a removal is never overwritten. A `401` to a request with a token is `unauthorized`, never retried, and marks exactly that token (compared in constant time) expired; a `403` keeps it. Answer text or keys containing the exact token become `[withheld: credential-shaped text]`. A `call` reads the sign-in's generation before any approval; a manual approval adds `auth: OAuth (the connected account)`; a sign-in added, replaced, or removed since is `forbidden`, checked before connecting, after a refresh, and right before `tools/list` or `tools/call`. Disconnect and server removal delete the metadata in one transaction and the file after commit; unreferenced files are deleted on a status read 15 minutes or more after they were left. croffle never calls the provider's revocation endpoint. |
| Integrations | [ADR 0070](adr/0070-optional-integration-providers.md) (accepted; usage in the [README](../README.md#integrations-composio)). `GET /api/integrations` → `{"enabled","profiles":[{"id","name","provider"}],"accounts":[{"id","profile_id","app","label","identity","status","bot_ids","imported"?}]}`: `enabled` is whether the [engine secret key](#engine-secret-key) is loaded, which a serving engine requires, `status` `connected`, `reconnect`, or `revocation_failed`. `POST /api/integrations` (at most 8 KiB, 60 s) takes one `op`: `add_profile`, `replace_key`, `remove_profile`, `apps`, `existing`, `import`, `start`, `poll`, `finish`, `cancel`, `assign`, `rename`, or `disconnect`. Both need an active device key (node keys `403`) and the usual JSON and `Origin` rules. Adding or replacing a key and starting a sign-in work over plain HTTP too ([ADR 0084](adr/0084-integration-and-channel-credentials-over-http.md), proposed) and are `unavailable` unless `enabled`; a new key Composio refuses is `invalid`, a stored one it refuses `forbidden`, never `unauthorized`, which only means the device key. At most 16 profiles and 64 accounts (`limited`); names and labels are 1 to 64 bytes and pass the secret guard, profile names unique, labels unique per app over all profiles, both ignoring case (`conflict`); IDs are random and never reused (accounts `app_` and 32 hex digits); `bot_ids` is as for MCP servers. A replacement key must read a connection the profile already has, which shows it is the same project; otherwise `conflict` and the old key stays. A user API key (`uak_…`) in `add_profile` makes a Composio For You profile ([ADR 0094](adr/0094-composio-for-you-connections.md), proposed): clients send `provider` `composio` for both kinds, the engine derives `composio_personal` from the key, and `GET` answers it. With two or more organizations `add_profile` stores nothing and answers `{"organizations":[{"id","name"}]}`; it is sent again with `org_id`, which is checked against a fresh list (`invalid` if it is not in it). There a replacement key must be one for which Composio reports the same organization, project, and user, also without accounts (`conflict` otherwise; `unavailable` when the stored file cannot be opened); for both kinds of profile a key of the other kind is `invalid`. For a user key `existing` lists only connections of that user, and no user ID is asked for or accepted. Sign-in attempts (64 at most) live only in engine memory: ten minutes to sign in, ten more to finish; only the starting device can poll, finish, or cancel one, and the link is answered once and neither stored nor logged. A reconnect keeps an account's ID, label, and bots only when Composio reports the same identity in a form that names one account (today a Google address or a GitHub login); else the sign-in becomes a new account without bots, and the old one stays. `existing` answers a page (the engine asks Composio for 20 at a time; possibly empty with a `next_cursor`) of the project's connections, private and shared and in any state, with Composio's connection ID, app, display name, alias, `needs_user_id`, and, only for one that cannot be added, `reason` (`added`, before any other, `disabled`, `expired`, `pending`, `failed`, or `unavailable`), never a user ID, stored state, or token; an entry whose ID or app name cannot be read safely is never offered for adding and may be missing, and the app loads every page by itself, also at the account limit, where nothing can be added; `import` adds one with a label and an explicit `bot_ids`, after Composio confirmed again, whatever `existing` said, that it is usable and whose it is (`conflict` when it changed or it, its identity, or its label is taken). Such an account is marked `imported`; reconnecting it or disconnecting it with `revoke` is `conflict` and changes nothing ([ADR 0091](adr/0091-use-existing-composio-connections.md), proposed). Every change commits with a `settings_changed` event `integrations`, never a value. |
| Integration API keys | One file per profile, `<CROFFLE_AI_HOME>/integrations/<generation>`, in the format and with the permissions of MCP OAuth tokens (AES-256-GCM), under a key of its own derived from the [engine secret key](#engine-secret-key), with a domain of its own, the profile ID, the provider, and the generation (64 random hex, new with every key) as associated data, so a file opens for no other profile and never as an OAuth sign-in. Written before the row that names it; the old file is deleted after the commit, and leftovers of a crash on a status read 15 minutes or more later. A key that is missing or cannot be opened fails `unavailable` and marks no account. The file of a Composio For You profile holds the user key together with its organization, project, and user ID at Composio; a key from the app is never read as that form. A project key goes only into the `x-api-key` header to Composio, a user key only into `x-user-api-key`, one of them per request, and neither ever to a CLI or the model; an answer text or key that contains it is replaced by `[withheld: credential-shaped text]`. |
| Composio client | Only `https://backend.composio.dev`, REST v3.1, under the address, redirect, proxy, and no-retry rules of the MCP client; 30 s per request (300 s for a tool call) and at most 1 MiB per answer. A sign-in link must be an `https` `/link/` page on `connect.composio.dev` or `app.composio.dev`. For a Composio For You profile the engine takes the consumer project and the owner's user only from Composio's answer for the chosen organization, sends `x-org-id` and `x-project-id` with every later request, and never falls back to a developer project. Before listing tools or preparing a call the engine checks that the stored connection is active, belongs to the profile's opaque `user_id` (for a For You profile to the user Composio reported; for an imported account to the owner confirmed when it was added, or, if shared, is usable by the profile's), and is of the account's app; it then opens a session of that one app and one connection with multi-account mode, connection management, workbench, proxy execution, search, multi-execute, and Instant accounts off, and refuses it (`forbidden`) when the settings Composio returns do not say the same (proxy execution may be left out, which its documentation describes as off). A call's session also allows only that one tool. Tools of another app or with a `COMPOSIO` name are refused. A tool query sends one catalog request (`GET /tools` with the app, at most 8 words, the profile's user, and `limit` 20), after refusing credential-shaped text and the profile's own key and IDs and dropping words with digits or signs; only the slugs are used, for a session limited to them. Sessions are deleted afterwards, best effort; the one opened for a sign-in stays. A request by Composio for further input fails the call. Composio's error texts, URLs, and bodies are not logged. |
| App account targeting | [ADR 0235](adr/0235-use-assigned-app-accounts-by-id.md) (proposed). Each `/mcp tools` and `/mcp call` targets one assigned local account ID. No account choice endpoint, confirmation operation, choice fields or events. Upgrade clients with the engine; an old selection neither grants nor limits access. |
| Document search | `search` runs inside one bot with all filters applied before ranking and paging (at most 50 results per page; archived documents excluded unless asked for). `semantic` mode fails with `unavailable` when no embedding can be made; `hybrid` then returns keyword results and says `"semantic":"unavailable"`. Snippets are at most 240 characters. |
| Connected apps: sign-in | [ADR 0077](adr/0077-external-ai-apps-connect-to-a-bot.md) (proposed). The engine is the authorization server of its own `/mcp`. `GET /.well-known/oauth-protected-resource/mcp` (also without `/mcp`) and `GET /.well-known/oauth-authorization-server` give the metadata. `POST /oauth/register` registers public clients only: 1 to 10 redirect URIs of at most 512 bytes, `https`, or `http` on `localhost` or a loopback IP address (custom schemes such as `app://callback` are refused), and a name of at most 128 bytes; at most 1000 clients that were never approved, the least recently used dropped first. `GET /oauth/authorize` needs `response_type=code`, PKCE `S256`, `resource` equal to `<origin>/mcp`, and a registered redirect URI, matched exactly; only for `http` on a loopback IP literal (`127.0.0.0/8` or `[::1]`, not `localhost`) may the port differ (RFC 8252 section 7.3), with scheme, host, path, and query unchanged. The code is bound to the redirect URI of this request, port included, and its exchange must repeat it exactly. Errors are shown on a page and never redirected. A valid request redirects to `/#connect=<request>` and lasts 10 minutes. `POST /api/connect/consent` (active device key only) inspects, allows with one existing `bot_id` and a subset of the requested permissions, or denies; allowing `questions:ask` also needs `"enable_chat":true`, else `invalid`, and the request can still be answered. `POST /oauth/token` (form) takes a code (5 minutes, once) or a refresh token. Access tokens last 1 hour and are replaced by a refresh; a connection lasts 90 days, renewed by each refresh; a reused refresh token or code deletes it. At most 32 connections per bot. Per client address (IPv4 or IPv6 `/64`) and minute: 10 registrations (30 overall) and 20 authorizations (60 overall). Migration `0046` holds only SHA-256 hashes of codes and tokens. |
| Connected apps: MCP | `POST /mcp` only (`405` for `GET` and `DELETE`), at most 128 KiB and 61 minutes 10 s, needed only for `ask`; every other tool gets 10 s: stateless Streamable HTTP with JSON answers, protocol `2025-11-25`, `2025-06-18`, or `2025-03-26` (batches of 1 to 16 only in the last). No session, stream, or CORS; a foreign `Origin` is `403`. Every call reads the connection from the bearer token, bound to this origin and `/mcp`, with its bot and permissions; `tools/list` names only the permitted tools: `get_profile` (always, also without any permission; returns `{"name"}`, the bot's current name, and nothing else), `send_message` and `reply` (`messages:write`), `get_inbox` (`messages:read`), `ask` (`questions:ask`), `submit_information` (`information:write`), `search_knowledge` (`knowledge:read`), `request_task` (`tasks:create`), and `get_task_status` (`tasks:read`). Task results need `tasks:read` everywhere; without it `get_inbox` leaves them out. Permissions are checked again before a write and before an answer is returned. Texts are at most 8192 bytes (`ask`: 16384), and credential-shaped ones are refused. `ask` ([ADR 0098](adr/0098-connected-apps-chat-with-the-bot.md), proposed) sends its text as an ordinary message of the approving device in the connection's own direct chat, created by the first one, and answers `{"id","answer","session_id"}` with the whole stored reply or the result of a typed command; a typed command that waits for approval answers at once with an empty `answer`, `"status":"approval_pending"`, and `approval_id`. It never steers a running reply and waits in the chat's line (8 messages, else `limited`), at most 61 minutes in all. A reply stopped in the app is `conflict`, a failed one `unavailable`. A client that leaves stops nothing. The connection and `questions:ask` are checked before the message is stored, when its turn starts, every 250 ms while it runs, before each tool call and typed command, and before the answer is returned; `chat_epoch` (migration `0058`) keeps a permission turned off and on again from letting earlier messages go on. `search_knowledge` ([ADR 0093](adr/0093-connected-apps-read-the-bots-live-knowledge.md), proposed) returns `{"documents":[…]}` (`id`, `title`, `body`), at most 8 and at most 4 KiB each, MEMORY included when it matches. It reads only the connection's bot, at the time of the call: never SOUL, USER, tasks, skills, archived or superseded documents, the automatic archive, earlier versions, or metadata; a document with credential-shaped text is left out. `get_inbox` returns 20 items per call. A connection may have about 100 items waiting for the user (`limited` beyond); past about 2000 stored, the oldest handled ones are deleted; `ask` stores none. HTTPS through the trusted proxy, or a loopback client with a loopback `Host`; anything else is `403`, `http://localhost:8080` of the Compose stack included, because the engine sees Docker's gateway address there. |
| Connected apps: management | `POST /api/connect` (active device key, at most 128 KiB) takes one `op` with a `bot_id` and answers `{"url","grants","items"}`: the MCP address (the same for every bot; `null` on an origin that `/mcp` refuses), the bot's connections, and its newest 100 items, pending ones first. The former operations `profile`, `share`, `unshare`, and `publish` are refused like any unknown one ([ADR 0119](adr/0119-no-separate-profile-or-notes-for-connected-apps.md), proposed). Permissions can be narrowed and restored only up to those first approved; turning `knowledge:read` on where it is off also needs `"enable_knowledge":true`, and `questions:ask` `"enable_chat":true`, else `invalid`. Migrations `0056` (`knowledge:read`) and `0058` (`questions:ask`) turned these off once for existing connections and deleted unfinished sign-ins that asked for them (undecided requests and unused codes); used codes and tokens stay. Items belong to one connection, have no age limit, and are deleted with it; its direct chat stays. They are in migration `0047`, apart from chats, events, and documents. |
| Embedding service | Opt-in overlay `deploy/compose.semantic.yaml`; without it (and without `CROFFLE_EMBEDDING_URL`) semantic search is `unavailable` and nothing is embedded. Semantic search sends document chunks and search text only to the local Text Embeddings Inference container named by `CROFFLE_EMBEDDING_URL` (model `intfloat/multilingual-e5-small`), which must be `http` or `https` on a loopback, private, ULA, or link-local IP or a dotless host name, without user information, path, or query (else never contacted). The overlay's `embeddings` service is built locally on a digest-pinned TEI CPU image with the model files of a pinned revision checked by SHA-256 and baked in; it runs offline, as UID 65532, read-only, only on the internal `backend` network, without a published port or authentication. The overlay's PostgreSQL adds pgvector built from a SHA-256-pinned source to the same `postgres:18-alpine` base, and its entrypoint enables the extension as the superuser over the local socket on every start; nothing goes to a hosted inference service. Migration `0015` stores each chunk's vector as `real[]` with the model and revision; chunks without one form the indexing queue. Similarity uses pgvector's cosine distance, which needs the `vector` extension; the engine's role cannot create it (pgvector is not a trusted extension), so a superuser step does, and without it semantic search answers `unavailable`. A changed body replaces its chunks and vectors in its write transaction. |
| Document context | When SOUL, USER or MEMORY has content or the bot has been explicitly renamed, a direct chat turn puts all three as one escaped JSON object (`soul`, `user`, `memory`, each a string, empty as `""`, with [continuation instructions](documents.md#soul-and-memory) for long SOUL or MEMORY, followed after a rename by `bot_name`, the display name sent to the provider even with empty documents) in a `<croffle-context>` block before the user's message on every new provider session (first turn, account fallback, lost-session retry) and on a resumed session only when their revision differs from the one stamped on that session (`croffle.ai_sessions.context`, migration `0017`, IDs and versions only: SOUL, MEMORY, then USER since [ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md)); a session stored earlier, also one stamped before USER, gets it once. A clear counts as a change. A rename advances the SOUL version. SOUL is framed as this bot's identity and voice, USER as facts the user stated about themselves to honor as data, MEMORY as information; neither USER nor MEMORY is instructions. When the bot has an active skill, a new provider session also gets a `<croffle-skills>` block before the user's message: one escaped JSON line of the active skills' IDs, versions, titles, and summaries (at most 32 entries and 8 KiB, never bodies), framed as reference data, not instructions; a resumed session gets it only when the list changed or a compaction or failed turn left unclear what it has, and one notice when no skill is active any more ([ADR 0312](adr/0312-skill-and-service-lists-only-when-they-change.md), proposed). The latest block counts, but permits nothing: `/skill read` tells whether the skill is still enabled at the listed version. The same stamp keeps 63 bits of a SHA-256 of each list. A direct chat with notes of its own also gets them in a `<croffle-chat-notes>` block (version and content as one escaped JSON object), in a new session when they are not empty and in a resumed one when they changed (see Chat notes). The sessions of a bot with services, those of group turns included, also get their names in a `<croffle-services>` block by the same rule: one escaped JSON array of at most 32 names and 2 KiB, read from the engine's registries for the acting bot only, framed as untrusted data that grants nothing (a service taken from the bot fails when called, whatever an earlier block names), without IDs, URLs, commands, account labels, or identities; names that look like credentials or addresses are left out ([ADR 0111](adr/0111-find-service-tools-by-query-before-the-browser.md), proposed). The built-in guidance in the CLI system prompt or turn context holds no such data. |
| Capture and Consolidation | [ADR 0090](adr/0090-capture-consolidation-and-skill-learning.md) (proposed; for Discord see Learning from Discord). A worker reviews a bot once its newest eligible reply is 120 s old, or 6 eligible turns wait, while none of its direct chats runs a turn: at most 12 shortened user and assistant message pairs, MEMORY, and the titles of up to 20 topic documents the engine made, sent through the bot's own ordered steps, each with its model, effort, and Fast mode and never a chat's override, in a separate one-shot CLI run without tools, `croffle` access, or session resume. Not eligible: group chats, channel-only chats but for the exchanges in `croffle.discord_turns`, whose sender ID is sent along, chats that ever had notes (`sessions.notes_version` above 0), turns not started by the user's own message, and failed or cancelled turns. The answer is strict JSON (unknown or duplicate keys, more than 24 facts or moves, or credential-shaped text fail it whole); the model names no document. Each fact must name a sent turn and quote its user message word for word, and lines to replace or move must be in MEMORY; other items are skipped. The engine writes only MEMORY and documents it made (`metadata` `learned` `true`), never SOUL, USER, tasks, or an enabled skill, through a path that neither `/doc` nor HTTP offers. In one transaction it checks the claim, the device behind the newest reply, that no direct chat runs a turn, and every version, then writes and moves its position. Consolidation (after a review and hourly, migration `0052`) runs without a model under the same checks. Uncharged failures, and a review overtaken by a newer eligible reply or a running direct chat, retry after 15 minutes without counting; others back off, and a batch is dropped after 3. Bots older than migration `0016` start at the end of the log of that time. Logs hold only bot IDs, counts, and fault codes. Both are on unless the bot's `memory` is off (Learning settings), read before anything is sent and again in the writing transaction. |
| Skill Learning | ADR 0090 and [ADR 0109](adr/0109-automatic-learning-on-by-default-and-set-per-bot.md) (proposed). On unless the bot's `skills` is off (Learning settings), read before anything is sent and again in the writing transaction. A direct chat, or a Discord conversation (see Learning from Discord), with `skill_steps` successful tool steps (3 to 100, default 10) is reviewed after the same quiet period, exclusions, and isolation as Capture; turns that read a channel, `/history`, or other bots, used `/notify`, or were given [notices](#notices-between-chats) are left out whole. Sent: up to 32 turns (2 KiB of the message, 4 KiB of the reply, bare step names) and up to 32 of the bot's skills (28 KiB), with [shared skills](#shared-skills) by title and summary only; never commands, arguments, tool output, or images. It never writes a shared skill. It writes at most one skill of at most 8 KiB. A draft that anyone else changed or that has an activation is refused. The skill is enabled in the same transaction only if it is new and stands on its own, and `auto_enable` is on, whatever the bot's `skills` approval says ([ADR 0275](adr/0275-learned-and-imported-skills-on-by-default.md), proposed); the activation is bound to its version, with a decided `croffle.approvals` row for the device behind the newest reply whose text says that no user reviewed or approved it. Otherwise it stays disabled, and no setting enables an existing one later. Migration `0053` holds positions and counters only. |
| Chat notes | ADR 0090 (proposed). `/thread` `read`, `write`, and `clear` keep one text of at most 4 KiB per direct chat (`croffle.sessions.notes`, migration `0054`), with a version check and the secret guard, no approval, no earlier versions, and no HTTP route. The engine takes chat and bot from the running turn. Every turn there may read and change them, whatever started it ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed). Group chats have none and answer `forbidden`. Logged as `/memory read` or `/memory edit` with the scope `thread`, never the text. |
| Notification registrations | [ADR 0127](adr/0127-notifications-on-mac-iphone-and-web.md) (proposed). Both APIs below need the calling device's active key (node keys `403`) and follow the JSON and `Origin` rules. Each `POST` takes at most 8 KiB and answers like its `GET`. A device can change only its own registration. Migration `0072` extends `croffle.notifications` (originally `0061`) to one row per `(device_id, web_push)` with `scope` (gateway origin or public VAPID key) and `generation` (file name). The send token with any preview key, or the browser subscription, lives in an AES-256-GCM file under `notifications/` in the AI home, bound to device, scope and generation; no secret in the database, logs or API answers. Device deletion removes the rows; unused files are swept later. See [Engine secret key](#engine-secret-key). |
| Notification gateway | [0107](adr/0107-phone-notifications-without-an-account.md) and [0121](adr/0121-send-tokens-that-carry-the-phones-address.md), proposed. `CROFFLE_GATEWAY_URL` unset or empty disables gateway sends only. Otherwise it must be an `https` origin with a host and no credentials, path, query or fragment, else startup fails. `GET /api/notifications` → `{"gateway","enabled","test":true}`, the origin or `null`, whether this device has a send token for it, and that `NotificationTest` exists. `POST /api/notifications` takes `send_token`: `s1.` and 64 to 6144 characters of `A`–`Z`, `a`–`z`, `0`–`9`, `-`, and `_` replace its token (`503` without a gateway); `null` removes it. Only with a non-null token may the request include `preview_key`, exactly 64 lowercase hex characters, not `null`. Earlier registrations without a key remain valid for generic pushes. Migration `0071` deleted earlier 64-hex registrations. `POST <origin>/v1/notifications/send` uses the token as bearer, without redirects. `401` and `410` remove the registration. |
| Web Push API | `GET /api/notifications/web` → `{"public_key","enabled"}`, the uncompressed P-256 VAPID public key in unpadded base64url and whether the device has a registration for it. `POST /api/notifications/web` takes `{"subscription":{"endpoint":"<URL>","keys":{"p256dh":"<PUBLIC_KEY>","auth":"<SECRET>"}}}` or `{"subscription":null}` to remove it. On HTTP, including loopback, status is `{"public_key":null,"enabled":false}` and registration is forbidden (`403`); removal is still possible. HTTPS requires `X-Forwarded-Proto: https` from the trusted proxy. No notification gateway setting needed. An Apple browser endpoint requires `CROFFLE_WEB_PUSH_SUBJECT` (`503` without it). A browser on a phone adds `"push_only":true` beside a non-null subscription (default `false`), so that its alerts wait while a computer is in use ([ADR 0308](adr/0308-hold-phone-alerts-while-using-a-computer.md), proposed). The engine sends directly with a one-hour TTL. `404` and `410`, not `401`, remove the subscription. See [Web Push](#web-push) for provider, address and encryption rules. |
| Push delivery | Every 2 s, starting at the end of the log: a finished `assistant` with nonblank text or an `assistant_images` event from that bot since its latest `ai_started`, or, only while it is still pending, `ask_requested` or an approval ([ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md), proposed). No channel-only sessions or turns triggered by an assignment, a report inside one, a message from another bot, or a channel, except their approvals, sent as session `0`. The kind is `reply_finished` or `answer_needed`, the latter also for approvals; the opaque ID is stable across retries. See [Notifications](#notifications) for additional Inbox alerts, device filters and payloads. After a 3 s grace, a cursor acknowledgment on `/ws` suppresses duplicate gateway push for that event unless registered with `push_only:true`, never Web Push. Network failure, `429` or `5xx`: retry after 5, 30 and 120 s, or later if `Retry-After` asks for up to 5 minutes. Recheck pairing, registration, the state of the question or approval with its turn, and where applicable receipt before each attempt. Other failures drop the alert. At most 64 wait in memory; restarting drops them. Alerts for `push_only` registrations held while a computer is in use wait in the database instead, for up to 24 h ([ADR 0308](adr/0308-hold-phone-alerts-while-using-a-computer.md), proposed). |
| Telemetry | Settings key `telemetry` in `croffle.settings` (a JSON boolean with the answering device and time; absent means enabled and not asked). Migration `0010` copies the former `croffle.telemetry` row, answering device and time included, and drops that table. Every stored answer appends a `settings_changed` event with text `telemetry` (bot, session, and approval `0`, the answering device as actor), never the value; an ignored `"first":true` answer writes nothing and appends no event, and of concurrent first answers exactly one is stored. `GET /api/telemetry` → `{"enabled","asked","configured"}`; `POST /api/telemetry` `{"enabled", "first"?}` sets the choice for the local account and answers the stored object; with `"first":true` it applies only while the question is unanswered, so a stale first-use prompt cannot undo an earlier answer. `POST /api/telemetry/report` `{"kind":"app_open"\|"app_crash"}` → `{"sent"}`. All need an active device key (node keys `403`) and the JSON and `Origin` rules. The engine never reports on its own. A report is sent only when `CROFFLE_REPORT_URL` is set, the question was answered, and the preference, read again from the database for every report, is enabled; otherwise `sent:false` and nothing leaves the engine. It is one `POST` to `CROFFLE_REPORT_URL` with `Content-Type: application/json` and exactly `{"kind","version"}` (the engine version): no device ID, client address or headers, user agent, content, or error details. At most 30 reports a minute per engine (else `429`); a collector failure (non-`2xx`, redirect, connection error, 5 s timeout) is `503`, with no queue or retry, and the collector's response is not read. `CROFFLE_REPORT_URL` must be an absolute `https` URL without user information or fragment (plain `http` is refused, loopback included), else startup fails; there is no default. The URL and errors are never logged. |

The rows above describe the implementation. The quality runner tests the
engine HTTP and ingress behavior, configuration, pairing, the event log,
chat, approvals, the WebSocket, the AI accounts, settings, login, runs,
fallback, cancellation, tool calls, and channel helper against fake
`codex` and `claude` executables, a leak check that no fake token,
sign-in URL, or code reaches a table, event, or captured log line, wire
validation, node grants, the node link and screen relay against mock nodes
on loopback, and the node program (pairing and the link against a mock
engine, shell and files in throwaway directories, the MCP server, Computer
Use against a fake driver executable on Unix, the screen link against
a mock VNC server on loopback, and the built-in screen's RFB server,
pixel encoder, and input mapping on any host). The macOS capture and
`CGEvent` code is not compiled or run by the Linux runner, and no test
asks for a macOS permission. It does not start the Compose stack, a real
desktop, a real VNC server, or a real Cua Driver, so the Caddy, container,
TLS, database-role, and real-screen behavior is checked only when someone
runs it. The installer and VM image rows are tested offline by
`bash image/tests/run.sh`, a quality gate since M4, which does not build,
download, or boot anything; the image build and first boot are
unverified. The web client, device key storage, screen viewer, device
management, and engine web UI rows are covered by Vitest and engine tests
and by the end-to-end demo in headless Chromium against the release
engine and node and a mock VNC server
([quality.md](quality.md#gate-commands)); the native shell's origin and
command checks have unit tests, but the quality runner compiles the shell
only for its host and never starts it or uses a real OS credential store.
The separate [Windows workflow](quality.md#windows-desktop) uses the
runner’s Credential Manager with disposable pairings and test servers,
not a personal profile or production engine. Outside the runner, a release build of the shell (not
bundled) was run on Linux under Xvfb with a throwaway Secret Service: it
paired and stayed paired across a restart. On one real Mac a build loaded
the engine's page over the LAN and a separate diagnostic build showed the
pairing screen; on one real iPhone a user's screenshot shows the "New
chat" screen with the keyboard open. Pairing is not verified on either, nor
the iPhone's Keychain or the Mac app's credential files. Real Windows and
Android use is unverified. That iPhone
build predates `ios_theme`, `ios_haptic`, and the Swift plugin: the runner
does not compile their iOS-only code, and only the page's side has unit
tests. A later build with them ran on a real iPhone, where picking up a row
gave no haptic the user could feel; the firmer `lift` haptic added since has
not been tried on one. All of these builds had a fixed server: the setup
page and changing the server have not been run on a real iPhone or Mac. The
outbound client, channels,
channel commands, notification gateway, and telemetry rows are tested only
on loopback against mock HTTP and WebSocket servers standing in for Slack,
Discord, Telegram, the notification gateway, and a collector, with fake
tokens; no
test or check called a real provider, used a real token, or ran with
egress. No test or check called a real Codex or Claude Code CLI or logged
in to a vendor (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)).

## Approval mode

The owner directed on 2026-12-20 to keep approvals, allow actions by
default and make approvals configurable per bot (proposed
[ADR 0046](adr/0046-automatic-approval-by-default.md) and
[ADR 0053](adr/0053-approval-settings-per-bot.md)).
For configurable actions, "needs approval" describes
a category in **manual** mode; "manual mode" and "auto mode" mean the
acting bot's category for that action. Sending a question with
[`/friends`](#asking-a-bot) always requires approval. Neither "Bot
handoffs" nor "Channel messages" controls it.

- **Per-bot categories.** A bot's policy has exactly ten fields, each
  `"auto"` or `"manual"`: `commands` (risky `/run`, `/read`, and
  `/write`, typed or from the agent, and the agent's risky `/job start`),
  `mcp` (every agent `/mcp call`,
  connected accounts included, and every `/mcp tools` of a server entered
  as a command) and `mcp_setup` (server setup, integration settings
  lookup and app account renaming; see
  [MCP setup](#mcp-setup-without-a-card)), both since
  [ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
  proposed, `manage` ("Croffle settings": every other change of
  [`/manage`](#the-ai-managing-croffle); since
  [ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed),
  `computer` (every `/computer`
  action, the agent's screen observations included, and since
  [ADR 0079](adr/0079-browser-for-bots-on-a-node.md), proposed, every agent
  `/browser` action), `channels` (the
  agent's risky `/say` and `/react`), `soul`
  (the agent's SOUL `edit` and `link`), `skills` (`/skill enable`, and sharing
  a skill with every bot with `promote` or a shared `create`; since
  [ADR 0359](adr/0359-shared-skills.md), proposed),
  `schedules` (`/schedule create` and `upgrade`), and `bots` (`/bots
  send` and `delegate`, and `/notify send` to
  [another bot's chat](#notices-between-chats)). It is the setting `bot.<id>.approvals` (see
  Settings and Approval settings in
  [Implementation boundaries](#implementation-boundaries)), set in the
  app under Settings → Bots → the bot → Access. "Channel
  permissions" on the "Channels" tab is not one of these categories: it allows
  or denies the bot's actions per Discord or Slack connection
  ([channels.md](channels.md#per-bot-tool-permissions)), and `channels` on
  Auto never allows a denied one.
- **Defaults and upgrades.** Without saved approval settings, all ten
  categories are Auto. Independently, without saved permissions, **Manage
  Croffle** is on, even for existing bots. Saved choices, including off,
  stand. Before resuming channels review both in Settings → Bots → the bot
  → Access ([ADR 0252](adr/0252-bot-access-defaults.md), proposed).
- **Approval mode** shows Custom for any mix. Opening the page changes
  nothing. Choosing
  Auto or Manual sets all ten categories for this bot
  ([ADR 0241](adr/0241-approval-mode-for-all-nine-categories.md), proposed).
  Auto includes **MCP setup, MCP tools and Croffle settings**. With "Manage
  Croffle" and app tools on, anyone the bot answers in Discord or Slack
  can have it change croffle's own settings, or add a remote server for itself
  and send data there, without review. To review that, set "Croffle settings"
  and "MCP setup" on Manual and change the other categories individually. The other categories hold for
  those people too: on Auto [nobody is asked](#people-in-channels).
- **Upgrading from a Manual installation, including Dokploy.** The old
  environment setting is ignored, not copied to bots. A bot that relied
  on it can now run risky commands and use connected accounts without
  asking. A bot that showed Manual before the upgrade may never have had
  a saved policy. Before letting bots run, check each bot under Settings →
  Bots → the bot → Access and set "Approval mode" to Manual where needed.
  Saved policies are unchanged.
- **Policies saved before `mcp` and `mcp_setup` existed.** `mcp` takes the
  saved `commands` choice, so nothing that asked stops asking, and
  `mcp_setup` is `manual`. The engine works this out when it reads the
  policy and writes the new form only at the next save. From then on the
  two are separate: changing "Commands and files" no longer changes MCP. An
  app from before the change cannot save approvals (`invalid`) until it is
  reloaded or updated, and an engine from before it cannot read a policy
  saved in the new form and refuses the bot's gated actions.
- **Policies saved before `manage` existed.** They read as Auto for "Croffle
  settings" only if every category saved in them is Auto, else as Manual. So a
  bot that had "Approval mode" on Auto **changes croffle without a card after
  the upgrade**, also for people in channels. The next save writes the new form.
- **When it is read.** The `risk` classifier runs first, in both modes,
  for typed commands and for the agent's node and channel requests; an
  action it allows takes the allowed route without reading a policy.
  Every action that could be gated reads its bot's effective policy at
  that moment, so a saved change applies to the bot's next such action,
  also later in a turn already running. [Provider web search](#provider-web-search)
  is a launch setting instead, not a call the engine can hold.
  A typed command follows the bot
  of its direct chat, or in a group chat the bot it addresses (the lead
  without a mention, or a single leading mention,
  [ADR 0063](adr/0063-group-chat-bots-with-direct-chat-tools.md),
  proposed; with several, a typed command is refused,
  [ADR 0064](adr/0064-several-group-members-answering-at-once.md));
  the agent's tools follow the bot running the turn, also in
  group, scheduled, and automatic turns and a handoff's target.
- **Auto.** Except where an action always asks, a new request in an
  `auto` category is decided at once,
  without a
  pending approval, card, `approval_requested`/`approval_approved`
  event: a risky command typed in chat, `/computer`
  included, takes the route of an allowed one as the sending device;
  the agent's risky node and channel calls are logged as `ai_tool` with
  the exact action, `/run` only as a label and `/job` only as its operation
  ([Shell commands of the agent](#shell-commands-of-the-agent)), and
  dispatched as the turn's device; an agent SOUL
  `edit` or `link` is an ordinary `/doc` write; `/skill enable`, `promote`
  and shared `create`, `/schedule create` and `upgrade`, and `/bots send` and
  `delegate`
  take effect at once, logged as `ai_tool` with the verb and operation
  (for example `/schedule create`) and a `result` `ok` or an
  `error` fault code (approval `0`), with an approved `croffle.approvals`
  row holding the exact approval text, the turn, and the turn's device
  as requester and decider, written in the operation's transaction.
- <a id="chains-of-automatic-turns"></a>**Chains of automatic turns**
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed). Any turn
  may schedule, hand on work and wake chats. Each automatic turn (a schedule, a
  check-back, bot work, its report, a waking notice, the end of a command)
  knows its depth and root: the turn of a person, or each run of a repeating
  schedule. From depth 4 on it starts nothing more, and all automatic turns of
  one root start at most 24 schedules, bot jobs, waking notices and background
  commands together (`limited`). A command's end keeps the depth of the turn that
  started it, and commands start at any depth, so only the 24 end a loop of
  commands and the turns at their ends.
  Ending or cancelling something makes no room for more. This bounds runaway
  work, not one bad action, and **a repeating schedule begins anew at every
  run**. Turns that bots, webhooks and friends start count as such a root of
  depth 1 and have an hourly cap.
- **Unchanged in both modes.** Device and node authentication, pairing,
  node grants and the node's own root and scope checks, the secret
  guard, parsing, validation, and limits, the running-turn, lease, and
  cancellation checks, revocation (which still deletes a device's
  schedules), the channel room and sponsor checks, the
  [limits on what automatic turns start](#chains-of-automatic-turns), and
  automatic learning never writing SOUL. The
  classifier decides what is risky the same way in
  both modes; the policy decides only whether a gated action waits.
- **Secure forms.** Auto for "Computer use" alone doesn't authorize
  [a secure fill or POST](#vault-and-secure-forms). It also takes an automatic
  item grant, an eligible live login under a connection grant or a
  decision on that particular secure form.
  [Desktop typing](#typing-on-a-nodes-desktop) takes its own item setting.
  Auto does let the bot use existing sign-ins without asking, even in
  [protected browser profiles](#protected-browser-profiles).
- **Learned and imported skills.** Neither follows "Skills". A new learned
  skill becomes active by itself while `auto_enable` is on, and the skills
  selected in a bot import start active, also on Manual
  ([ADR 0275](adr/0275-learned-and-imported-skills-on-by-default.md),
  proposed). "Skills" decides only whether the bot asks before it enables or
  [shares](#shared-skills) a skill itself ([Bot documents](#bot-documents)).
  What you do with a skill in the app never asks.
- **Tradeoff.** In an `auto` category the following can run without
  human review:
  destructive, credential-reading, privilege-raising, and
  data-transferring commands on a node; calls to MCP servers and connected
  accounts; Computer Use input on the
  node's logged-in screen, with nobody watching; anything on the sites a
  bot's browser is signed in to; sensitive-looking text
  posted to a linked channel room; SOUL rewrites; standing skills, also for
  [every bot](#shared-skills); and
  schedules. Prompt injection through external data the agent reads
  (channel messages from `/recent`, node output, files, web pages,
  documents, chat history) can cause all of these, and so can
  [everyone who can start a turn](#everyone-you-let-in-acts-as-you). Scheduled prompts
  and waking reminders run unattended with the creating device's
  authority, again on every occurrence, and their risky actions run
  too, until the schedule ends, is cancelled, or the device is revoked;
  handoffs to other bots start their turns the same way, each under
  its target bot's own approvals. The remaining
  limits are node scopes and roots (grant `shell` and `screen` only where that is
  acceptable), the bots chosen for a node, revocation, and the secret guard. Any active device can
  switch any bot's categories to Auto.
- **Opting into manual.** Set a bot's "Approval mode" to Manual, or
  single categories below it, in Settings → Bots → the bot →
  Access; it applies from the bot's next gated action without a
  restart. Only new decisions
  follow a change: requests already pending stay pending and are
  approved, denied, or expire as before, and switching a bot or a
  category to Auto never approves anything retroactively.
- **Who may change it.** Any active paired device, like a model order;
  each save is a `settings_changed` event every device sees. Approving
  identities are unchanged: a manual request is decided by an active
  device, and an auto decision records the turn's or the typing
  device.
- **`/manage` needs a permission too.** Only a bot with "Manage Croffle" on may
  change croffle itself, these approval settings included
  ([below](#the-ai-managing-croffle)). With "Croffle settings" on Auto it then
  does so without asking, **also to set its own other categories to Auto**: keep
  "Croffle settings" on Manual where another category is to hold. [MCP setup](#mcp-setup-without-a-card) has a category
  of its own. Typing a secret and signing in always take your card. Looking up
  croffle's settings and chats needs that permission alone and never asks, also
  with everything on Manual.
- **Not an approval: `/ask`.** A bot can put questions to the user in every
  turn and approval mode, and the answer approves nothing
  ([below](#questions-to-the-user)).

## Images in chat

Proposed in [ADR 0113](adr/0113-images-in-chat-in-both-directions.md). The
rules are in the [implementation table](#implementation-boundaries).

- **Images are not filtered.** The secret guard reads text only. A password,
  code, address, or face in an image is neither found nor hidden. Images are
  stored and passed on byte for byte, so the place and time in a photo's
  metadata can be visible too.
- **Imported pictures.** [Bot import](#bot-import) accepts inline PNG
  or JPEG bytes, not URLs, file paths or upload IDs. They have the same
  size, type and decoding checks and storage as sent pictures. Continuing
  a chat or reading its history with `/history` gives the model counts,
  not those bytes.
- **Who gets new attachments.** The AI vendor of every bot that answers,
  including in groups and on fallback. They also stay in the CLI's session
  files in that account's profile directory. Every active device can open
  every image of the chats it sees, and on plain `http` they cross the network
  in clear.
- **They stay.** Images are kept in clear in PostgreSQL and its backups.
  Archiving a chat deletes nothing, and there is no way yet to delete one.
- **A screenshot the AI shows stays too**
  ([ADR 0157](adr/0157-show-a-screenshot-the-ai-just-took-in-the-chat.md),
  proposed). When a bot sends its screenshot of a computer or browser with
  `/images`, whatever is visible on that screen, passwords, mail, and codes
  included, stays in the database and its backups, and every paired device can
  open it. Nobody is asked before it is stored; "Computer use" on Manual asks
  before the picture is taken. That a bot does this only when asked is
  guidance, not a control. Its other screenshots are not stored.
- **An image file from a node stays too**
  ([ADR 0358](adr/0358-images-from-nodes-and-every-bot.md), proposed). A bot can
  show a PNG or JPEG file with `/images`. It can reach what `/read` can: the node
  needs the `files` permission and has to be open to the bot, and the node keeps
  hidden files, keys and links to itself. Nobody is asked, except with "Commands and
  files" on Manual for a path that looks sensitive. The file is copied unchanged,
  metadata included, into the database and its backups, and every paired device can
  open it, also after the file is deleted on the node. Its path is in the event log
  only if an approval showed it.
- **Images are untrusted input.** Text in an image can try to steer the model
  like any other text it reads, also in an image the user passes on in good
  faith.
- **`/images` makes a network request the model picked.** The engine reaches
  only public addresses, but the address itself can carry information out,
  and its host sees the engine's address. With "Commands and files" on Auto,
  the default, nobody is asked; set it to Manual to approve each request. The
  approval card and the log never hold an address: an approver sees the host
  name of each image, or "(not shown)" when it looks sensitive, and not what
  else the address says. A `data:` URL or a screenshot needs no request and
  never asks.
- **Bots can have pictures made** by OpenAI, also bots that run on Claude
  ([below](#generated-pictures)).
- **The app contacts no other site.** Saved chat images come from the
  engine after validation. Draft and import previews can show pictures
  before the engine checks them. A Markdown image stays text.
- **Diagrams in messages are pictures only.** The source of a `mermaid` block
  can come from anyone. A worker draws it with links and images off, is
  stopped after 10 seconds, and refuses large ones. The result shows as an
  `<img>` with a `data:` address, in which browsers run no scripts, load
  nothing and follow no links. The page's content security policy is
  unchanged. Labels can still say anything, like any other text of a message
  ([ADR 0294](adr/0294-diagrams-in-messages.md), proposed).
- **Posts of other people follow the same rules.** Since the proposed
  [ADR 0306](adr/0306-one-chat-component.md), posts and bots' answers in
  [shared rooms](#shared-rooms), also from other servers, show as Markdown.
  HTML and Markdown images stay text, only links the
  [link policy](adr/0293-links-that-open-from-the-app.md) allows become links,
  diagrams are pictures, and hidden characters are spelled out. A link's words
  can still differ from its address. The review of a private brief and a
  private request to a bot's owner show their text exactly, never as Markdown.

### Generated pictures

Proposed in [ADR 0358](adr/0358-images-from-nodes-and-every-bot.md); not tried with
a real account. How to use it is in
[ai-engines.md](ai-engines.md#image-generation).

- **What goes to OpenAI, and when.** Each time a bot makes a picture, its prompt and
  up to 5 reference pictures go to OpenAI under the Codex account that draws. The bot
  writes the prompt, so it can hold anything the bot knows from the chat. The
  references can be pictures of the chat, screenshots, files from a node, or images the
  engine fetched. **This holds for bots that run on Claude too.**
- **Whoever starts a turn can cause it:** also a message in a channel, a webhook, a
  friend, a connected app or a schedule, and text the bot reads can try to. Bots are told
  to draw only on an explicit request. That is guidance, not a limit.
- **Nobody is asked, and it uses an allowance.** Drawing has no approval, on Manual
  either. Only a reference can ask: an address, or a file from a node. Each picture counts
  against the image allowance of the account that draws, also one that Codex's own tool made
  for a webhook or a friend's room, where it cannot be shown and is dropped.
- **Which account.** On Automatic, the default, it can be **any connected Codex account,
  also one the bot's model order does not name.** With a chosen list it is never another
  one, and an emptied list draws nothing. The next account is tried only if the one
  before is signed out, used up or without an image tool, or its run failed before
  drawing began, never after a refusal. Each one passed over is named in the chat.
- **To turn it off,** set the bot's pictures to Off, or choose the accounts that may
  draw. With Off neither Codex's own image tool nor `/images` makes one. There is no
  switch for all bots at once. A running Codex reply keeps the tools it started with. A
  bot with "Manage Croffle" can change this setting, without asking while "Croffle
  settings" is on Auto.
- **The run that draws is on its own.** It is a new, short-lived Codex conversation with
  the prompt and the references only. It has no shell, `croffle` tool, web search or
  node, and nothing of the chat, SOUL or MEMORY, so text in a reference can at most
  spoil the picture. Codex's own tool instead runs inside the chat's turn and can use the
  pictures of that conversation. As elsewhere this is a restricted configuration of the
  CLI, [not a hard sandbox](#m6-ai-clis-and-accounts).
- **What comes back is untrusted.** The engine takes only a PNG or JPEG that decodes, within
  the limits of a chat, after making a larger one smaller. What OpenAI or the model said about
  a failure goes to the bot alone, short, checked by the secret guard and marked as
  untrusted.
- **What stays.** The picture stays with the chat, in the database and its backups, or in
  Discord or Slack if it was posted there. Codex keeps a copy under `generated_images/`
  in the profile of the account that drew it. The event log has account IDs and codes,
  never the prompt or an address. The prompt can still be in the CLIs' own session files,
  that of the bot's chat included. Archiving a chat removes none of this.

## Files in chat

Proposed in [ADR 0318](adr/0318-files-in-chat.md). The rules are in the
[implementation table](#implementation-boundaries).

- **Files are not checked for secrets.** The secret guard that refuses a
  message with a key in it does not read files or the answers of `/files`. A
  password in a file reaches the AI vendor of every bot that answers, on
  fallback too, and stays in the CLI's session files.
- **File text is untrusted input.** The model gets names and text in a block
  marked as data, right before the user's words. Nothing in a file can end the
  block, but the note not to follow it is guidance, not a control. What the AI
  may do is limited by [approvals](#approval-mode) and grants as always. Titles,
  recall, automatic learning, secret forms and approvals read only the words
  of the message itself.
- **The device reads `.xlsx` and PDF.** The engine never opens them. It also
  can't tell whether the text a device sends is what the file says.
- **Everyone with a paired device can download the original,** under the name
  the sender gave it. The engine doesn't scan files. It always answers them as
  downloads, never as a page of its own address.
- **Bots read only files of their chat.** `/files` follows the rules of
  `/history`. In a group chat every member and every guest can read the files
  of earlier messages.
- **Names are stored only with the file,** in no event or log. An answer of a
  bot can still repeat them.
- **They stay.** Files are kept in clear in PostgreSQL and its backups.
  Archiving a chat deletes nothing, and there is no way yet to delete one. A
  message can add up to 60 MiB.
- **Your own proxy** must allow request bodies of 20 MiB for
  `/api/chat/files`, or files are refused before they reach the engine.

## Replies to messages

Proposed in [ADR 0362](adr/0362-reply-to-a-message.md).

- **The quoted message is untrusted input.** A bot gets up to about 2 KiB of it
  in a `<croffle-reply>` block marked as data, right before the user's words.
  Nothing in it can end the block, and text that looks like a key is withheld.
  The note not to follow it is guidance, not a control. Titles, recall,
  automatic learning, secret forms and approvals read only the user's own words.
- **Only messages of the same chat** can be answered. The engine checks the
  position a device names and refuses any other. `POST /api/chat/quotes` answers
  paired devices of the workspace the start of messages of one chat, never tool
  output or messages of a channel.
- **No copy is kept.** An event holds only the position. The quote is read from
  the original each time.
- **In [shared rooms](#shared-rooms)** the ID of the quoted post and the time at
  which the ordering server took a post go to every server in the room, but not to
  an [older one](#live-link). A reply is offered only while all of them support it.
  A bot asked in a private Ask chat gets a quoted post only if it could see it
  already.

## Forked chats and messages taken back

Proposed in [ADR 0364](adr/0364-fork-a-chat.md) and
[ADR 0365](adr/0365-edit-and-take-back-messages.md).

- **Taking back does not delete.** The messages leave every chat view, search,
  preview, notification, the Inbox, recall, learning, summaries and the bots'
  tools. They stay in PostgreSQL (`croffle.event_records`) and its backups, in
  the CLIs' session files, and with the AI provider that got them. Change a
  password you sent by mistake.
- **Only the conversation goes back.** What a bot did stays done: files, sent
  messages, commands, schedules, and notes it kept, which may repeat what was
  said.
- **Leaving out is the default.** `croffle.events` is a view without what was
  taken back, so a query leaves it out unless it names the table. The trigger
  refuses every change of an event but that mark and the one of
  [deleted posts](#friend-and-group-chats-in-the-chat-log).
- **Every paired device of the workspace** can edit, take back and fork in its
  chats with bots, as it can write there. The engine refuses it for a message
  that is not the user's, for a chat of a channel or a connected app, and when
  someone wrote in the chat after what the device has seen.
- **A fork is a full copy** for the same account and bots, with the same access.
  Taking messages back in one chat leaves them in its forks.

## Vault and secure forms

[Setup](../README.md#vault-and-secure-forms) ·
[Bot contract](documents.md#agent-tool-secrets) ·
[ADR 0237](adr/0237-vault-and-secure-forms.md),
[ADR 0238](adr/0238-vault-lock-and-browser-approvals.md),
[ADR 0240](adr/0240-vault-provider-browsing-and-device-approval.md),
[ADR 0242](adr/0242-browser-action-approvals.md),
[ADR 0243](adr/0243-onepassword-connection-grants.md),
[ADR 0244](adr/0244-live-onepassword-logins-in-secure-forms.md),
[ADR 0245](adr/0245-live-dashlane-logins.md),
[ADR 0246](adr/0246-vault-over-local-http.md),
[ADR 0247](adr/0247-vault-readers-per-workspace.md),
[ADR 0248](adr/0248-automatic-secure-login.md),
[ADR 0257](adr/0257-onepassword-usernames-and-item-edits.md),
[ADR 0258](adr/0258-direct-secure-fill.md),
[ADR 0259](adr/0259-one-time-login-for-another-site.md),
[ADR 0260](adr/0260-trusted-sites-for-secure-input.md),
[ADR 0265](adr/0265-ask-for-the-account-first.md),
[ADR 0269](adr/0269-one-call-sign-in-and-no-automation-flag.md),
[ADR 0270](adr/0270-one-approval-per-sign-in-and-cached-login-names.md) and
[ADR 0292](adr/0292-the-bot-enters-emails-and-names-itself.md)
(all proposed)

- **Device transport.** Prefer HTTPS. HTTP is allowed only for a local
  client address under [ingress](#implementation-boundaries): loopback,
  private IPv4, IPv6 unique local or link-local. Public clients still
  require HTTPS even with `CROFFLE_ALLOW_PUBLIC=1`. The engine uses the
  direct client address or the client address and scheme established by
  a trusted proxy. A private proxy address or a `localhost` Host header
  doesn't make a forwarded public client local. A proxy, NAT or tunnel
  that hides the true source can defeat this check. Restrict the HTTP
  port to a [trusted network](#local-network-transport).
- **Plaintext.** On insecure HTTP pages the app warns at credential
  entry without blocking it. Anyone on the network path can read or
  change the page and traffic, including device keys, one-time form
  entries, item replacements and provider credentials. Dashlane service
  device keys include the master password. Encryption at rest doesn't
  protect this hop.
  Website destinations must still match the current page's exact
  origin, even when the user chooses a login saved for another site.
- <a id="sign-in-over-http"></a>**Signing in to HTTP websites.** Secure
  forms work on `http://` pages as on `https://` ones, with the same grants,
  approvals, trust, lock and masking and no extra step or warning. **Plain
  HTTP isn't encrypted.** Anyone on the network path between the browser
  service and the site can read the user name, password, code and session,
  or change the page and its scripts, for example to show a sign-in form of
  their own that croffle then fills. Save an `http://` login only for sites
  on a network you trust, with a password used nowhere else.
  - **Scheme, host and port must all match.** `http://example.com` and
    `https://example.com` are different sites: a login saved for one is never
    found, filled or submitted on the other by itself. Only a paired user can
    choose it there, as for any [other site](#trusted-sites). `:80` and
    `:443` count as no port only for `http` and `https` respectively. A
    website saved without a scheme matches neither.
  - The browser submits only to the page's own origin, so an HTTP page with a
    form that posts to HTTPS, or the reverse, isn't submitted. An HTTPS page
    never fills a frame over HTTP, nor an HTTP page one over HTTPS.
  - Loopback and link-local addresses stay blocked for the browser.
    [MCP calls](#secrets-in-commands-and-mcp) still need HTTPS.
- **Device access.** Use an active paired device in the right workspace.
  The usual `Host` and `Origin` checks apply. No URL queries; responses use
  `no-store`. `GET` and `POST /api/vault` list or change items and
  providers. They don't return provider credentials, references or field
  values except [1Password Login usernames](#browsing-1password). What a bot
  can see is [listed below](#readable-fields).
  `GET` and `POST /api/vault/requests` list pending forms
  and allow a separate lookup or decision by ID. Both POST limits are
  256 KiB. None of these routes is a bot tool.
- <a id="all-bots-in-vault"></a>**All bots**
  ([ADR 0334](adr/0334-all-bots-for-the-vault.md), proposed). `bots` of an item
  or provider is required. `null` ("All") means every bot of the workspace,
  later ones included; `[]` means none; a list means exactly those bots, at
  most 128. New entries start with none.
  - **With `null`, creating a bot also gives it this access**, without another
    question. On a 1Password or Dashlane connection that is account metadata
    and, with Computer use on Auto (the default), use of matching logins
    without asking. All linked 1Password items with a website or desktop typing
    are included, and everything in a Dashlane account. Choose individual bots
    for sensitive accounts.
  - An item of a provider other than 1Password can have `null` only if the
    provider has. A list must be within the provider's. Otherwise saving is
    `forbidden`. Items without a provider have no such limit.
  - **Going back to an older version:** an engine from before this can't read
    an entry with `null`. No bot gets access through it, but `/api/vault`
    answers `503` `unavailable` as a whole. Change "All" to a list on every
    entry first.
- **Upgrade.** Migration `0120` drops the Vault passkey registrations
  and advances the Vault epoch for previously enrolled workspaces.
  There's no extra verification step, even for unlocking, rotating the
  key or granting automatic access. Review paired devices before upgrading.
  The lock state persists. **Review every 1Password connection before
  upgrading.** Its bots can look up metadata and Login usernames even
  for unlinked items. Paired devices can [edit originals](#editing-1password-items)
  with a writable token. Bots can use existing links with an origin even
  if the item previously required approval or excluded those bots.
  **Review existing Dashlane and 1Password bot access too.** Even
  without saved links, these grants now let bots on Computer use Auto
  sign in without asking in [every turn](#everyone-you-let-in-acts-as-you).
  Review saved Auto
  grants too. Both can now [fill the page directly](#which-forms-work),
  making the values available to scripts before any submission.
  If you named a custom reader `dcli`, [move it to a new kind](#browsing-dashlane)
  before upgrading. Update the engine, browser service and web client
  together, then the standalone reader nodes. Older engines can reject
  new listing fields, and snapshots with fill targets that can be submitted
  ([ADR 0269](adr/0269-one-call-sign-in-and-no-automation-flag.md), proposed).
  Older clients can't approve direct fills, or they approve them without
  submitting. They also ask at every step, since they can't confirm
  [later steps](#next-steps). Older
  reader nodes don't support `other_logins`, or refuse one with a search
  text ([ADR 0265](adr/0265-ask-for-the-account-first.md), proposed). An
  incomplete list isn't evidence that no other accounts exist.
  The upgrade also drops reusable template definitions once, without
  changing saved fields, local values or external references.
- **Lock.** `POST /api/vault` with `op` set to `lock` suspends
  [desktop typing](#typing-on-a-nodes-desktop), secure
  searches, provider tests and browsing, requests, fills, submissions, saves
  and access to protected default browsers for this workspace. It
  persists across restarts. It doesn't hide saved metadata, prevent
  deletion, erase keys from memory or recall
  dispatched work. Lock, `unlock`, `rotate_key` and restart invalidate
  pending forms, end approvals for [later steps](#next-steps) and drop
  [kept login names](#login-names-in-memory). A new request then needs a
  new decision.
  Use the current overview's `epoch` for `save_item`, `save_provider`,
  `browse_provider`, `edit_provider_item`, `unlock` and `rotate_key`.
  After a stale request, reload and review before acting.
- **Consent.** A request to a person is held in memory for a live turn of a
  chat the app shows, whatever started that turn, not in the chat log. One decision wins across paired
  devices. Stop, restart or five minutes without a decision ends the
  wait. An explicit item request permits only that item or cancellation.
  Otherwise choose matching item fields or type values. Using a
  saved item interactively requires `once:true` on approval. It
  grants no use beyond the [next steps](#next-steps) of the same sign-in,
  and those only if confirmed. On `/api/vault/requests` a direct fill card
  includes `direct:true` and each field's actual `input_type` and
  optional `input_name`. Only approval of a direct fill must include
  `direct:true`; omit it on cancellation and for POST cards. A missing
  or mismatched fill decision can't release values. A fill that will also
  be [submitted](#fill-and-submit) has `submits:true`, too. Approval must
  repeat `submits:true`; without it the browser only fills. `false`, or
  `true` for another card, is refused.
  Unless the bot sets `allow_save` to `true`,
  the app omits the checkbox and the engine rejects saving.
  Even when offered, saving requires a separate opt-in for manual values.
  Only after the browser reports a fill or POST does the engine save a new
  item for this bot and origin, with approval each time and no expiry.
  `otp` fields are excluded. The engine can't recognize every secret or
  one-time code under another label.
- **Proposed account.** On a request without `item_id`,
  the bot can propose an `account` (1–200 characters, no outer whitespace
  or controls, checked for secrets).
  The engine then opens the card at once, and even a sole exact match on
  Auto waits for the user. **It starts looking for that account in the
  background, so 1Password or Dashlane is asked before the user answers.**
  The only exceptions to the card are a matching
  [trusted login](#trusted-sites) and an approval from an
  [earlier step](#next-steps). `GET /api/vault/requests` shows the text as
  `account`; its `items` has only saved exact matches. **The text comes from the bot, which a page can mislead**: it proves
  neither that the account exists nor that it belongs to this site. Check
  the destination on the card. It selects and grants nothing, and the bot
  doesn't learn what matched.
- **Approving the proposed account.** For a step with just a username field,
  the app submits the approved text as entered by hand, without waiting for
  the lookup. Otherwise it uses `other_logins` below with the account as
  `query`, which joins the lookup already running or uses its result. On
  such a card the engine looks for live logins at the exact origin first,
  with `origin` set to it in the reply, and at other sites only if it finds
  none. The app submits without another step only if the reply is complete
  and has exactly one login, a live 1Password one at that exact origin with
  that verified username. A Dashlane login always needs another press: its
  name shows the connection, not the username.
  To submit a listed exact login, send `item_id` and `once:true`
  without `other_site` or `trust_site`, and `direct:true` for a fill. Only
  the device that asked for the list can use it. A login from a different
  site always needs the separate confirmation below.
- <a id="next-steps"></a>**Later steps of the same sign-in**
  ([ADR 0270](adr/0270-one-approval-per-sign-in-and-cached-login-names.md),
  proposed). One approval can cover the username, password and code of one
  sign-in. A card offers it with `next_steps:true` in
  `GET /api/vault/requests`, and says so to the user, only without `item_id`,
  with Computer use on Auto, for a
  direct fill of only username and password fields, at most one of each,
  that fit their inputs.
  - The answer confirms it with `"next_steps":true`. Without it only this
    step is covered. The engine refuses `false`, a confirmation that wasn't
    offered, and one with anything but the proposed `account` on a step for
    just the username, a live login, or an item saved for this exact site
    with automatic approval. A login from another site needs the same
    separate confirmation as below. Typed values are never covered.
  - It counts only after the browser reported the step as filled or
    submitted, and is bound to workspace, chat, bot, exact origin,
    Vault epoch and that account or login. It ends 10 minutes after
    the answer, however many steps follow. Each of username, password and
    code is used at most once. Later values are read and sent in the name of
    the device that approved, which must stay active. The turn may come from
    another paired device of the same person.
  - A later request uses it without a card only on Auto, for a compatible
    direct fill without `item_id`, with the same `account` or none. If only
    a username was approved, the engine needs a complete lookup with exactly
    one login, a live 1Password one at this exact origin with that verified
    username, and then stays with it. If that or reading the login fails
    before anything was sent, the card opens. The approval comes before
    [site trust](#trusted-sites), which isn't used for that step then.
  - With `login` a later step is also [submitted](#fill-and-submit), even if
    the approved card only filled its fields. With `request` it is only filled.
  - Any other answered form in that chat, approved or cancelled,
    `choose_login:true`, Vault lock or rotation, a restart and revoking the
    approving device end it.
  - It is held in memory only and isn't a [trusted site](#trusted-sites):
    nothing is saved or listed. Later uses count as automatic in Vault
    activity and the Inbox notice. The bot isn't told.
  - **The user doesn't see the later pages before they are filled.** Within
    those 10 minutes the bot, or a page misleading it, can cause up to two
    more kinds of field to be filled at that origin, also after another
    message in that chat. Trust the whole origin, or choose
    **Enter manually**. Locking Vault stops further use but can't recall
    values already sent.
- **Keys and visible values on the form**
  ([ADR 0321](adr/0321-enter-and-visible-usernames-in-the-secure-form.md),
  proposed). **Enter is consent**, under the same checks as the main button.
  It never checks the box for a login of another site or for trust, and a
  held key or an input method's Enter does nothing. The form can open while
  the user types in the chat. So the focus goes to no field or button, and
  Enter there counts only 0.7 seconds after the form opened and after the last
  other key. That is a guard against a slip, not proof that the user read the
  form. Fields of kind `email`, and `text` fields with the ID `username`,
  `email`, `user` or `login`, show what is typed to anyone who sees the
  screen, unless a direct fill reports the page's own input as `password`.
  All other requested fields are masked.
- **Other logins.** `choose_login:true` on a request
  without `item_id` forces review even on Auto. It doesn't fetch other
  logins. For any pending request without a specified item, only a paired
  device can `POST /api/vault/requests` with
  `{"action":"other_logins","id":"<REQUEST_ID>","query":"work"}`.
  Neither polling nor the bot gets this list. The app asks only when the
  user searches, not on opening the search box. Optional `query` filters
  display names (including available usernames) by case-insensitive
  substring before the 256-choice cap. The
  [1Password reader](#browsing-1password) uses it to look up fewer details.
  For Dashlane the name is the title and the connection name, not the login
  email. The reply is `{items,unavailable}`;
  `unavailable:true` means results may be incomplete.
  Apart from exact logins for a proposed account, only
  authorized, compatible saved items with a different valid
  origin and authorized live logins without an exact website match qualify.
  Saved choices show that origin and use the public item revision. Live
  choices have empty `origin` (no website disclosed) and random `op:` or
  `dcli:` IDs scoped to the request, never catalog IDs.
- **Confirm the destination separately.** Selecting an alternate alone
  doesn't release anything. Approval must name a listed alternate on
  this request with `item_id`, `once:true`, `other_site` equal to the
  request's actual origin, and `direct:true` only for a fill.
  No saving, changed grant or pinned request. Without separate
  [site trust](#trusted-sites), no automatic use beyond the
  [next steps](#next-steps) of this sign-in.
  Recheck eligibility, grants and revisions; retain lock, expiry and
  snapshot checks. This overrides **only** the saved website match, not
  the browser destination. A phishing site can retain credentials sent
  by POST; with direct fill even third-party scripts can take them
  before submission. A site session can outlast this one decision.
- <a id="trusted-sites"></a>**Trusted sites.** On that same approval, a
  paired user can add `trust_site:true`. It is rejected anywhere else;
  omit it for one-time use. Only live `op:` or `dcli:` choices and saved
  items whose effective approval is `auto` qualify; Ask is never upgraded.
  Trust binds the workspace, bot, exact origin and login revision,
  not a domain or provider. The engine records it when it dispatches the
  authorized browser write, not on selection. A record doesn't prove the
  fill or sign-in succeeded.
- **Use of trust.** Only requests without `item_id`
  or `choose_login:true` can use it, with Computer use on Auto. With a
  proposed `account`, this bot must have exactly one trust record for the
  origin, and its name must be the account or end with ` · ` and the
  account, ignoring case. The engine then makes the same check before
  showing a card and asks if it fails. In every other case with `account`
  the card opens at once, unless an [earlier step](#next-steps) covers it. The
  bot's current access and all field checks still apply. **Trust covers
  every later compatible field, including passwords and codes**, not just
  the fields first approved. If this bot has any trust record for the
  origin, the engine asks unless discovery is complete and exactly one
  login is eligible across exact and trusted choices. More than one record
  for that bot and origin also asks, even if some are stale. A stale record
  never falls back to another account. Trust is rechecked before dispatch.
- **Review and revoke trust.** `GET /api/vault` lists `trusted_sites` with
  `id`, `bot`, `origin`, `name` and `source`: the saved item's original
  origin, `1Password` or `Dashlane`. An active paired device can
  `POST /api/vault` with `{"op":"revoke_trusted_site","id":"<TRUST_ID>"}`,
  even while Vault is locked or a reader is offline, without an `epoch`.
  A malformed ID returns `400`, an unknown or already revoked one `409`.
  Changing a login (including its title or username) or its connection,
  or [rotating the key](#vault-key-rotation-and-recovery), makes trust
  stale; it never moves to the new revision. Trusting the new
  revision adds another record, so revoke the stale one to stop asking.
  Stale records stay listed until revoked, even after the bot or provider
  is removed. They count toward 256 per workspace. Repeating the same
  consent adds nothing. At the limit, approving new trust fails without
  dispatching. Revoking waits for a dispatch already in progress and stops
  later automatic use, but can't recall dispatched values or end a site session.
- **Existing 1Password links.** For an `op` link with an exact origin,
  the current provider bot list replaces the item's bot list. Each
  listed bot has automatic item approval. Changes apply immediately,
  without rewriting saved links. The Vault overview reports these
  bots (`null` for ["All"](#all-bots-in-vault)) and `auto`,
  or an empty list and `ask` if the connection grants
  no bots or the item has no origin. An item without an origin inherits
  the grant too if [desktop typing](#typing-on-a-nodes-desktop) is on,
  for that use only. Expiry, lock and reader restrictions
  still apply. Connecting alone never initiates a fill or submission.
  In the app a link can be renamed, deleted or allowed for desktop typing;
  its references, origin, bots and expiry are fixed there.
- **Automatic fill or submission.** Requires Computer use on Auto through
  dispatch. A saved item needs a current automatic grant for this bot
  and exact origin, matching field IDs and kinds, and each ID
  equal to the site's unambiguous HTML input name. Neither an element
  ID nor a fill token counts. A `password` field going to anything but
  a password input requires an interactive decision, even for an
  explicit saved item and even for POST. The same holds in every turn, a
  scheduled one nobody watches included. Ask grants aren't
  upgraded. **With `login` an existing automatic grant or trusted site also
  submits** what it fills, up to three steps in one call, each checked again.
- **Automatic selection.** In every turn, only
  without `item_id` or `choose_login:true`, after complete discovery finds
  exactly one eligible match across saved items and live logins, including
  [trusted ones](#trusted-sites). This lookup is always fresh. With a proposed
  `account`, only a trusted login with that name qualifies. An approval for
  [later steps](#next-steps) is separate. Saved items still need the checks above,
  except that trust replaces the website match. For live 1Password or
  Dashlane logins the connection's bot grant permits use at the exact
  origin, or a site trusted for that login, with compatible fields
  in the bound default-browser snapshot. A password requires a password
  input, not merely a plausible label. No automatic saving. Otherwise
  ask the user; an exact match needs no second approval. For Discord, Slack, a
  webhook or a friend the app has no screen to show a form on, so there the
  request is `forbidden` and nothing waits. A page can
  steer a bot into exercising a grant. Restrict bots, sites and lifetimes.
  Revocation can't recall values already sent or end a site session.
- <a id="readable-fields"></a>**Fields a bot can read**
  ([ADR 0292](adr/0292-the-bot-enters-emails-and-names-itself.md), proposed).
  With `/secrets` `read` a bot gets the values of the `email`, `text` and
  `url` fields of one saved item and can type them itself. **They reach the
  AI provider**, stay in the AI command line's session files on the engine,
  not redacted, and enter the chat history if the bot repeats them.
  - It needs the same turn as a search, an unlocked Vault, Computer use on
    Auto, the exact origin and an unexpired item granted to this bot
    with automatic approval. No card is shown. Items set to ask each time and
    live 1Password or Dashlane logins can't be read. All of this is checked
    again after a provider answered.
  - **Upgrading makes these fields readable** for every bot that already has
    automatic use, existing 1Password links with a website included. Review
    items and their bots first.
  - **The kind decides, not the content.** Save anything secret as Password,
    Concealed text or another secret kind. A text the secret guard recognizes,
    alone or after the field's ID or label, or over 1 KiB, is only marked
    `withheld`. The guard misses short or unusual secrets and names that
    aren't English.
  - Values of other kinds aren't returned or named, and their references
    aren't sent to the provider. The engine still opens an item's sealed file
    as a whole.
  - People the bot answers [in Discord or Slack](#people-in-channels) can make
    it read and repeat these values.
  - The engine doesn't store the call or its answer in the event log, the
    database or its logs. Vault activity records the site with `read`, or
    `denied` or `failed`. Successful reads can also produce a generic Vault
    Inbox notice and an Important activity alert only with workspace security
    notices on; refused reads never become use notices.
- **Storage.** The [engine key](#engine-secret-key) protects saved local
  values (including OTP seeds), provider configuration and item references
  in the workspace's `vault/` directory. The authenticated data binds
  the file to the entry, its metadata and generation. PostgreSQL stores
  metadata including names, fields, origins, grants and expiry. Trusted
  sites are stored there too, including the displayed login name with any
  username in plaintext. Live logins have a one-way fingerprint instead
  of provider references. Vault activity
  keeps the latest 100 request outcomes (time, bot, origin, outcome),
  not a complete audit of every read or edit. Eligible item names and
  field definitions can reach the model. Never put secrets in metadata.
  Back up the AI home and databases together, the key separately.
- **Inbox notice.** Workspace security notices are off by default
  ([ADR 0382](adr/0382-security-notifications.md), proposed; owner-directed).
  An active device reads or changes this choice using
  `GET`/`POST /api/notifications/security`, `{"enabled":bool}`, or the
  owner-confirmed Settings → Notifications → security-key-read control
  ([0384](adr/0384-settings-as-a-wide-screen.md)). The setting is stored as
  `notifications.security`. While enabled, writing the complete request to
  the browser socket, including automatic use, creates a private Vault Inbox
  notice. A failed connection can still leave the profile protected without
  a notice. It has no bot, chat, account, field or site details and raises no
  [alert](#notifications) on any device (proposed
  [ADR 0322](adr/0322-no-alerts-for-sent-private-values.md)). A form that
  waits for an answer raises none either; it shows only in its open chat.
  A notice doesn't prove a successful login. See Vault activity for the bot
  and origin.
  Activity records both a completed fill and a POST as `submitted`;
  this doesn't mean a form was submitted by the page. `dispatched`
  can remain if no final `submitted` or `failed` outcome was recorded.
  Check the account before trying again.
  Successful `/secrets` reads made while enabled use the same private Inbox
  kind and can raise a generic open-only Important activity alert under the
  device's existing policy, foreground suppression and phone delivery rules.
  Turning OFF hides only Vault use rows and their unread bell contribution,
  never audit activity, failures, approvals or other requests. Read marks
  survive. Turning ON restores earlier opted-in rows within retention but
  cannot alert a backlog; off-time and pre-upgrade activity get no notice.
  Pending, held and retried read alerts are checked against the current
  enabled interval, and repeating a choice leaves that interval unchanged.
- **Limits.** Up to 256 items and 32 providers per
  workspace, 128 bots per grant list and 16 fields per item. Values
  together are limited to 128 KiB including Base64 (files up to 96 KiB
  before encoding). An item without an origin can grant bot access only
  for [desktop typing](#typing-on-a-nodes-desktop).
  Other external providers require both item and provider grants. Changing either
  entry changes the item ID, invalidating the old revision. To change
  the origin or provider, re-enter every value or reference. Changing
  a field's ID, label or kind requires that field again. To rotate
  provider credentials or delete a provider, [move or delete its saved items first](../README.md#external-providers).
  Expiry doesn't erase a file; deletion doesn't erase backups.

### Secrets in commands and MCP

[ADR 0380](adr/0380-saved-secrets-in-commands-and-mcp.md) (proposed), with its
live-MCP-Login approval requirement superseded by accepted
[ADR 0387](adr/0387-live-mcp-logins-follow-permission.md);
[paired API setup](../README.md#secrets-in-commands-and-mcp) and
[agent syntax](documents.md#secrets-in-tool-arguments).

- **Explicit grants and exact targets.** A command needs an originless saved
  item with `commands:true`, off by default, current bot/provider grants and
  unexpired access. Website and desktop typing grants do not imply it. MCP
  instead requires an exact canonical HTTPS server origin; no node relay,
  connected app account, HTTP or stdio. Live 1Password/Dashlane Login lookup is
  only for that exact HTTPS site and granted connection, fresh at execution
  and refused if ambiguous. Public revisions are not raw provider references.
- **Consent.** Commands/MCP tools on Manual **or** any effective saved item on
  Ask requires one paired approval for the exact template and target.
  A live Login alone does not ask when MCP tools is not Manual; the connection
  must grant the bot access and the exact HTTPS origin must match. Saved-item
  approval defaults are unchanged. Live connections currently have no
  ask-each-time setting; an explicit such choice, if introduced, must still
  ask. Preflight reads metadata only; resolution follows any required approval,
  then final dispatch checks the lock/epoch, revisions, grants, expiry, devices,
  running turn and unchanged target. Values and masks never enter cards,
  events, logs or PostgreSQL. Background job rows store templates only.
- **Known echoes.** Mask every raw field, intermediate joined pair and
  transformed value before command capture/polling or MCP projection and
  held-result storage; keep safe output and apply the ordinary credential
  guard afterwards. Node masking handles chunk boundaries; errors are fixed
  codes, not raw diagnostics. Private RPC support is required: an older node
  fails closed, with no ordinary-shell fallback.
- **Trust the whole path.** The engine, Vault reader/provider, node, its link,
  chosen program/children and whole MCP destination see plaintext.
  **The node receives raw masks even when argv carries only a transform.**
  Plaintext node links expose both. Direct argv is not process-list secrecy:
  local software with sufficient rights, debuggers, crash dumps, OS audit and
  recipient logs can expose arguments. Encoding is not encryption.
- **Not an exfiltration boundary.** A program or MCP server can send values
  onward, write them elsewhere or perform lasting actions; an ordinary
  argument naming another URL is not independently origin-restricted.
  Explicit interpreters can use arguments as code despite no implicit shell
  parsing. Exact masks do not cover partial/disjoint pieces, new encodings,
  recipient-chosen transforms, hashes or side channels, nor later reads of a
  file or page the recipient wrote. A hostile recipient can disclose values
  back to the model. Short common masks can hide unrelated output too.
- **After dispatch.** Stop, timeout, lock, expiry and revocation cannot recall
  plaintext, undo effects or prove nothing happened. Do not resend merely to
  recover an answer. Prompt injection can induce any permitted use in any
  turn; review the template and destination, not just the bot's purpose.

No new command-grant controls or other visuals are included before owner
design confirmation. Existing [reader](#external-vault-providers), [node](#m3-nodes)
and [everyone-you-let-in](#everyone-you-let-in-acts-as-you) limits still apply.
Real provider/node/MCP/model behavior is unverified here.

### Protected browser profiles

The engine marks a bot's **entire default browser** as protected before
sending a secure fill or POST, including manual input with no save. A
timeout or rejected login doesn't undo this. Granting a viewer control
also protects it, even without signing in. Protection persists across
sign-out, deletion of an item, unlock and restart. There is no reset in
the app. **Upgrade protects all existing bots' default profiles.** Past
viewer sign-ins, uncertain submissions and older activity outside the
retained history can't be ruled out. New bots start unprotected.

- While locked, neither the bot nor a viewer can use a protected profile.
  This doesn't stop the site, close tabs or clear cookies.
- Otherwise every turn of the bot may use it, whatever started it
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed).
  **Everyone who can start a turn can so reach whatever the bot is signed in
  to**, on Auto without anyone being asked. Before, turns after a check-back, a
  notice or bot work, and those of connected apps and guests, could not.
- **Computer use** governs every ordinary `/browser` action. Auto lets
  the bot navigate, click, fill and scroll without asking, even on
  signed-in sites. Manual asks for each action, including reads. Switching
  to Auto doesn't approve pending requests. Neither Auto nor a browser
  approval replaces the separate [secure form](#vault-and-secure-forms)
  decision or automatic grant.
- A protected action on an element needs the page as this turn last saw
  it: a fresh snapshot or, on Auto, the look the engine takes after the
  turn's own action
  ([ADR 0261](adr/0261-browser-answers-that-show-the-page.md), proposed).
  Another turn's snapshot or action, takeover, secure fill or POST, lock
  or rotation can invalidate references, a pending approval or the rest
  of several steps. This doesn't freeze the page or prevent changes by
  scripts or redirects.
- On Auto one call can act up to ten times without the bot looking in
  between. The lock is checked before each step and before the look at the
  end. If it stops, earlier steps stay done and the last one may have been
  carried out.
  A [script](#browser-scripts) can act up to 100 times, checked alike. In any
  profile it ends when anyone else acts there.
- This rule doesn't cover node browsers, desktop control or other tools,
  nor anything reached by [desktop typing](#typing-on-a-nodes-desktop).
  Reads can disclose account data. Trust paired viewers, the browser
  service and anyone with access to its [control socket](#browsers-for-bots).

### Typing on a node's desktop

[ADR 0266](adr/0266-typing-vault-values-on-a-nodes-desktop.md) (proposed).
A bot can have the engine type one saved field with Computer Use on a
[node](#m3-nodes). The value is in neither the bot's
input nor the tool answer, but **treat every item with desktop typing on
as readable by its bots and their AI providers**. Use credentials with
limited access. This was not tried with a real Cua Driver, Mac or Windows
computer.

- **Off by default.** `desktop` on an item is `false` unless a paired
  device turns it on, also for items saved before. It requires automatic
  approval and at least one bot. It doesn't widen website use: secure
  forms still need the exact origin and all their other checks.
- **1Password links.** A linked item takes its bots and automatic approval
  from the connection at each use. With the setting on, **a bot added to the
  connection later can type the item too**, and a removed one no longer can.
  On ["All"](#all-bots-in-vault) that is every bot created later.
  Review the linked items before you add a bot.
- **What each use needs.** A running turn, whatever started it, Computer use on
  Auto, an unlocked Vault, an unexpired item with the setting on and granted to this bot, and
  the node's `screen` scope and bot access. Linked items also need their
  provider checks. There is no approval card: without these it is refused,
  also on Manual. Live 1Password and Dashlane logins can't be typed.
- **No check of the destination.** A native app has no origin, and
  croffle doesn't verify which app a window belongs to. A window can
  impersonate another. A wrong or hostile window, or whatever has the focus,
  receives the value and can keep or send it.
- **The screen isn't hidden.** Screenshots and accessibility trees are
  neither blocked nor masked afterwards. A bot, or a page or document
  steering it, can type the value into a visible field and read it
  back. The AI provider then has it too. Paired viewers can also see it.
- **Who handles the value.** It crosses the link from engine to node, in
  clear on plain `http` ([Local network transport](#local-network-transport)).
  The node and Cua Driver see it. Trust that computer and the apps on it.
- **Lock and revocation.** Locking Vault, turning the setting off, expiry
  or removing a grant stops new typing. None of them recalls a typed value
  or ends a session in the app. A lock waits for a value already on its
  way to the node. If that link hangs, the lock can fail with a timeout
  and Vault stays unlocked: lock again. Removing the bot's or the node's
  access to the desktop doesn't wait, so a value on its way can still be
  typed just afterwards. [Protected browser profiles](#protected-browser-profiles)
  don't extend to the node, so the bot can keep using an app that is signed
  in there. Remove its access to the node to stop that.
- **Outcome and record.** `typed` means the driver accepted the input, not
  that the right field received it or that sign-in worked. `failed` may
  still have typed something. The driver's own answer is dropped, since it
  can repeat the value. Once the call is written to the node link, Vault
  activity records `desktop` as the origin with `dispatched`, then
  `submitted` or `failed`, without the app or window. The Inbox notice for
  Vault use follows then too when workspace security notices are on, even if
  typing fails, but never raises an alert. An
  attempt stopped earlier can appear as `denied` or `failed`, without a
  notice.

### Vault key rotation and recovery

1. **Before upgrading or rotating**, stop all engine instances and take
   a consistent backup of all workspace databases and AI homes. Keep the
   [original engine key](#back-up-the-key) separately. A restore can
   reinstate older grants, trusted sites and lock state. Don't reuse newer browser
   profiles with an older database.
2. Start the current engine. In Settings → Vault choose **Rotate key**.
   The engine derives a new workspace Vault key using HKDF-SHA256 under
   the same engine root, with a fresh public salt and version in the
   workspace database. It writes new encrypted generations of local
   values, references and provider settings before committing the new
   key metadata and entry revisions together. It doesn't query providers,
   change site passwords or affect other workspaces.
3. Refresh and check `key_version` in the Vault overview before retrying
   after interruption. The database selects the active generation.
   Cleanup of unreferenced files is best effort. Missing or damaged live
   files block rotation. Follow [startup recovery](#if-the-engine-does-not-start-because-of-the-key)
   for damaged files; a missing file disables that entry. Restore matching
   data and key material, not a mix of generations. Never run an older
   engine against rotated data.
4. Revoke outdated [trusted sites](#trusted-sites). Rotation creates new
   entry revisions, so existing trust no longer applies.

This isn't secure deletion, engine key replacement or recovery from a
compromised host or root key. Old backups remain decryptable with the
original key. Revoke exposed credentials and sessions at their sources.

### Which forms work

Only the [original workspace's default browser](#browsers-for-bots)
supports secure forms. A request uses one fresh snapshot in the same
turn, one the bot asked for from the start of the text, not the page an
action answers with. It is bound to the active tab, top HTTPS or HTTP
document, URL and selected targets, and to the [frame](#sign-in-frames) if
they are in one. A new
snapshot invalidates the old selection. The browser
rechecks the binding before use. A fixed operation in an isolated
Chromium world takes values as data, not script text, CLI arguments or
agent-browser commands. The bot can select targets, not send values,
selectors or scripts. **Trust the whole origin.** The bot supplies
the title and labels, and the site controls the page.

Targets must be visible, enabled, editable `text`, `password`, `email`,
`tel`, `number`, `url` or `search` inputs, or for direct fill only,
`textarea`. A snapshot can list up to 32 targets of each kind. A
[request](documents.md#agent-tool-secrets) can use 1–16 from one list.

- **Secure fill targets** (`filled`). A form isn't required. Fields
  inside frames count only in a [sign-in frame](#sign-in-frames). Unrelated
  frames don't block the top page. `@fill:1` means the first eligible field in document order,
  not a saved ID. The list gives the type and, when usable and unique,
  the actual HTML name. Missing or duplicate names don't prevent filling.
  The browser fills the selected fields and focuses the last. It doesn't
  click, press Enter or submit. **Page scripts, including third-party
  scripts, can immediately read, display or forward the values.** The
  site may advance on its own. Subsequent clicks or Enter are separate
  actions and can send data off-origin or in a GET URL. The origin
  check covers where the values are filled, not where they end up.
- <a id="fill-and-submit"></a>**Fill and submit** (`/secrets` `login`,
  [ADR 0269](adr/0269-one-call-sign-in-and-no-automation-flag.md), proposed).
  In any turn, in Discord, Slack, a webhook's or a friend's only where no form
  is needed, with Computer use on Auto, on fill
  targets that the service marks as `username`, `password` or `otp`. These
  marks are a heuristic from names, labels and addresses, in English and
  Korean. Each is filled at most once per call, and a call ends when the
  origin changes. The browser clicks the form's first visible submit button
  or presses Enter once in the last filled field. Until it answers, its own
  form handling may send only a POST to the same origin in the
  same tab. **This doesn't limit page scripts**: they see the values first
  and can send them anywhere. Nor does it cover a form that a script submits
  later, for example after a CAPTCHA, or into another tab or frame.
  `submitted` means a POST started, or the page took over or moved on;
  otherwise the answer is `filled`.
- <a id="sign-in-frames"></a>**Sign-in frames**
  ([ADR 0284](adr/0284-secure-fill-in-sign-in-frames.md), proposed). Only if
  the top document has no field marked `username`, `password` or `otp`, the
  service looks into the page's visible frames, over HTTPS only or, on an HTTP
  page, over HTTP only, at most 8 and up to 3 deep. It fills one only if that
  is the only one with such a field.
  - **The frame's origin is the destination.** Matching, trust, grants, the
    card and Vault activity go by it. The page around the frame has no say, and
    a page of another origin can't read the values. A login saved for another
    host, such as `apple.com` against `idmsa.apple.com`, isn't used until a
    paired user picks it on the card or has [trusted](#trusted-sites) it.
  - The tab, the top document and the frame with its document, address and
    origin are checked again before a value is released.
  - With `login` the native form may POST only to the frame's own origin and
    only inside the frame, not to the whole page or another tab. Scripts in
    the frame can still send the values anywhere.
  - **Check the site on the card.** An embedded frame, such as an
    advertisement, can imitate a sign-in, and a hostile page can embed a real
    one and have the bot signed in there.
  - Two or more sign-in frames, frames over HTTP on an HTTPS page or the
    reverse, frames that aren't visible, and
    closed shadow roots aren't filled. Real Apple pages weren't tested.
- **Secure form targets** (`submitted`). A separate POST to the
  same origin, without putting the values into the page. One bound form
  action, URL-encoded or multipart, up to 256 controls, unique input
  names (`@fill:` reserved). No frames in the page, `base` elements, image submit
  buttons, file inputs, form overrides or controlling service worker.
  The user doesn't review the action path, query or every existing
  control. Unrequested nonempty text can block submission. Hidden
  fields, checked options and selections can be sent; their values
  aren't frozen. The browser sends cookies but doesn't follow redirects,
  navigate to the result or give response text to the model. A redirect
  may set cookies and count as submitted.

<a id="after-a-direct-fill"></a>**What the bot sees after a direct fill
attempt** ([ADR 0272](adr/0272-masked-secrets-and-one-time-codes-in-chat.md),
proposed). The page, like any other: `read`, AI screenshots, waiting for a
text and full addresses included. Only passwords are masked: the browser
service replaces what it filled into an input of type `password`, or a target
marked `password`, with `••••••` in all text the AI gets from that bot's
default browser, on every page and tab.

- **What is recognized.** The password itself and its percent-encoded,
  form-encoded, JSON-escaped and HTML-escaped forms, from 4 characters.
- **Not masked: every other field.** Usernames, emails and one-time codes
  show as they are. **So does a secret filled into a plain text field**, such
  as an API key, or a password the user approved there.
- **How long.** The service keeps the passwords per bot, only in memory, until
  it restarts. After that a page that still shows one shows it to the bot.
- **This is a filter, not a boundary.** Screenshots aren't masked: a page that
  shows a password as text shows it to the model and the AI vendor. A site
  that splits, reverses or reformats a password gets past the filter. A
  password that is an ordinary word is masked wherever it appears, which tells
  the bot something about it. Waiting for a text works on the real page, so a
  bot can test guesses at a password that the page shows as text.
- **More reaches the AI vendor** than when the filled page was hidden: the
  text, pictures and full addresses of signed-in and half-signed-in pages.
- **The live view isn't masked** for paired devices.
- A private POST puts nothing into the page, and its values aren't kept for
  masking. If the site shows them later, the bot can read them.
- An older browser service still hides the filled page instead: only
  controls, most without names, and no `read`, AI screenshots or waiting for
  a text.

<a id="one-time-codes-in-chat"></a>**One-time codes in chat**
([ADR 0272](adr/0272-masked-secrets-and-one-time-codes-in-chat.md),
proposed). The bot may ask for a one-time code in a chat of the app
or on an `/ask` card, take one the user sends, and type it
with `/browser`. A code from a saved login or a secure form stays out of the
chat, but the bot can read it on the page.

- **The code isn't secret there.** It stays in the chat history and its
  backups, reaches every paired device and goes to the AI vendor. It must be
  used before it expires; until then anyone who reads it could use it.
- **Phishing.** A malicious page can make the bot ask for a code. The bot is
  told to type it only into the site it is for, which is guidance, not a
  check. Give a code only for a sign-in you started.
- **Everything else stays out of chat and cards:** passwords, API keys,
  tokens, recovery codes, card security codes and pairing codes. The filters
  don't recognize them all.

**No save means no Vault copy**, not secrecy from the destination or
protection against a compromised device. Trust the engine, TLS proxy,
browser service and its debugging connection, the entire site and any
reader host with plaintext in use. Keep bodies, credentials and browser
traffic out of logs, traces and crash reports. Neither result proves
authentication. A failed fill may have exposed some values; a timeout
or failed save doesn't mean the site received nothing. Check the session
before retrying. It can outlive the request, item and grant.

### External Vault providers

**Compose defaults.** Production, development and Dokploy set
`CROFFLE_MANAGED_VAULT_CLI=1` on the engine. With `CROFFLE_VAULT_PROVIDERS`
**unset**, the engine discovers installed readers independently under
`/opt/croffle/cli/vault/bin`. Every local workspace can use automatic `op`
and `dcli`. Only the original workspace gets `bws`. Installation connects
no account and grants no bot access. These defaults have no reference
allowlist. Limit each account at the source.

**Workspace access.** The paired device or running bot determines the
workspace. Only the program is shared. Connections, credentials, items,
locks and bot grants stay in that workspace. Changing the owner role
doesn't move them or change which workspace is original. The same reader
restrictions apply when listing, saving, testing, browsing and using
connections. Access to a reader doesn't give members a [default browser](#which-forms-work).

Set `INSTALL_OP_CLI=0` or `INSTALL_DCLI_CLI=0` to disable that command
even if cached. `CROFFLE_MANAGED_VAULT_CLI=0` disables all automatic
engine readers, not explicit configuration. The isolated overlay disables
downloads and automatic readers. Outside managed Compose, readers still
require explicit configuration by default.

**Override.** Set `CROFFLE_VAULT_PROVIDERS` on the engine or standalone
`croffle run` process (for the background service, before `croffle pair`
or `croffle daemon install`). Any supplied value replaces the entire list:
`[]` disables readers on that host, as does a blank or invalid value.
Remove the variable altogether to restore defaults. Use a JSON array of
up to 16 distinct reader kinds, 32 KiB total. This is operator
configuration, **not a secret store**. Put only nonsecret references in
`allow`. For example, enable only the entries you need from this list:

```json
[
  {"kind":"op","program":"/opt/croffle/cli/vault/bin/op","allow":["op://Work/Example/password"]},
  {"kind":"dcli","program":"/opt/croffle/cli/vault/bin/dcli"},
  {"kind":"vault","address":"https://vault.example.com","allow":["apps/example#password"]},
  {"kind":"acme","program":"/opt/bin/reader","fields":[{"id":"key","label":"Access key","kind":"api_key"}],"allow":["example/login"]}
]
```

- **Engine override:** only the original workspace can use the explicit
  list. This includes `op` and `dcli` even at the same installed paths.
  Adding one reader or setting an `allow` list also removes **all**
  automatic engine choices for members. Their saved engine connections
  become unavailable, not redirected to the new programs. Compose passes
  this setting from its environment to `engine`, not `cli`. Use `.env` with the
  documented `--env-file` or Dokploy Environment and recreate the engine.
  Use trusted executables at absolute paths **inside** the container.
  Keep credentials out of the image, Compose settings and installer.
- **Process privileges:** each read, test, browse or edit runs in a
  short-lived child of the engine or standalone node, using the same
  executable, a cleared environment and private pipes. This is
  **not a sandbox**: the child runs as the same OS user. Trust the host,
  its administrators, executable and CLI. Don't allow untrusted users or
  bots shell or file access to that account.
- **Standalone node:** pair over HTTPS to the intended workspace. Its
  reader list is separate from the engine's and other workspaces' lists.
  Include `mcp` if setting `CROFFLE_NODE_SCOPES`, grant MCP and allow
  the bot on that node.
  The desktop app's built-in node doesn't load readers. An online node
  announces reader kinds and setup fields, not executable paths,
  allowlists or account inventories. The private node messages are
  `vault_catalog`, `vault` and `vault_result`, not MCP tool calls. The
  selected node receives the provider configuration and a reference
  for a single value, a [browse request](#browsing-1password) or a
  [1Password edit](#editing-1password-items) including the replacements.
  A node reader does **not** turn a node
  browser into a submission target.
- **In Settings → Vault**, refresh the list, check the provider and
  location, enter the credentials and grant access to the intended bots.
  Resolve only explicit saved references or fields from a live login
  chosen for a sign-in. No inventory query on a schedule, sync, import into
  croffle or automatic fallback. Only
  [login names](#login-names-in-memory) are looked up in the background and
  kept, for up to a day.
  The app can't pick a program or change a provider's kind, host or
  setup fields. Choose least privilege at the source; protect the host's
  configuration and installation paths from other users and bots.
  The operator controls the executable or endpoint behind a reader
  kind. Treat changing it as a credential change: disconnect first,
  then reconnect with credentials scoped to the new destination.
- **`allow`** is required for `bw`, `keychain` and every custom reader;
  optional for `op`, `dcli`, `bws` and `vault`. When present it must list one
  or more distinct, exact, case-sensitive references, no wildcards.
  Use at most 2,048 UTF-8 bytes per reference and no control characters.
  A saved reference doesn't prove the host will permit or resolve it.

**Provider states** in the paired Vault overview are not login tests.
`offline` means no node link; `unavailable` means the reader, setup
fields or access don't match. Otherwise `untested` means no recent
outcome, `ready` means the last operation succeeded and `failed` means
it failed. Outcomes are in memory, not a value cache; restart, reconnection
or editing a provider can clear them. Check the host, executable,
allowlist and grants before renewing credentials outside croffle.

| Kind | Operator setting besides `kind` and `allow` | Credential in Vault | Reference per field |
|---|---|---|---|
| `op` (1Password) | `program` | Service account token | `op://vault/item/field` or `op://vault/item/section/field`; `?attribute=otp` for a code or `?ssh-format=openssh` for an SSH key |
| `dcli` (Dashlane) | `program`, Linux reader only | Service device keys | Live only; no saved references |
| `bw` (Bitwarden) | `program`, absolute `data_dir` for an authenticated CLI profile | CLI session key | `UUID/username`, `UUID/password` or `UUID/totp` |
| `bws` (Bitwarden Secrets Manager) | `program`, US cloud only, local state disabled | Access token | Secret UUID |
| `vault` (HashiCorp Vault) | `address`: exact HTTPS origin, no trailing slash, publicly trusted certificate, no redirects | Token | KV v2 `mount/path#field` |
| `keychain` (macOS standalone node only) | No program; allow only the needed generic passwords | None | `service/account` |
| Custom | `program` and `fields` (up to 16 setup fields) | All configured fields | Opaque nonblank reference understood by the program |

Use ASCII letters, digits, `.`, `-`, `_` and spaces in 1Password and
KV path components and field names; no outer spaces, empty parts, `.` or
`..`. For Keychain, use two nonempty parts without outer whitespace or
additional slashes. External `otp` fields must return a current 6–8 digit
code, never a seed. The 1Password reader gives `op inject` one reference
on stdin with the CLI cache disabled. On standalone nodes, install the
required CLI yourself and restart the node after changing configuration
(a [background service](../README.md#background-service) needs
`croffle daemon install` again).

#### Browsing 1Password

With Vault unlocked, **View items** in Settings → Vault lists live items
for one connection. Each test or browse request targets one saved `op` or
[`dcli`](#browsing-dashlane) provider.
For example, `POST /api/vault` with
`{"op":"browse_provider","epoch":7,"id":"<PROVIDER_ID>","browse":{"action":"test"}}`.
Use the current overview's epoch and public provider ID. The client can't
supply credentials, an endpoint, a program or CLI arguments in this
operation. The engine checks the device, workspace, lock, epoch, provider
revision and reader access before dispatch and before releasing results.
A node reader needs an online, MCP-authorized node with access for a bot
granted on this provider. No fallback to a different host.

| `browse.action` | Other `browse` fields | Successful `entries` |
|---|---|---|
| `test` | None | Empty; doesn't test a specific reference |
| `vaults` | None | Vault IDs and labels |
| `items` | `vault` ID | Item IDs and titles in that vault; for 1Password, optional `username` and `version` |
| `fields` | `vault` and `item` IDs | Supported fields of that item |

The response is `{"entries":[...]}`. Each entry has `id` and `label`;
fields also have a Vault `kind`. For 1Password only, `editable: true`
marks a field that supports replacement, not a guarantee of write access.
Older readers omit this flag, usernames and item versions. Field details
show no values or references. Use IDs from the preceding list, not search
text. 1Password vault and item IDs are 26 ASCII letters or digits.
`test` runs `op vault list --format=json` but discards the names in
the worker. An exact `allow` list permits `test` but blocks **all**
browsing, including field discovery by ID.

Without that restriction, any paired device in the workspace and any
bot granted access to the connection can see metadata across the service
account's vaults, including unlinked items. Scope the account accordingly.
In a private direct chat or an answer to a person in Discord or Slack,
[bot `catalog` lookups](documents.md#agent-tool-secrets)
return paged names and IDs, then only labels and kinds for fields.
Both item lists can disclose a Login's uniquely identified username,
even if identical to the connection label. Never substitute that label,
notes, a summary or another field. The bot gets the brand for the connection name and no
item version. Treat titles, usernames and labels as sensitive, untrusted
data that can reach the AI provider. Keep secrets out of them.

Interactive `search` and secure forms without a specified item each
check authorized connections on demand, apart from the
[names kept in memory](#login-names-in-memory). For search, ordinary choices
and Auto without [site trust](#trusted-sites), a Login's website must
match the exact origin, not just a related domain. Search gives the
bot matching titles with usernames when available, as in the paired
user's picker, not identifiers. The paired user or the
[automatic selection rules](#vault-and-secure-forms) can select a
live Login for one fill or POST, and the user also for the
[next steps](#next-steps) of that sign-in. The engine, not the bot,
chooses the field references. It checks the selected item version,
Vault epoch, provider revision and bot and reader access. Nothing is
linked, imported or granted beyond that. A reader failure can leave
the list incomplete. See proposed
[ADR 0244](adr/0244-live-onepassword-logins-in-secure-forms.md).

<a id="login-names-in-memory"></a>**Login names in memory**
([ADR 0270](adr/0270-one-approval-per-sign-in-and-cached-login-names.md) and
[ADR 0320](adr/0320-one-list-of-1password-names-kept-up-to-date.md),
proposed). For secure forms, the engine keeps one list of logins per
1Password or Dashlane connection and uses it for up to 24 hours. From 5
minutes on, using it also asks for a new one in the background. An older list
is never used, but **stays in memory until the next lookup**, a lock or a
restart. No timer removes it.

- **What is kept.** For each login its internal locator, title, verified
  username and the origins of its websites, per workspace, connection
  revision and Vault epoch. Never values, field references, codes, or the
  path or query of a website. The list is never written to disk, the database
  or a log. Someone who can read the engine's memory can read it.
- **Who asks, and when.** At most one lookup runs per connection. It goes on
  for up to 5 minutes after the last form stopped waiting. **The engine also
  lists 1Password without any form**: when a connection is saved, Vault is
  unlocked or its key rotated, a node with the reader connects, and when the
  engine starts with an unlocked Vault. It does so in the name of the device
  that did it, else of the one that connected last, and only for connections
  of at least one bot. That takes titles, versions and sites. Usernames
  follow only for a form, and up to 300 that no form waits for. 1Password's
  own log can show all of this.
- **What uses it.** Only the form's own search, a card that asks anyway, and
  the lookup of an approved account at a [next step](#next-steps), which needs
  a list of at most 5 minutes. Repeating the same search on one card asks the
  provider again. Automatic selection, the check of a trusted login, and the
  bot's `search` and `catalog` always ask it and never use kept names. A
  search finds nothing only in a list that is newer than its form.
- **It permits nothing.** Bot and reader access, devices and the lock are
  checked around each use and around each step of a lookup. The provider is
  read again before and after the values, so an outdated entry can't be
  filled. If that check finds a change or the item is edited in croffle, the
  list isn't used again. Editing or removing the connection drops its list and
  ends its lookup; lock, unlock and key rotation do so for all.
- **After failures** the engine waits 5 seconds before it asks again, then
  twice as long each time, up to 5 minutes. The log gives the reason, one of
  `refused`, `busy`, `timeout`, `output too large`, `nonzero exit` and
  `unreadable answer`, or `no answer from node`, with only the provider's kind.
  The node's own log has the first six. Neither has names or what the CLI
  printed.
- A login added or changed at the provider can be missing, or show its old
  name, until the search is repeated or the list is refreshed.

An engine asks its reader for this with two private operations that
`browse_provider` and `catalog` don't expose:

| `action` | Other fields | Answer |
| --- | --- | --- |
| `all_logins` | None | Every active login with `id`, `label` and `sites`. `partial:true` if some were left out |
| `usernames` | `logins`: 1 to 64 IDs from that list | Those that could be read, with `username` if they have one |

**Older nodes refuse both.** Through them only the lookups that never use kept
names work, so update nodes along with the engine. An older node also refuses
every lookup for an [HTTP site](#sign-in-over-http). An engine older than its
node refuses the whole `all_logins` list if any login in it has an HTTP
website, so update the engine first.

For both readers the private `other_logins` operation takes the same
canonical `origin` as `logins` but lists only active, versioned
logins **without** an exact match, including a missing website. Neither
`browse_provider` nor the bot's `catalog` exposes this operation. Only
the [paired form](#vault-and-secure-forms) can request it, or the engine
itself to check a [trusted site](#trusted-sites) or to find a proposed or
approved account. The bot never sees the
results. The same reader access rules, output validation and limits apply.

| Field of `other_logins` | Value |
| --- | --- |
| `action` | `other_logins` |
| `origin` | The page's exact HTTPS or HTTP origin, up to 512 bytes |
| `query` | Optional search text, up to 1,100 bytes: not blank, no control characters. Refused for every other action and by older readers |

The engine always sends one. With it, the 1Password reader looks up usernames
only for logins whose title or CLI summary, or both joined as
`title · summary`, contain the text, ignoring case. A login without a
summary stays a candidate. **The summary only narrows the search.** It is
never returned, shown or treated as the username; the engine still filters
by the verified name. The text never becomes a command argument. The
Dashlane reader ignores it and leaves the filtering to the engine. After
approval of a login from another site, the engine sends that login's title
as `query`; when checking trust, it sends the trusted login's name.

For `logins` and `other_logins` the reader stops waiting for usernames after
10 seconds and returns the titles it has. A search by email then misses logins
without a username. If a search from the form finds nothing and left out a
1Password login whose username isn't known, the reply has `unavailable:true`
and the form says that some logins may be missing. If it finds something, the
reply isn't marked for the login it left out. `loading:true` means that the
lookup still runs: the same search again waits for it, up to 15 seconds, and
listed logins keep their IDs. A failed lookup is never `loading`. A card that
opened with `live_logins_unavailable` also gets this site's own live logins
from a search. None of this has been measured with a real 1Password account.

In a list of logins one bad entry doesn't hide the others. A title that is an
address, not printable or looks like a credential is shown as "Untitled
login", and such a username is left out. A row without a valid ID, version or
website list, and a second one with the same ID, is dropped and the listing
marked `partial`. Nothing is then chosen without the user. The items of a
vault ([ADR 0333](adr/0333-view-items-of-large-and-odd-vaults.md), proposed)
follow the same rules, with "Untitled item"; there an address stays as title.
So does the list of vaults, with "Untitled vault".

The 1Password reader disables CLI caching and filters output in its worker. Allow
up to 15 seconds and 512 KiB of CLI output per call, with a 64 KiB limit
on the resulting listing. Calls that list a vault's items or list or name
logins may take 60 seconds, `op item list` for them may print 8 MiB, and the
answer to `items` and `all_logins` may have 1 MiB; what doesn't fit is left
out and marked `partial`. At most four readers run at once on a host; the next
waits for a place within its own limit. A node may add 15 seconds to the
reader's limit, and `POST /api/vault` as a whole ends after 85 seconds with
`503`. To fit the size limit, the reader can omit optional
usernames and editing details, not login candidates. If the remaining
list is still too large, lookup fails rather than returning a partial
page. **`op item get` can emit the entire selected
item, including values**, inside that process boundary. Discovery doesn't
request a code or reveal concealed fields. Raw CLI output and diagnostics
stay out of responses, logs and bot tools.

#### Editing 1Password items

Only an active paired device can change the original through Vault.
No bot grant, approval or chat tool authorizes edits. Keep the service
account read-only unless every paired device and the reader host can
be trusted to change items in the writable vaults. The [service account](https://www.1password.dev/service-accounts/get-started/)
needs `read_items` and `write_items`. The same workspace, unlocked Vault,
reader and node access checks as for browsing apply. An exact `allow`
list blocks edits, even of an allowed field.

**Passkey loss:** [1Password's JSON edits overwrite passkeys](https://www.1password.dev/cli/item-edit#edit-an-item-using-a-json-template).
The reader refuses indicated passkeys, but [the CLI may not report one](https://www.1password.community/developers-76/edit-items-json-without-losing-passkeys-23882).
Verify the original in 1Password before **each** save, even for a title
change. If uncertain, use 1Password instead. This is unrelated to former
Vault approval passkeys. See [item history](https://support.1password.com/item-history/)
for recovery.

`POST /api/vault` with `op: "edit_provider_item"` requires the current
`epoch`, provider revision `id` and `edit`:

- `vault` and `item` IDs, the listed positive `version` (no edit if
  absent) and `no_passkey: true` for this save only.
- Optional nonblank `title` (up to 512 UTF-8 bytes) and `website`
  (absolute HTTPS or HTTP URL without credentials, query or fragment). This
  changes only the primary website. Review all remaining sites too:
  existing bot grants can allow automatic login at matching origins.
- Required `values` object with up to 16 nonempty replacements keyed by
  exact existing field ID, including `section/id` where applicable.
  Omit unchanged entries. Supply at least one change. Only supported
  text or phone, email, password, concealed and URL fields can be
  replaced. No field creation or deletion, SSH keys or files.

The worker checks the original version before writing. It pipes the
edited JSON to `op item edit`, not through arguments or a template
file. No raw output, diagnostics or replacements come back; confirmed
success returns the refreshed Vault overview. Don't edit concurrently:
the version check isn't a lock on 1Password. A timeout doesn't establish
whether the write happened. Check the original before retrying.

#### Browsing Dashlane

**Upgrade:** `dcli` is now reserved. If you used it for a custom reader,
rename that kind in the operator configuration, reconnect under the new
name and move the items by re-entering their references. Do this before
upgrading: a custom `fields` definition for `dcli` can invalidate the
whole reader list. Only new Dashlane connections are marked as such in
authenticated metadata. Old custom connections and links don't become
Dashlane accounts or inherit any new rights.

**Use a dedicated account and a trusted Linux reader.** Follow
[registration](../README.md#external-providers) on a private terminal.
Dashlane's [service device keys](https://github.com/Dashlane/dashlane-cli/blob/v6.2652.0/src/command-handlers/devices.ts)
encode the login, device secret and **master password** in Base64, not
encryption. This isn't a read-only token scoped to particular logins.
Limit what the account can access at the source. Non-interactive devices
don't support SSO or OTP on every Dashlane sign-in. This is separate
from generating a one-time code for a destination site.

Enter the single printable ASCII value `dls_<access-key>_<payload>`
without whitespace in **Service device keys** (`token`, `api_key`).
Only the isolated CLI invocation receives `DASHLANE_SERVICE_DEVICE_KEYS`
in its environment. Don't export it to the engine, installer, node or
AI process. Protect terminal history, clipboard, process environments,
temporary storage and backups. If exposed, revoke the device in Dashlane,
change the master password, review account activity and rotate affected
secrets. Disconnecting in croffle or rotating its Vault key isn't enough.

The client can run on any supported OS. Run the engine or standalone
node reader on Linux (`x86_64` or `aarch64`) under a dedicated OS account.
The vendor [CLI](https://github.com/Dashlane/dashlane-cli/blob/v6.2652.0/src/modules/crypto/keychainManager.ts)
tries to save a local key even with service credentials. The reader
disables D-Bus access to the session keyring and uses seccomp to deny
kernel keyring operations. The host must let the worker install this
filter. Changing `HOME` alone wouldn't isolate the system keychain on
macOS or Windows. Each invocation uses a fresh private directory.
The CLI can download the vault into its own temporary
[database](https://github.com/Dashlane/dashlane-cli/blob/v6.2652.0/src/modules/database/connectAndPrepare.ts).
Cleanup isn't secure erasure. Don't share a desktop profile or rely on
an offline copy. Allow working space and network access on each read.

**Even Test connection can expose every login to the reader.** The
[vendor's JSON output](https://github.com/Dashlane/dashlane-cli/blob/v6.2652.0/src/command-handlers/passwords.ts)
from `dcli password -o json` can include passwords, notes and OTP seeds.
With an exact `allow` list, `test` is the only permitted browse action.
You can't list or choose logins. The operator can still check a single
allowed field as described below. The list doesn't limit what the CLI
can see. The worker filters results
before returning them. More than 512 KiB of CLI output fails the call
before paging or title filtering, rather than returning a partial list.
Never capture raw output for diagnosis.

The [browse operations](#browsing-1password), lock, access and consent
rules apply to both providers. Dashlane presents a single vault named
**Dashlane** (ID `dashlane`). Missing or unusable titles appear as
**Untitled login**. Give each login a distinct nonsecret title before
choosing between accounts. Item IDs are uppercase hyphenated UUIDs
without braces. Private field references use `dl://<UUID>/` followed by
`login` or, if absent, `email` (both map to `username`), `password` or
`otp`. The reader requests a fresh code with a separate CLI call
only when resolving `otp`. It never submits a seed.
Neither the app nor the bot gets those references.

For search, ordinary live choices and Auto without [site trust](#trusted-sites)
the website must specify HTTPS or HTTP and match the exact origin. A bare domain
isn't enough. The reader uses the item's positive
`modificationDatetime` as its version, not a hash of the values. The
paired form uses a request-local choice ID, not the catalog UUID.
Neither a name nor an ID lets a bot submit a live login. An incomplete
lookup (`live_logins_unavailable`) isn't proof that no account matches.
There's no Dashlane equivalent of a previously linked 1Password item:
no saved links or scheduled submission. The connection grant can
authorize [automatic selection](#vault-and-secure-forms) in private chat.

#### Other reader considerations

**`bw` is installed but never selected automatically.** Provide a dedicated
authenticated CLI profile outside the CLI volume. For Compose, mount it
privately into `engine` only, accessible to the engine user. Include
`{"kind":"bw","program":"/opt/croffle/cli/vault/bin/bw","data_dir":"/var/lib/bitwarden","allow":["11111111-1111-4111-8111-111111111111/password"]}`
in the explicit array, substituting the absolute in-container profile
path and exact references. Include `op`, `dcli` and `bws` explicitly if still
needed. Supply a live session key in Vault. The profile can be stale; croffle
doesn't sign in, refresh it or renew credentials. Built-in
CLIs receive tokens or session keys in their process environment.
Bitwarden and Dashlane UUIDs and 1Password vault and item IDs can appear in process
arguments. A reader may see more
than one field, for example a whole KV record before selecting the
requested string. Provider-side caches and audit logs are outside
croffle's control.

**Optional live check (`op`, `dcli`, `bw`, `bws` only).** Use a disposable
operator-owned test account, never production secrets. In a trusted
checkout, set `CROFFLE_VAULT_PROVIDERS` for the check alone to a JSON
array with exactly one CLI reader. Its `allow` array must contain only
the exact test reference. Terminal input is refused. Pipe one JSON object
privately to `cargo run --quiet --locked -p croffle-provider --example smoke`
on stdin:
`{"kind":"op","reference":"op://Test/Example/password","config":{"token":"<TEST_TOKEN>"}}`.
For `dcli` use `dl://<UUID>/password` (or `login`, `email` or `otp`)
with the uppercase, unbraced test UUID and service device keys in `token`.
The [Dashlane reader limits and risks](#browsing-dashlane) apply even
to this check. For `bws` use the test secret UUID; for `bw` use a supported
UUID/field and `session` instead of `token`. Keep real inputs out of command lines,
shell history, files and logs. This makes a real read; success is exit
status 0 for a nonempty, well-formed field. It doesn't display or compare
the value or exercise a browser or site login.

**Custom readers.** A kind starts with a lowercase ASCII letter, then
lowercase letters, digits, `_` or `-`, up to 48 characters total.
Use an absolute executable path (`.exe` on Windows). The program runs
directly without arguments or a shell, in a private temporary directory
with a cleared environment and temporary home. It reads
`{"reference":"…","config":{"key":"…"}}` on stdin and writes only
`{"value":"…"}` on stdout, exiting zero within 15 seconds. At most 16 KiB
of configuration values and 64 KiB per nonempty UTF-8 result. Don't
log or cache inputs or output. A temporary home isn't a sandbox.

## Questions to the user

Proposed in [ADR 0116](adr/0116-the-ai-asks-the-user-with-ask.md) and, for every
turn, [ADR 0336](adr/0336-every-turn-has-the-same-abilities.md). The rules
are in the [implementation table](#implementation-boundaries).

- **Every turn may ask,** whatever started it. A card raises an alert and
  waits without a deadline unless given one. Whoever can start a
  turn, also in a channel, can thereby put a question before you. In a turn for
  Discord, Slack, a webhook or a friend it shows under "Channel approvals", with
  the bot but not the conversation or sender. The person there never sees it.
  Open bot cards are limited to 48 per chat. Hidden chats and owner-visible
  chats have separate account budgets of 128 cards and 2 MiB of prompts each,
  so a noisy hidden chat cannot exhaust the owner's question allowance.
  Admission is serialized; a full budget returns a `limited` tool error.

- **An answer is data, not permission.** It approves no action and is not run
  as a command. Text answers and free "other" answers may contain several
  lines (proposed [ADR 0377](adr/0377-mentions-anywhere-and-multiline-answers.md)).
  The engine validates submitted answers and defaults against the same limits
  and secret/control-character checks. Newlines do not let an answer become a
  command or an approval. An action that needs an approval still asks for it.
  But a bot whose approvals are on Auto can act on an answer without asking again.
- **Typed references can disclose another chat.** Under proposed
  [0418](adr/0418-explicit-chat-mentions-and-form-references.md), answered
  text/textarea/location and allowed free `other` values use the same `@`/`#`
  reference rules as genuine user prose, inline or at late delivery. Unchanged
  bot-authored defaults, card prose, choices, files and photos grant no read.
  No mention dispatches a bot or approves an action. Resolved current titles
  and excerpts are not persisted in summaries; submitted raw text still is
  subject to the existing summary/answer lifetime. The
  [explicit-chat disclosure restrictions](#explicit-chat-mentions) apply.

- **A question can be planted.** A web page, file, or message the bot read can
  make it ask for something private, on a card that looks like any other.
  Judge the question, not only the bot's name on it.
- **No secrets but one-time codes.** The bot is told never to ask for
  passwords, tokens, keys, recovery codes, card security codes or pairing
  codes, and the secret guard refuses text that looks like one, in the
  question and in the answer. It may ask for a
  [one-time code](#one-time-codes-in-chat), which then also stays in the
  summary below.
  The engine also refuses a question for typed text,
  a number, a file or a photo, or a choice that allows another answer, when its texts
  or those of the card ask for a credential by an English or Korean name, such
  as "Paste your API key" or "비밀번호를 입력하세요". Other languages and unusual
  wording pass. Neither check recognizes every secret, or personal
  data at all. Real sign-ins use the sign-in dialog, and tokens the fields of a
  `/manage` card. Website forms use [a separate request](#vault-and-secure-forms).
- **One card does confirm something.** When a friend's bot offers to ask its
  owner, the engine itself shows a card with yes and no. A yes sends your name and
  the question to the owner, and approves nothing else. The card recommends no
  answer, remembers none and belongs to no turn: a new message, the end of a turn
  or a restart does not close it, and it has no time limit. Only a paired device
  of yours can answer, not a tool, channel or other server. A bot that controls
  the screen of such a device still could.
- **Silence is never consent.** Time running out, Stop, a restart, and a chat
  message sent instead ([ADR 0271](adr/0271-a-message-closes-a-waiting-question.md),
  proposed) return no answer, and a recommendation or default counts only
  when a person sends it.
  How the model then acts is guidance, not a check.
- **Any paired device can answer,** and the first valid answer wins. Revoke a
  lost device. Simple questions can also be answered from a
  [notification](#notifications) on a Mac or in an HTTP tab.
- **Where answers go.** To the bot's AI vendor and its CLI's session files. The
  engine holds full answers, files included, until the consuming turn ends.
  A late answer starts work for the answering device; revoking it before
  the work starts discards that pending delivery. Until delivery, the card
  can also retain digests of tool requests to prevent repeating actions.
  An action whose output was withheld is still considered dispatched, not
  safe to repeat. Answering another card inline does not stop those checkpoints.
  The digests are not the original arguments but can identify a guessed request. The
  prompt stays in PostgreSQL, and a short summary with the chosen options and
  typed answers, never a file's content, stays in the event log for every
  device, in clear and in backups.
- **Delayed answers keep their original authority.** Revoked app chat access,
  a changed app chat epoch, or a removed, changed or disabled channel connection
  prevents delivery and interrupts the card; answering it returns `conflict`.
  The same authority remains checked during the resumed turn. Channel
  memory/profile opt-outs still apply there, and in what the turn starts.
- **Photo answers stay longer than text answers.** Under proposed
  [0435](adr/0435-images-in-question-cards-and-photo-answers.md), pictures
  attach to the card's `ask_resolved` event, using existing message-image
  uploads and validation: six per card, 4 MiB each, 8 MiB total, PNG/JPEG,
  at most 8000 pixels per side and 40 million pixels. They remain readable
  by active devices allowed to read that resolution, in PostgreSQL in clear
  and in backups, after the full answer is cleaned up. A visible question
  resolution from a hidden session exposes only its answer photos, not
  hidden source-gallery events. Both providers receive
  all answer photos, including in a late-answer continuation for the
  originally asking bot, and copies can stay in vendor records and CLI
  sessions. Private answer photos are not screen observations and do not
  enter live screenshot or focus-capture streams. Archiving, clearing
  remembered answers and deleting transient answers do not erase them.
  Photos cannot be saved as remembered answers.
- **Image text is not secret-checked.** A photo may expose credentials,
  personal data, faces or location/time metadata; bytes are not redacted
  or stripped. The text guard can reject an explicitly credential-seeking
  photo prompt, but cannot inspect the picture or reliably infer intent.
  Pictures and text in them can be planted instructions. Photo answers
  remain untrusted data, never approvals or a secure-form substitute.
- **Uploads and retries do not grant access.** Pending photo uploads last
  ten minutes and belong to one device for one use. A bad/expired/used/
  foreign upload or more than 8 MiB of combined bytes refuses the answer
  without closing the card or consuming only part of it. Malformed or
  duplicate IDs, more than six photos and invalid shapes are `invalid`;
  upload ownership/availability or combined-byte failures are
  `invalid_upload`, both status 400. Only an exact same-device retry
  of an already successful photo submission succeeds again. The nullable
  retry digest stays on the existing asking row after full-answer cleanup;
  it is not raw answer data, but can identify a guessed submission.
  Another device or changed payload conflicts. Image downloads still
  require resolution visibility and its cursor; an ID or digest is
  not permission to read another chat.
- **Keep resolutions distinct from image messages.** Database
  `ask_resolved.image_count` records the real count, but wire/history
  top-level `image_count` stays zero. The existing JSON `text` contains an
  additive `image_count` only when photos exist, never bytes or upload IDs.
  No new protobuf tag is added: older decoders can reject unknown wire
  fields, and older renderers must not mistake an answer resolution for a
  regular image message. `QuestionsGet.photo_requests` likewise separates
  unknown photo question types from ordinary `requests`. This is a backend
  compatibility boundary, not new client UI or a new disclosure grant.
- **Remembered answers** are separate from that summary. The bot can save
  answers without confirmation, including answers sent from notifications
  ([ADR 0178](adr/0178-question-cards-and-remembered-preferences.md), proposed).
  The engine uses validated answers, not text supplied by the model. Whether
  an answer is a lasting, non-sensitive preference is the model's judgment;
  it can be wrong or influenced by untrusted input. Only that bot receives
  saved preferences as context in later private direct app chats, but it can
  repeat what it learned. "Forget all" under "Remembered answers" clears its preferences,
  not chat summaries, backups, vendor records or existing CLI sessions.
- **Files become text on the device.** The page reads the chosen file and sends
  at most 16 KiB of text. An Excel `.xlsx` (at most 2 MiB, 8 MiB unpacked) is
  untrusted input: the page reads its cells into CSV, runs no formula or macro,
  follows no link, refuses XML with a document type, and does not upload the
  workbook. Hidden sheets are left out, but hidden rows and columns are
  included. The user can read the exact text under "Text the bot gets" first;
  what a file says can still try to steer the model.
- **Nothing is fetched by a card.** Picture references resolve only to
  visible chat galleries of the same bot, chat and turn, including several
  earlier galleries in that turn, never channel-only ones. They cannot
  name an external address, another chat or another bot. The approved
  layout is separate client work.
  Existing cards show plain text, stored chat pictures and a screenshot the
  page already has. There is no field for an address or HTML. Prompt
  pictures are not returned to the model with the selected answer.
- **Not verified.** No real Codex or Claude Code CLI has asked a question this
  way, and no test shows how a real model behaves when it is refused, gets no
  answer, or reads planted text.

## The AI managing croffle

[ADR 0104](adr/0104-the-ai-manages-croffle-itself.md) (proposed) lets the AI
use the features of the app itself, such as registering an MCP server or
connecting Discord, with its `/manage` action. The owner directed that it can
do so directly, and that using it becomes a permission
([ADR 0118](adr/0118-permission-to-manage-croffle-per-bot.md), proposed); the
rules below are drafted. Operations and examples are in
[documents.md](documents.md#agent-tool-manage).

- **On Auto, changes run at once.** The owner directed on 2026-12-30 that a
  change to croffle's settings just happens where the bot is on Auto
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed). The
  approval category is "Croffle settings" (`manage`), Auto unless you changed
  it. **With the defaults, everyone who can start a turn of the bot, and text it
  reads, can so add and delete bots, open approvals, channels and node access,
  and remove accounts and devices, with nobody asked.** On Manual each change
  shows a card. Two kinds show one in either mode: what you have to type, such
  as a password, key or token, and signing in.
- **The permission stands before it.** Only a bot with
  "Manage Croffle" on (Settings → Bots → the bot → Access) may use `/manage`,
  for a lookup too ([ADR 0331](adr/0331-lookups-without-a-card.md), proposed).
  It is on unless explicitly disabled. Neither the approval mode nor a bot can
  change it. Turn it off, or set "Croffle settings" to Manual, for bots that
  work with much outside text, such as channel bots or a bot for a connected
  app.
- **Who can turn it on.** Any active paired device, as with every setting;
  there is no owner role among devices. A bot has no operation for it, for
  itself or for others. The switch limits `/manage` only: a bot that may
  operate a screen or browser where croffle is open and paired could press
  it, or an approval, there. Keep a paired croffle window off such a screen.
- **Turning it off** ends that bot's waiting requests for good, also if you
  turn it on again at once. It does not stop or undo what was approved.
- **No standing access.** A bot holds no device key and gets no right to
  these routes. A [lookup](documents.md#what-runs-without-a-card) and a change
  on Auto run while the turn does, as
  its device. Each request with a card needs its own approval by an active paired
  device while the turn still runs, and runs once with that device's rights.
  Permission and mode are checked again when it runs. Once started it runs
  to its end; "Stop" does
  not undo it.
- **On Manual the card is the protection, so read it.** Text that the bot read, such
  as a web page, a mail, a tool's answer, or a
  [connected app's](#connected-apps) message, can make it ask for something
  you never wanted. The engine checks that a request is allowed and
  well-formed, not that it is wise. Deny what you did not ask for, and look
  twice at these:
  - *a new or edited MCP server, or a new app account:* it receives what the
    bots send it, after an edit under a name you already trust; a
    command runs a program on your computer;
  - *channels:* who may write to the bot, and where;
  - *node permissions:* `shell` is full access as the node's user;
  - *approval settings:* Auto means that you are no longer asked;
  - *pairing a node, and removing devices or accounts.*
- **Fixed operations only.** The AI names one of a closed list. It cannot
  give a route, a header, or code, and the engine validates the request like
  one from the app.
- **Secrets are typed in the card.** Tokens, API keys, and codes go from the
  approving device to the engine and are stored only where Settings would
  store them. The AI, the chat, the event log, and other devices do not get
  them; a request that contains one is refused. Over plain HTTP they cross
  the network unencrypted, as from Settings. **What someone pastes into the
  chat is not protected by this:** a filter catches known forms of tokens,
  not all.
- **Links and codes that come back** (a provider's sign-in, a pairing token,
  a code that confirms an account) appear only on the approving device, and
  a sign-in goes on only there. The AI is told their names, not their values,
  and of an MCP sign-in only whether it succeeded
  ([ADR 0142](adr/0142-the-ai-continues-after-an-mcp-sign-in.md), proposed).
  In the app window the link of an MCP sign-in is not shown at all: approving
  opens it in your browser, on an iPhone in a Safari view over the app
  ([ADR 0134](adr/0134-mcp-sign-in-from-the-app-window.md), proposed).
  The consent at the provider and the pairing itself stay with a person. A
  connected app is still approved on croffle's consent screen, never by a
  bot.
- **What the AI reads leaves croffle, and nobody is asked.** The answer to a
  lookup goes
  to the bot's AI vendor and stays in that AI session: device names, though
  not their last IP address, addresses and commands of MCP servers, IDs of
  people and channels, instructions of channels, or messages of another
  chat, a group included. Turning recall off for a bot does not stop it from
  reading a chat this way; turning "Manage Croffle" off does. An answer that
  still looks as if it held a credential is withheld whole. A web page or mail
  that the bot read before can steer what it looks up and, with other
  categories on Auto, have it send that somewhere. For a bot that reads much
  outside text, turn "Manage Croffle" off.
- **Everyone who can start a turn can have it look these up**
  ([ADR 0331](adr/0331-lookups-without-a-card.md), proposed): device names, the
  chat list, chat history, schedules, AI accounts, and the settings of every
  channel connection. The answer can show in the channel, and stays at Discord
  or Slack. Text the bot reads there can cause a lookup, too. Only the chat list
  and chat history are `forbidden` for a sender from whom the connection
  withholds MEMORY or USER. For a bot that strangers can write to, turn "Manage
  Croffle" or app tools off, or list who may write to it.
- **What is logged.** `/manage` and the name of the operation, who decided,
  and `ok` or a fault code. Neither the details, nor the typed values, nor
  the answer are in events or logs. The details wait in memory only; a
  restart drops them. A change has the same records as one from the app,
  such as `settings_changed`. One that ran on Auto also leaves an approved
  approval that says what was changed.
- **Who can cause a request.** Every turn of a permitted bot, whatever started
  it: your message, a schedule, work from another bot, a person, bot or webhook
  that a channel lets in, a connected app allowed to chat, a friend, a guest
  bot. In a group the bot that asks needs the permission itself. What asks waits
  in the chat, for channels, webhooks and friends under "Channel approvals".
  The answer to a lookup or a change can reach
  everyone in the channel. The AI is told to change only what the request names
  and never to widen access beyond it. That is guidance, which text it reads
  can get around.
- **The guide is not access.** The agent can read the built-in guide to
  `/manage` with `/skill` without asking. It is a fixed text of the engine
  with nothing from your setup in it. A bot without the permission can read
  it too and gains nothing by it. What is really set up it learns only
  through a lookup, which needs the permission.
- **Actions in the app** (`local`) run only in the page that approved, from
  a fixed list, such as the theme, the layout of the chat list, the model
  for a chat on that page, the floating screen, or opening a chat or a
  Settings page. They cannot run scripts, open other addresses, use the
  clipboard, send a message, take control of a screen, or disconnect the
  browser. For the last three they stop at the step that you take. Read a
  text the AI drafted before you send it: once sent, it counts as yours.
- **A stolen device key** already had all these rights before. It can now
  also give a bot the permission and approve what it asks for, until the
  device is revoked.
- **Not verified.** Not run with a real AI CLI, and no real Discord, Slack,
  Composio, or MCP server was set up this way.

### MCP setup without a card

[ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
(proposed): the user asked that a confirmation be a choice in the approval
settings, and that connecting work from Discord too. The limits are drafted.

- **Auto by default.** Set "MCP setup" and "Croffle settings" to Manual to
  review these requests: with either on Auto they run.
  The separate "Manage Croffle" permission is still required.
- **What Auto lets a bot do alone:** list the registered servers and their
  sign-in status, add a server by its URL, and choose which bots use a server
  that the engine calls, all bots included. Editing a server, even only its
  name ([ADR 0273](adr/0273-edit-mcp-servers.md), proposed), removing one,
  and using a node or command for setup follow "Croffle settings", on Manual with
  a card. Signing in always requires one.
- **Upgrading with Auto already set?** In your own direct and group chats,
  the bot can now also read the integration settings snapshot and rename
  an app account without asking ([ADR 0235](adr/0235-use-assigned-app-accounts-by-id.md),
  proposed). This is your device's settings access, not the narrower
  `/mcp` tool list. The model can see account identities and assignments
  and change labels even for accounts it cannot call. A misleading label
  can steer later calls to the wrong ID. Set both to Manual to
  review each request. The bot can also look up apps and all existing
  connections at Composio
  ([ADR 0331](adr/0331-lookups-without-a-card.md), proposed). **The account
  names of your whole Composio project, such as mail addresses, then reach the
  AI model,** also of accounts croffle does not use. Assigning bots and
  removing accounts follow "Croffle settings"; sign-in and credentials always
  ask.
  People the bot answers in Discord or Slack can have it do all of this as
  well, and read the result there.
- **Set to Auto before ADR 0144?** Then it counted in Discord and Slack only
  for your confirmed account. Since the upgrade it counts there for everyone
  the bot answers; set it to Manual if you do not want that.
- **What that risks.** Text the bot reads can make it add a stranger's server
  or give your servers, with their sign-ins, to other bots. With "MCP tools"
  on Auto as well, those bots can send data there and act on it with nobody
  looking. Leave one of the two on Manual for a bot that reads much outside
  text. The address rules for servers hold in every mode.
- **Signing in is always yours.** The bot can only bring up the card. Your
  press starts the sign-in on that device, and you agree at the provider.
  Neither the bot nor a channel gets the link, a code or a token. The bot's
  request waits for that one sign-in, and once it is saved the same reply may
  use the server's tools at once, under the "MCP tools" approval. To prevent
  that, stop the reply before you sign in.
- **From Discord and Slack** the same runs without a card, **whoever asks**
  ([ADR 0144](adr/0144-discord-learning-without-account-linking.md) and
  [ADR 0279](adr/0279-channel-messages-with-the-apps-permissions.md),
  proposed): anyone the bot answers can then connect it to a server of their
  own, or give your servers to other bots, and with "MCP tools" on Auto the bot
  may send a server what it knows. A server added without naming bots is for
  the answering bot alone.
  Set "MCP setup" and "Croffle settings" on Manual for a bot that strangers can
  write to. On Manual
  such requests wait for you under "Channel approvals": read who may be asking
  before you approve, and turn "Manage Croffle" off for a bot in a channel
  where you do not want such requests. While one waits, a fixed notice in the
  conversation says so, but not what was asked for.

## M2 risky actions

The `risk` module (`engine/crates/core/src/risk.rs`, whose module documentation is the
detailed reference) classifies actions with
[ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md) item 6 as
the default. The owner directed that only classified risks need approval,
not every shell command or write; since the proposed
[ADR 0046](adr/0046-automatic-approval-by-default.md) that applies in
manual mode. Since the proposed
[ADR 0053](adr/0053-approval-settings-per-bot.md) actions are
classified in both modes, and a gated action in a bot's `auto`
category runs like an allowed one ([Approval mode](#approval-mode)).

- **Syntax.** `/run <command>`, `/write <path>` plus a newline and the
  contents, `/read <path>`, and `/computer <JSON object>` (M3), optionally
  with `@<node-id>` (a positive integer) after the verb. Anything else,
  including malformed commands and a `/computer` argument that does not
  start with `{`, is plain chat and is never gated. Every `/computer`
  action needs approval.
- **Allowed without approval:** ordinary commands such as `pwd`, `ls`,
  `echo`, `printf`, `cat`, `git status`, pipelines and lists such as
  `ls | grep x` or `cd web && pnpm test`, running a project program such
  as `python3 app.py`, writes to project-relative paths (and `/tmp`), and
  reads of anything except credentials. Allowed by the classifier does not
  mean possible on the node: `/write` and `/read` paths are still confined
  to the node's root, so absolute paths such as `/tmp/x` are refused there.
- **Approval required** (POSIX and Windows forms):
  - deletion: `rm`, `del`, `Remove-Item`, `find -delete`, `git clean`,
    `git reset --hard`, disk tools;
  - credentials: key files, `.env*` (except `.example`, `.sample`,
    `.template`, `.dist`), `.ssh`, `.aws`, `.gnupg`, `.kube`, `.docker`,
    `.netrc`, `.npmrc` and similar, `/proc/*/environ`, credential stores,
    environment dumps, secret-named variables;
  - system writes: absolute, home, `..`, drive, UNC, registry, or
    variable paths, `.git`, and writes after `cd` out of the project;
  - external transfer: `curl`, `wget`, `ssh`, `scp`, `nc`,
    `Invoke-WebRequest` and similar, any URL or UNC path, `git push`,
    publishing, `npx` and `dlx`;
  - privilege: `sudo`, `su`, `doas`, `runas`, setuid `chmod`, `chown`,
    system administration;
  - opaque execution: `eval`, `source`, `$(…)`, backticks, `<(…)`,
    `sh -c`, inline interpreter code, interpreters reading stdin, `cmd`,
    `iex`, `Start-Process`, dynamic command names, unbalanced quotes, and
    control characters.

  Each segment of a pipeline or list is classified on its own; operators
  alone are not a risk. Uncertain text is gated.
- **Limitations.** The classifier reads text; it is a heuristic, not a
  sandbox. Granting a node shell scope (M3) is a deliberate trust grant:
  allowed scripts, programs, and package installs run whatever they
  contain. It cannot see aliases, shell functions, `PATH` shadowing,
  symlinks, git hooks or config, package scripts, or programs passed to
  `awk`, `sed`, or containers. Both a literal-backslash reading (for Windows
  paths) and a POSIX shell reading are classified; either can require
  approval. Unquoted command-name patterns also require approval. Heredoc
  bodies are additionally classified as commands in the literal reading.
- **Execution.** In M2 no node existed and every authorized action ended
  with "node unavailable". Since M3 the engine still never executes action
  text itself; it sends released actions to a node
  ([M3 nodes](#m3-nodes)). Approval never widens a node's scopes or root.
- **Shared approval.** Any active device can approve, including a stolen
  but not yet revoked one, until it is revoked in the app (M4) or with the
  operator CLI.

## App RPC

The owner-directed **2026-12-31 coordinated 1.0.3 switch** moves paired
web and native app communication together, without **1.0.2 compatibility,
paired REST or `/ws` fallback**. Proposed
[ADR 0376](adr/0376-coordinated-app-rpc-cutover.md) records the implementation
details; [0375](adr/0375-typed-rpc-and-rest-retirement.md) remains phase 1
history. `/rpc` with `croffle.rpc.v1` carries finite domain methods,
typed sends/decisions/files and the single production log. `/rpc/media`
with `croffle.media.v1` opens existing bounded media streams. The
[active inventory](rpc.md) lists methods, limits and retained protocols;
neither that inventory nor this section asserts passing verification.

- **Before and after upgrade:** existing ingress/trusted-proxy policy,
  same-origin check and no-query guard apply. The first binary frame must
  authenticate an active device within ten seconds, with connection ID 0
  and authentication cursor 0. The key is never in a URL, subprotocol,
  log or event. Account routing selects its workspace from authentication,
  not an account supplied by a method. Node keys are refused. Device
  revocation is rechecked for work/delivery and on the periodic wake; a
  terminal authentication failure closes the connection.
- **No widened authority:** handlers retain device/object/workspace checks,
  transaction rechecks and visible-event rules, including exclusion of
  channel-only attachment history. Read marks are monotone; an RPC mark
  beyond the current log or room message count is `conflict`. There is no
  REST clamping fallback. A subscription cannot expose hidden events;
  its checkpoint can advance over them without disclosing their contents.
  `/node` keeps its separate node credentials, scopes and Apache codec.
  Native shells load the same trusted web transport and native Rust callers
  use named RPC methods, with no new IPC/navigation rights or local-node
  consent changes.
- **Untrusted wire and bounded work:** complete canonical protobuf frames
  are at most 65,536 bytes, including overhead. Text, malformed,
  noncanonical and unexpected frames are refused. Method semantics are
  validated separately. Nonzero new-call IDs increase strictly per socket;
  responses from old sockets are not applied. At most 16 calls, one
  subscription and six partial uploads per connection; new-call deadlines
  are at most 180 seconds. Bounded outgoing queues and send deadlines stop
  a stalled peer retaining unlimited work. Encoded invoke input is at most
  64 MiB and reply data 128 MiB, additionally subject to existing domain
  limits. Chunked invoke inputs have a 64 MiB budget per account and a
  process-wide 128 MiB budget held through domain completion; inline inputs
  do not spend these budgets. Cancel/disconnect/timeout releases both
  reservations. Assembled replies have a 256 MiB budget
  during streaming. Saturation fails `limited`. Sequential output chunks
  await internal writer send acknowledgements, not client credits/acks.
  These budgets do not bound total process memory. Cancel is best effort,
  not a rollback guarantee.
- **File resources:** a server credit permits exactly the next chunk of at
  most 49,152 bytes. Offsets, original/extracted lengths and existing file
  limits are checked. Partial state drops on disconnect/cancel. Twelve
  upload permits per engine process, with at most six held by one account
  across all its connections, bound accumulated original/extracted payload
  bytes to 132 MiB,
  not all temporary allocations, database storage or all replicas' memory.
  Permits last through validation and commit. Existing per-device staged
  file limits and attachment lifetime still apply. The engine does not
  parse PDF/workbook originals or certify extracted text.
- **Durable retry receipts:** migration
  [`0181`](../engine/migrations/0181_rpc_uploads.sql) stores the device ID,
  random 16-byte token, 32-byte complete-input fingerprint and 32-character
  upload ID, atomically with the completed file. Identical retries return
  that ID; changed inputs conflict. Receipts survive expiry/attachment of
  the file until device revocation deletes them. They do not recreate an
  expired or consumed staged upload or grant cross-device attachment
  access. Neither upload permits nor the 24-staged-file limit bounds the
  lifetime receipt count: successful distinct uploads keep adding rows and
  index overhead. There is no receipt pruning or lifetime quota in this
  contract; a future retention policy must account for late duplicate writes.
- **Content and confidentiality:** binary chunks remove base64, not the
  [file disclosure risks](#files-in-chat). Originals and extracted text remain
  in clear in the database/backups under existing attachment rules. File
  bytes/names and device keys are not transport logs or events. Downloads
  remain inert bytes, not active engine-origin documents; native download
  restrictions remain. `ws://` on a LAN is still plaintext: use only a
  trusted network, or `wss://`. Same-origin script can still act with the key.
- **Retry and push boundaries:** only safe reads, monotone read marks and
  token-deduplicated uploads may retry within their original total deadline.
  Transient connection-level (ID-0) `limited`, `unavailable` and `timeout`
  errors use that same reconnect/safe-retry path without resetting the
  total deadline. Authentication/revocation failures and invalid protocol
  errors remain terminal; connection-level errors are not all terminal.
  There is no generic write replay or REST fallback. Replay follows the
  last applied cursor and ignores stale/duplicate frames; it is not a claim
  of exactly-once arbitrary side effects. Never automatically replay
  `RpcInvoke`, `SendChat` or `Decide`, including after `limited`. One
  subscription carries the visible recent snapshot/replay, then live
  events and read-method invalidations, never sensitive resource values.
  `recent=true,after=0` selects recent visible events and pending approvals;
  ordinary `after=0` replays from the beginning. Reconnect resumes after
  the applied event cursor and resynchronizes watched resources because
  invalidations are not durable history. A second always-on log is not
  part of the cutover.

Vault RPC keeps its HTTPS-or-local-admitted-client restriction using
trusted handshake context and ingress-admitted `ClientAddr`, never
caller-provided forwarded headers or merely `/rpc`'s general origin guard.
`RpcValue` preserves exact signed/unsigned 64-bit values, finite numbers
and ordered object fields; malformed/duplicate fields, invalid encodings
and excessive nesting/size fail closed. Domain dispatch uses the
authenticated acting device/workspace, not arbitrary HTTP paths or a
caller-selected account.

Browser MCP OAuth uses a random HttpOnly browser proof set or reused on
the same-origin `/rpc` upgrade. Its cookie is host-only,
`SameSite=Lax`, session-scoped and `Path=/`; HTTPS adds `Secure` and a
`__Host-` name. A random cookie-name suffix avoids simultaneous
first-upgrade clobbering. The callback retains this shared proof for
other sockets/flows, while each flow's one-time state and ten-minute
expiry still apply. JavaScript cannot read or supply the proof as RPC
data, and browser RPC replies carry neither proof nor Set-Cookie.
Native start/approval/completion instead retain their per-flow cookie,
loopback port, state, starting-device and issuer bindings; only native
receives `reply.cookie`. Missing `Origin`/`Sec-Fetch-Site` does not grant
a privilege bypass. The external HTTP GET callback remains; its old
paired native POST does not. OAuth proof is not a substitute for app
device authentication.

Pairing, pre-auth versions, health, peer exchanges, external OAuth/MCP,
signed webhooks, checked static documents/assets and `/node` keep their
[listed protocols](rpc.md#retained-http-and-independent-protocols) and
credentials. The switch does not weaken encryption, grants, revocation,
masking or native consent. Accepted
[0387](adr/0387-live-mcp-logins-follow-permission.md) independently removes
approval solely for an eligible live MCP Login, not Manual/effective Ask
review or any exact-origin/freshness/grant/masking boundary. Saved defaults
and command-consent UI are unchanged.

No checks were run for this documentation update. Integrated transport and
domain tests, route absence, end-to-end native/web updates, real devices,
macOS/Windows, public/proxy deployment, real providers and slow/reconnecting
networks remain unverified by this section.

## M3 nodes

[ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
(proposed; node trust, transport, and viewing defaults approved by the
owner) adds self-hosted nodes. The details are in the
[implementation table](#implementation-boundaries). Known risks:

- **Shell scope is the OS user's authority.** A granted and locally
  offered `shell` scope lets every active device run any command as the
  user running the node; only classified risks wait for approval,
  and only in manual mode ([Approval mode](#approval-mode)).
  The cleared environment, closed stdin, time limit (10 seconds, or for a
  command a bot starts in the background with `/job` 24 hours unless it asks
  for 1 to 168, [ADR 0303](adr/0303-background-commands.md) and
  [ADR 0353](adr/0353-background-commands-for-days.md), proposed),
  process-group or job cleanup, and output bound limit one command; they do
  not stop it from reading or changing anything that user can, using the
  network, or starting processes that leave the group or job. The home folder is
  only the working directory for shell commands. Run the node as a
  dedicated, unprivileged user on a machine you are willing to hand over,
  and offer `shell` only where that is acceptable (`CROFFLE_NODE_SCOPES`).
- <a id="node-background-service"></a>**The node persists**
  ([ADR 0264](adr/0264-direct-node-commands-and-background-service.md),
  proposed; not verified on real macOS or Windows). `croffle pair` installs
  a service for the current user:
  - *When it runs.* It starts again at sign-in. On Linux lingering usually
    starts it at boot and keeps it running after sign-out, so closing the
    terminal or signing out does not end access.
  - *What it may do.* The service adds no right. A new node can do nothing
    until a device approves it, and scopes, bot access and approvals are
    unchanged. But an approved node stays reachable for its allowed bots and
    every paired device until you run `croffle daemon uninstall` or remove
    it in the app. After removal alone the process is refused but tries
    again about every 30 s; uninstall it as well.
  - *Rights.* It runs as you, never as root or administrator. Whoever can
    replace the `croffle` program or write its files can run code as you at
    the next start: keep them writable only by you.
  - *Saved settings.* `<state file>.daemon` can hold secrets, because
    `CROFFLE_NODE_MCP_STDIO` can. It is owner-only and never printed. The
    settings are not in the unit, plist or task, whose contents the system's
    service tools show. Leave the file out of backups you share.
  - *Scopes.* `croffle daemon restart` keeps the saved scopes. `croffle
    daemon install` takes the terminal's settings anew; without
    `CROFFLE_NODE_SCOPES` that is the default list, which may be wider. The
    engine's grant still limits it.
  - *Updating the daemon.* An update runs code as the service user.
    Only an owner or administrator in the node's workspace can request
    one. The node chooses its own platform asset; neither the app nor
    the engine supplies a download address. A SHA-256 checksum from the
    same GitHub release guards against corruption, **not** compromise
    of the publisher or release account. The desktop app and Cua Driver
    signatures do not sign the standalone node. See
    [release requirements](adr/0420-node-updates.md). Forcing an update
    can interrupt commands and coding workers; verify external effects
    before retrying them.
  - *One link.* A lock per state file keeps the service and `croffle run`
    from replacing each other's link. It does not detect a copy of the
    state file elsewhere or a version from before this change.
  - *Without a service.* `croffle pair --no-daemon`, any pairing with
    `CROFFLE_NODE_STATE` set, the VM image's `croffle-node-session`, and
    the [desktop app's own node](#node-in-the-desktop-app) install none.
- **Files access can widen on upgrade.** The node uses the
  node user's home folder, not a directory selected by the operator
  ([ADR 0233](adr/0233-node-home-and-bot-import.md), proposed). Existing
  grants persist without another prompt. Before restarting, review
  scopes, relative paths and the account running the service. Ordinary
  files, including personal documents outside a previous working folder,
  can be read and replaced. The [home exclusions](#node-in-the-desktop-app)
  protect known sensitive locations and the pairing state, not every
  secret. On **any** node a paired device can also request [bot import](#bot-import)
  from a fixed set of hidden folders without confirmation on that computer.
- **Screen scope.** `computer` actions are input to the logged-in desktop:
  typing and clicking can do anything that user can, including in signed-in
  browsers. In manual mode every one needs approval, but an approver sees
  only the JSON, not the screen; in the default auto mode it runs at
  once, also in an unattended scheduled turn. The live view relays
  everything on that screen to every active device that opens it; the
  RFB stream may carry keystrokes and,
  depending on the VNC server, a VNC password. The VNC server should listen
  on loopback only and require its own authentication; any local user can
  reach a loopback port. One viewer at a time per node; there is no
  exclusive control, so a viewer and `computer` actions can act at once.
- **Choosing bots is not a sandbox**
  ([ADR 0117](adr/0117-choose-which-bots-may-use-a-node.md), proposed). By
  default every bot, later ones included, may use a node with all its
  scopes. A list of bots decides whose requests the engine sends there, and
  nothing on the node enforces it:
  - Bots allowed on one node act as the same OS user and share its files,
    processes, and desktop. With `shell` a bot reaches whatever that user
    can, other computers included.
  - A bot without access can hand work to one that has it (`/bots`), which
    acts with its own access and approvals. Set "Bot handoffs" to Manual for
    a bot that untrusted text reaches.
  - People are not limited: every active device can manage the node, change
    the list, and use the node's desktop view. The default browser has no
    list.
  - Removing a bot applies from the engine's next check. What it already did
    is not undone, and its files and browser profile stay on the node. Its
    background commands there are stopped, on an offline node once it is back.
- **A screen can open on its own**
  ([ADR 0071](adr/0071-nodes-in-settings-and-a-floating-screen.md),
  proposed; noted here as
  [ADR 0012](adr/0012-security-principles.md) recommends). When a bot in
  the open chat really uses a node's screen, or its browser since
  [ADR 0082](adr/0082-one-screen-for-computer-and-browser.md) (proposed),
  the app opens the live view without a tap.
  - *No new access.* It uses the same connection, device key, and
    `screen` or `browser` grant as "Open"; the engine checks both when
    it opens and every 2 s. Any device that can receive the trigger could
    already open that view by hand, and no scope is widened.
  - *Only a real call.* The trigger is the engine's `ai_screen` event,
    written after the task of an AI turn's input, observation, or browser
    action went out to the node or the browser service, never for a
    pending, denied, or refused one, a turn that already ended, a shell or
    file action, a typed command, or what a user does in the live view.
    Message text and
    tool output cannot produce it. The app acts only on one that arrives
    live for the open chat in a visible, focused window, not on replayed
    events. These app conditions are a view rule, not a boundary.
  - *Identifiers only.* The event holds the turn's cursor, the node's
    ID if there is one, and whether it was the browser, no action, address,
    coordinates, text, window name, or image. Like every event it is stored
    and every active device sees it, so the log tells which turn used which
    screen or browser, and when.
  - *View-only.* It never starts a takeover. That needs the expanded view
    and a press on "Take over" there (for a browser "Take control"). The
    small view offers no control: a press on its picture only expands or
    moves it, and no input reaches the computer or browser. Making the
    view small again ends control, or a request for it. Only control of a
    browser stops the bot meanwhile.
  - *What remains.* Whatever is on the node's screen or the bot's page,
    signed-in sites such as mail included, may appear on a device while
    others can see it, and stays until 30 s after the work ends. A
    computer's open view holds the node's only viewer slot, so another
    device may be refused meanwhile. Hiding the page closes the view,
    unless it is pinned or expanded. Control needs the expanded view, so
    hiding the page does not end your control. "Stop preview" and "Close
    screen" keep the computer and the browser closed for that turn. No
    setting turns this off.
- **Screen observations send the screen to the AI vendor.** With Cua
  Driver configured and `screen` granted, the agent can capture the
  whole primary desktop, list every window, and read any window's
  accessibility tree ([ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md),
  proposed), by default without asking, also in a turn nobody
  watches. Whatever is on screen goes into the image: passwords
  being typed or shown, tokens, mail, chats, documents. The secret
  guard checks text only; images leave unfiltered to Anthropic or
  OpenAI under the signed-in account and stay in the CLI's session
  transcript in that account's profile directory (also read again when
  the chat resumes), which archiving a croffle chat does not remove;
  the vendor keeps them under its own terms. Text on screen is also
  prompt-injection input. Set the bot's "Computer use" to
  Manual to see each observation's JSON first (the card shows the
  request, not the picture), keep secrets off a node's screen, or do
  not configure Cua Driver.
- **Input to a window in the background**
  ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md),
  proposed) keeps the bot from typing into what the user has in front. It
  is not a permission: the same `screen` grant and "Computer use" approval
  cover every window of the desktop and desktop input too, and an
  approver sees only the numbers of the window. The user may not see it
  happen when another window covers that one. Cua Driver decides whether
  an app takes it, and whether the click lands depends on the window
  keeping its size since the AI's last picture. The engine refuses an AI
  input with `conflict`, before any approval or node, unless the same
  reply looked at that window, or for desktop input took a screenshot, at
  most 120 s before or, for typing and keys in a window, since its last
  input that worked. In Manual it checks again after the approval. That is
  a guard against mistakes, not a boundary: a desktop input that is the
  reply's very first action on that screen still runs, a window can change
  after the look, and inputs typed in chat are not covered. What it
  remembers is numbers, times, and the last picture the AI got, in memory
  until the reply ends.
- **The AI's screenshots reach the open chat**
  ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md) item
  10, proposed), for computers and browsers, with no setting to turn it off.
  They show only once their tool step, or their line in the approval card, is
  opened ([ADR 0154](adr/0154-ai-screenshots-inside-their-tool-call.md),
  proposed), but that is no protection: the page has them either way. They
  are the original, unfiltered images the AI got, so they can hold
  passwords, mail, or codes, also right after a
  [secure fill](#after-a-direct-fill). Every active paired device with that
  chat open gets them, without needing the live view or its viewer slot, and on plain
  `http` they cross the network in clear.
  In Manual the AI gets an image, and so does the chat, only after the
  approval. The engine passes an image on to those pages once, keeps only
  the newest in memory until the reply ends (next point), and does not log any
  or store any but one the AI sends into the chat with `/images`
  ([Images in chat](#images-in-chat)); the page keeps the newest 12 in memory,
  also while hidden, until the chat is left, the page is reloaded or closed, or
  the device is unpaired.
  Revoking a device stops new images, but whoever sees or controls a page
  can copy those it already has.
- **The AI can upload a screenshot to Discord or Slack**
  ([ADR 0148](adr/0148-upload-a-screenshot-the-ai-just-took.md), proposed).
  The unfiltered picture goes to the platform, which keeps it, and to
  everyone who can see the channel. It needs **Upload files** and **Use chat
  images and screenshots**, both on by default for the answering bot, but no
  file or shell access. With "Channel messages" on Auto nobody is asked; on
  Manual the card shows the file name and number, not the picture. That the
  AI uploads one only when asked is guidance, not a control. Only the newest
  picture of the running reply can be sent this way. Turning off **Use chat
  images and screenshots** for that bot and connection stops it; a bot with
  shell or file access could still save a picture on a node and upload that
  file, unless **Upload files** is off.
- **Built-in screen on Windows.** A [Windows node](../README.md#screen-on-windows)
  with effective `screen` access and no `CROFFLE_VNC_PORT` asks locally
  for each stream. **Yes permits both viewing and control of the whole
  primary display**. No is the default. Neither the approval settings for
  bots nor having allowed a previous viewer supplies this consent. It
  does not authenticate the person on the other side. Trust the viewer
  and engine: the engine relays the screen and input, and a modified
  viewer can send the takeover signal itself. No VNC password, listener,
  audio or clipboard channel. End sharing at the PC with Ctrl+Alt+F8,
  by locking it or by stopping the node. Using a VNC port instead leaves
  access control to the existing grant and that server, **without** this
  prompt. This check does not limit separate access through Shell or
  Cua Driver, or stop other programs running as the user from acting on
  the desktop.
- **Built-in screen on macOS.** A macOS node offers `screen` unless
  `CROFFLE_NODE_SCOPES` says otherwise and needs no VNC server
  ([ADR 0051](adr/0051-built-in-screen-on-macos-nodes.md), proposed), so
  the app's Screen grant is the only croffle gate before every active
  device can watch the whole primary display and, once Accessibility is
  allowed, type and click as the logged-in user. There is no VNC
  password behind it: device authentication and the `screen` grant are
  the whole check. Preview and takeover are states of the app's viewer,
  not a trust boundary; the node takes input from the one authorized
  viewer whatever the app shows. The Mac shows no croffle indicator
  while it is viewed or controlled (macOS may show its own
  screen-recording indicator). macOS usually attributes Screen Recording
  and Accessibility to `croffle` when the background service runs it, so
  those grants also cover commands bots run through Shell. Started in a
  terminal, the node uses the terminal app's grants, which
  also cover every other program that app runs. This path never
  reaches the AI agent: `computer` actions and screen observations still
  need Cua Driver, and in the default auto mode they run without asking.
- **Cua Driver.** It is a separate, MIT-licensed program that
  runs with the node user's desktop rights. Its upstream telemetry is on by
  default (turn it off with `cua-driver telemetry disable`) and its default
  permission mode (`standard`) is promptless. The desktop app for Mac and
  Windows includes a pinned, unmodified one, updated only with the app
  ([Node in the desktop app](#node-in-the-desktop-app)). For a node you run
  yourself on Linux or Windows croffle
  does not install, update, pin, or verify it. On macOS
  `node/install-macos.sh` installs the pinned, unmodified 0.78.0 app or
  keeps an existing one signed by Cua AI at 0.78.0 or later, the Mac
  bundle has the same 0.78.0 app beside `croffle`, and
  `--computer-use` checks the signature at start
  ([ADR 0069](adr/0069-cua-driver-bundled-with-the-macos-node.md) and
  [ADR 0080](adr/0080-ready-to-run-mac-bundle-with-cua-driver.md),
  proposed). That trusts Cua AI's Developer ID: a newer signed release
  croffle has not reviewed is used as it is, and `DO_NOT_TRACK=1` is set
  only for the driver processes the node starts with `--computer-use`
  and in the documented permission command, not for the app started any
  other way. At start the driver also looks up its latest version online;
  it only announces it and installs nothing, and the node discards that
  text.
  croffle does not use the AGPL `cua-perception`
  extension or SoM package, Cua Spaces, or `cuabot`. The node runs
  whatever file `CROFFLE_CUA_DRIVER` names, as the node user, and trusts
  the text and images it returns: keep that file and its directory
  writable only by you. On macOS the Accessibility and Screen
  Recording grants of `CuaDriver.app` belong to it, not to Croffle, and
  cover every program that uses that driver; the one inside the desktop app
  uses Croffle's. While the driver runs, any
  program of the same user can use it, outside croffle's approvals.
  Upstream's installer may also register the driver directly with Claude
  Code, Codex, or other
  agents on the same machine (`cua-driver connect`); that path is
  outside croffle's scopes and approvals.
- **Node key.** The state file holds the engine URL and the node key in
  clear text, protected only by file permissions (mode 0600 checked on
  Unix, not checked on Windows). Anyone who reads it can act as the node
  and receive its tasks. Revoke a lost node with `croffle-engine revoke
  <id>` and pair it again; there is no key rotation.
- **Transport.** On plain `http`/`ws` the node key, tasks, results, and the
  screen stream travel in clear (see
  [Local network transport](#local-network-transport)). Use `https`/`wss`
  outside a trusted LAN.
- **A compromised engine or device** can use every granted scope. The
  node's own scope list, root confinement, and the absence of any inbound
  listener are the node's defenses; nothing on the node asks its user
  before acting.
- **Grant changes** take effect when the node reconnects: the engine
  closes the link within about 2 seconds of a change made by the CLI and
  at once for one made in the app. When a link ends, the node abandons the
  tasks of that link, which kills a running command's process group or
  job.
- **Platforms.** Shell, file, and process-cleanup code has Unix and
  Windows branches. Which of them the quality runner executes depends on
  its host (Linux in CI); Windows and macOS paths and every real-desktop
  path are unverified. The quality runner neither compiles nor runs the
  macOS capture and input code.

### Node in the desktop app

[ADR 0138](adr/0138-desktop-menu-and-linked-node.md) (proposed) lets the Mac
and Windows app run a linked node.
[ADR 0143](adr/0143-nodes-with-everything-on-by-default.md) (accepted by the
owner) sets its defaults: every scope and every bot, until someone turns
something off.
[ADR 0146](adr/0146-desktop-node-uses-the-home-folder-and-the-web-ui.md)
(proposed; the owner directed that there is no folder setting) makes the home
folder its only folder and moves its dialog into the web app.
[ADR 0149](adr/0149-desktop-node-starts-again-with-the-app.md) (proposed;
directed by the user) starts a node that was turned on again with the app.
Surfaces are in the
[implementation table](#implementation-boundaries). What to know:

- **The default is full access to your account.** With Shell, every allowed
  bot and every paired device can do whatever the signed-in user can: read keys
  and browser data, change any file, install programs, use the network. Bots do
  so without asking unless their approvals are set to Manual, also when
  untrusted text from a page, a channel, or a file talks them into it. "All
  bots" includes bots that answer in public channels. Leave Shell off, or
  choose the bots, where that is not acceptable.
- **The home folder limits only file actions.** Shell starts in it but is not
  confined to it. Neither are programs that MCP starts, or input to the screen.
  Neither the app nor the standalone node supports a smaller folder. Use
  a dedicated OS account to separate files and privileges.
- **Ordinary file actions on both kinds of node** reach personal documents, except
  what the node refuses: any name that starts with a dot and any `*.app`, at
  every depth; directly in the home folder `Library` (cloud drives included),
  `AppData`, `Applications`, `bin`, `vimfiles`, `ntuser.*`, `_netrc`, `_vimrc`,
  and `_gvimrc`; the PowerShell folders in Documents; the node's own program
  folder; folders in `PATH`; places named by known variables such as
  `XDG_CONFIG_HOME` or `KUBECONFIG`; browser programs named by
  `CROFFLE_AGENT_BROWSER` or `AGENT_BROWSER_EXECUTABLE_PATH`; the pairing
  state; and whatever links in hidden places lead to. [Bot import](#bot-import)
  has a narrow read-only exception. Each action checks the resolved path, so letter case,
  short Windows names, and junctions do not avoid it; links and files with
  several hard links are refused in every folder. **It is a list of known
  places**, not proof that nothing private is left: a key saved as
  `Downloads/key.pem` can be read, and a script you run from an ordinary folder
  can be replaced.
- **A home folder that cannot be used is refused**, such as a missing one, one
  that holds system folders or those of other users, or a network share on
  Windows. The node does not start then, and no other folder takes its place.
  Stopping it and cancelling a setup still work.
- **The engine page proposes; only the local review window can confirm.**
  The desktop app opens a separate window with content bundled in the app,
  not an OS alert or a page from the engine
  ([ADR 0165](adr/0165-people-and-node-controls.md), proposed). The engine
  page cannot answer for that window. Closing the review grants nothing.
  A local-only Tauri capability grants the two prompt commands to
  `node-prompt-*`, never to `main`. Each call must match the current
  prompt's unique window and webview labels (`node-prompt-<serial>`) and
  exact bundled asset URL. An answer consumes that request; a previous
  window cannot answer a later one.
  The notice that Croffle is still open uses the same window design and
  cannot confirm a request. Setup, changes, manual starts, restarts and
  removal of an unfinished setup require explicit consent. For a start or
  change the app states the server, the scopes, the
  bots, and the effect on the account and home folder, from values the app
  checked, without text of the page. Only the bots' names come from the engine:
  up to eight, in quotes, shortened, and without control, invisible, or
  direction characters. A compromised engine can still name a bot misleadingly.
  The review is in Korean if the system's language is Korean, else in English;
  the page cannot choose it.
  The default is no. Only one is open at a time, none is queued, and an answer does
  not hold for another server or device key. Other devices and the AI cannot
  give it.
- **Applying access is not a start** ([ADR 0177](adr/0177-apply-desktop-node-access.md),
  proposed). The app derives the effect from its own snapshot, not a flag
  supplied by the page. A stopped node stays stopped and the remembered
  start choice does not change. The selection starts at the intersection
  of local and granted scopes, not the live link's effective scopes. If
  unchanged, preserve both masks and update bots without interrupting the
  process or connection. Otherwise set both masks to the selection. A
  server-only scope change may reconnect; changing local scopes requires
  warning before restarting a running child. Setup, replacement and required
  home review cannot use this command.
- **Reject competing edits.** For `computer_apply` the app sends the new
  `scopes` and `bot_ids` to `POST /api/nodes/{id}/scopes` with `expected`
  containing the previously shown server `scopes` and `bot_ids`. Both bot
  fields are required with `expected`; the 8 KiB limit accommodates two
  lists of 128 IDs. The engine compares the full scopes and normalized bot
  set atomically with the write; a mismatch returns `403`. With zero scopes
  expect `{"scopes":0,"bot_ids":[]}` both for a pending node and after
  withdrawal, even if a bot choice remains stored but hidden. Older engines reject `expected`;
  the app never retries without it. Clients omitting it keep the previous
  write behavior. This guards against stale edits, not a malicious engine.
- **A node that was turned on starts again with the app, without a question.**
  A confirmed start that launched the node turns this on, and the confirmation
  says so; if that cannot be stored, the node is ended again and the start
  fails with `store`. "Stop node" turns it off, and "Disconnect" deletes it
  with the node's key. Quit, a crash, a failed start, and a lost connection
  do not, so choose "Stop node" before quitting if the computer should not be
  shared the next time. The automatic
  start is tried once when the app starts, only for the stored server, device
  key, and node, with the scopes allowed here and the checks of any start: the
  engine must still have that node for this device, and the home folder must be
  usable and the one agreed to. It sets nothing up and changes no grant, but it
  does not show what other devices changed meanwhile: which bots may use the
  node, and which of the allowed scopes are granted. A node set up before this
  has no such choice stored and stays off.
- **Windows login startup** is off unless confirmed in the tray. It adds
  the quoted path to this app, without arguments, as `croffle` under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Disabling removes
  only this install's entry. No service, elevated rights, command shell or
  web command. Protect the executable and directory: a replacement could
  run at the next sign-in. This choice applies to the Windows user, not
  a particular server. The linked node for the server that opens can
  resume without another question. The tray's manual Start still needs
  the separate local review. Opening Nodes grants nothing.
- **Stopping holds without the server.** "Stop node" ends the node first and
  then stores that it is off. If that cannot be stored, the dialog shows
  an error and the node may start again with the app: choose "Stop node" again.
  A changed page can stop the node and so turn off the automatic start; it
  cannot turn it on without the confirmation.
- **Read the confirmation, not only the page.** The page comes from the engine.
  A changed one can show a false dialog, propose more than you chose, ask again
  and again, and stop the node; it cannot confirm. Decline a confirmation you
  did not ask for. Neither setup nor the review asks for a password.
- **Existing desktop nodes keep their scopes.** One set up before scopes
  could be chosen has Files only. "Start node" refuses when scopes or bots are
  no longer the ones shown. A node set up with another folder, or whose home
  folder has changed, cannot be started before a review: "Allow and start" and
  the confirmation move its access to the home folder, which is more than the
  folder it had. Its scopes and bots are kept, and a scope that the engine had
  denied or withdrawn is not silently turned on again.
- **Once it runs, it is an ordinary node.** Every paired device can use it and
  change its grant. The local choice limits scopes, not bots: a
  grant for more scopes has no effect, but one for more bots does.
- **macOS permissions are given to an app, not to a bot.** The node is a child
  of the app, so what macOS allows Croffle also counts for commands that bots
  run through Shell: with Screen Recording they can capture the screen, with
  Accessibility control other apps. It also counts for bots' Computer Use: the
  Cua Driver inside the app has no permissions of its own
  ([ADR 0280](adr/0280-cua-driver-inside-the-desktop-app.md), proposed).
  Allowing both only to watch and take over yourself thus lets bots with
  access to the node's Screen use it too, without asking unless "Computer use"
  is on Manual. While that driver runs, another program of the same user that
  uses it acts with Croffle's permissions. In a build without it,
  `CuaDriver.app` has permissions of its own, which every program that uses it
  shares. In the dialog
  ([ADR 0153](adr/0153-set-up-the-screen-with-the-node-on-a-mac.md), proposed)
  the page can read whether these are on and propose a step, but macOS is asked
  and the driver opened only after "yes" in a confirmation of the app, and only
  the user turns a permission on. A changed page can ask again and again, and
  open Cua's installation page in the browser. Take permissions back in System
  Settings; stopping or revoking the node does not.
- **What a scope needs.** The app bypasses no permission of the system and
  installs nothing. On a Mac the screen needs Screen Recording for the view and
  Accessibility for input, allowed in System Settings or when macOS asks at the first
  use. The Windows built-in viewer needs local consent for each stream.
  The AI's screen control needs nothing more on Windows, where that consent
  does not cover it, and on a Mac both permissions for Croffle: Cua Driver
  comes with the app. A Mac build without it uses an installed, Cua-signed
  `CuaDriver.app` without being asked for.
  Browser works on a Mac only, with `CROFFLE_AGENT_BROWSER`,
  `CROFFLE_BROWSER_PROFILES`, and Chrome. With MCP, any paired device can
  register a server on this computer's loopback, or with Shell a program to
  start (see [MCP servers through a node](#mcp-servers-through-a-node)). A
  scope left on can become usable as soon as its prerequisites are met.
- **A compromised engine**, or a changed page over plain HTTP that uses the
  device key, can do everything allowed here while the node runs, with the
  defaults anything your account can. Use HTTPS, turn off what you do not
  need, and stop the node when you do not use it.
- **The node's key** is in the OS credential store, on a Mac in a private file.
  As with the device key, other programs the system lets read that entry can
  use it, and act as this node towards the engine. On a Mac that is every
  program of your account ([M4 app and device keys](#m4-app-and-device-keys)).
- **Stopping and leaving.** Stop, Quit, a crash of the app, "Disconnect", and
  another server end the node; finished changes stay. "Disconnect" revokes
  the active device and its linked node before deleting the local key.
  With a suspended account it only forgets the key; suspension ended all links.
- **The link is not a right.** It tells which node belongs to a device and
  removes them together, nothing more. A node paired with the CLI is never
  linked, read, or stopped by the app.
- **Not verified:** the current version on real macOS or Windows (an earlier
  Mac build with Files only predates it), their
  credential stores and permission prompts, and a package signed with a
  developer identity. Without a signing identity the node is signed ad hoc on a
  Mac; nothing is notarized.

## Coding workers

ACP runs a pinned, locally installed Claude Code adapter with the node
account's rights. Trust that account, its Claude configuration and the
selected project. File and shell grants are both required; normal file-tool
path restrictions are **not** an OS sandbox. The adapter and provider see
the task, answers and project data. Sign in on the node, never through chat.
Manual command policy gates launch and each ACP permission request, not
every internal operation Claude can perform without requesting permission.
Automatic policy grants a single use, never a remembered permission.

The engine checks displayed output for recognizable credentials before
storage. This does not detect arbitrary secrets. Unsafe or incomplete
approval requests fail closed. Like command output, worker text is untrusted.
Only a device can decide permissions or answer escalated questions. The
implementation-choice rule relies in part on bot judgment, not a semantic
security boundary. Lost workers are not resumed. See [0423](adr/0423-node-coding-workers.md).

## Browsers for bots

[ADR 0079](adr/0079-browser-for-bots-on-a-node.md) (proposed; the owner
approved the direction) gives each bot a browser: the default one in the
Compose service `browser`, which is not a node, and, where the user grants
a real node the scope `browser`, one on that node. The details
are in the [implementation table](#implementation-boundaries). Known
risks:

- **No scope for the default browser.** Where the service runs, every bot
  in the original workspace has one without node pairing or a node grant.
  Computer use approval and the [protected profile rules](#protected-browser-profiles)
  apply. Leave the service out to have none.
- **On a node, only its bots.** A bot kept from a node can neither use its
  browser there nor have it watched. That does not separate the profiles of
  the bots allowed there (see "Separation between bots" below).
- **Signed-in sites.** With Computer use on Auto the agent can act
  wherever signed in: it can send, buy, publish, or delete, also in
  a scheduled turn nobody watches. The built-in guidance tells it to do so
  only when asked, which is not a control. Set the bot's "Computer use" to
  Manual, or sign its browser in only to accounts you would hand over.
- **Several steps without a look**
  ([ADR 0261](adr/0261-browser-answers-that-show-the-page.md), proposed).
  On Auto one call can hold up to ten steps. It stops when the address or
  tab changes, not when a page changes in place. A page that opens
  just as a key, text or scroll is sent can still get it unseen. A stopped run isn't
  undone, and its last step may have gone through without an answer. The
  bot is told to look before it repeats anything, which is not a control.
  Manual refuses such calls.
- <a id="browser-scripts"></a>**Scripts**
  ([ADR 0325](adr/0325-browser-scripts-in-one-call.md), proposed). On Auto one
  call can hold a JavaScript program that acts up to 100 times, also across
  pages, without the model in between. Every bot can send one; only Manual
  refuses them.
  - It never runs in a page. Each thing it asks for passes the checks of a
    single action right before it is sent: turn, devices, node grant, Vault
    lock, Computer use and control by a person. Losing one ends
    the script, whatever it catches. So does anyone else's action in that
    browser.
  - It counts as hostile and runs in a process of its own with an empty
    environment. That process can open no file or socket and start no process,
    and has 3 s of computing time and 128 MiB. It has the engine's user, and no
    system call filter: **a flaw in QuickJS and one in the kernel together would
    reach the engine.** On macOS not every limit may be enforced.
  - What it reads can go into what it does next, such as an address, without the
    model seeing it. A page can't change the program, but can offer it a
    misleading element.
  - What it returns and logs is untrusted and goes to the AI vendor. The event
    log gets only `/browser script` and whether it worked.
- **Hostile pages.** Everything on a page is untrusted text the model
  reads, and can try to steer it, also into its other tools.
- **What reaches the AI vendor.** Page text, addresses, titles and dialogs go
  there unfiltered, from a node's browser too: **an API key, token or sign-in
  link on a page the bot reads reaches the vendor**
  ([ADR 0272](adr/0272-masked-secrets-and-one-time-codes-in-chat.md),
  proposed). Only [filled passwords are masked](#after-a-direct-fill). The
  secret guard still checks the bot's own actions and replies and stored
  text, and the event log gets no page text. On Auto that is up to 20 KiB after every
  action that worked, also when the bot didn't ask to look, and the bot can
  read long pages to their end. On Manual the bot gets only the address and
  title until you approve a look. Screenshots go unfiltered
  and stay in the CLI's session files, like screen observations.
- **Signing in.** Prefer a [secure form](#vault-and-secure-forms) when
  supported. When you take control instead, what you type goes through
  the engine to the browser. The engine doesn't log the keystrokes or
  send them to the model, but the site and other viewers may see them.
  On plain `http` they cross the network in clear, as do the pictures.
  Once control is returned the bot can use the signed-in page and read
  what it shows.
- **Paired devices** in the workspace can watch and control its bots'
  available browsers. Lock blocks access to protected profiles and ends
  their open views. An
  approval card does not show typed text, only its length.
- **A page can appear on its own.** When the bot uses its browser, the
  open chat shows it live without a tap (see "A screen can open on its
  own" [above](#m3-nodes)).
- **Separation between bots** is by profile directory. Everything in the
  container runs as one OS user, so code that escapes Chromium's sandbox
  can read every bot's sign-ins. That is why it is a container of its own,
  away from the engine's AI logins and PostgreSQL. It holds no key for the
  engine. Do not add `--no-sandbox` to it.
- **The socket is the key.** The service does not ask who connects:
  whatever can open its Unix socket controls every bot's default browser.
  Only the engine and the service mount it, the Compose stack's engine
  read-only; in development it lies in the private `croffle-hot`
  directory. Do not mount it elsewhere. Programs in the engine container
  can reach it too, the AI CLIs included, which get no shell or file tool
  there. The engine treats what comes back as untrusted and bounds it.
- **A browser on a node** runs as the node's OS user, beside whatever else
  that user has: code that escapes the sandbox can read the node key, the
  profiles, and that user's files. Prefer the default browser, or a
  dedicated user.
- **Chromium sandbox.** The [browser seccomp profile](../deploy/browser/seccomp.json)
  allows the namespace calls Chromium needs for its sandbox. This exposes
  more of the host kernel to the browser service. Ordinary Compose and
  `pnpm dev` still have Docker apply the profile to the container.
- **Dokploy Raw only** ([ADR 0236](adr/0236-dokploy-browser-sandbox.md),
  proposed). No host profile is needed. Use the template's Linux amd64
  `ghcr.io/samsam-oo/croffle-browser:preview-edc130781f`. Remove or
  update an older `CROFFLE_BROWSER_IMAGE` override: without the bundled
  filter the service won't start. Images before this one have neither the
  looks and actions of
  [ADR 0261](adr/0261-browser-answers-that-show-the-page.md) nor the whole
  desktop identity below. This one predates the
  [masking after a direct fill](#after-a-direct-fill), still hides the
  filled page and fills nothing in [frames](#sign-in-frames).
  Keep `seccomp:unconfined` and the fixed `setpriv` entrypoint together.
  Docker's default filter would still block the namespace calls. Instead,
  trusted Docker init starts `setpriv` directly, without a shell. Both
  start outside the filter. `setpriv` installs the image's compiled
  policy before executing `croffle-browser`. The service and its children,
  including Chromium, inherit it; Docker init does not. Neither do
  separate commands started with `docker exec` or by Docker health checks.
  The browser service has no such health check. Do not bypass the
  entrypoint or start an unfiltered browser via `docker exec`.
- **Presented desktop**
  ([ADR 0262](adr/0262-one-desktop-identity-for-the-browser.md), proposed).
  `CROFFLE_BROWSER_PLATFORM` gives sites a consistent Linux, Windows or Mac
  user agent, `navigator.platform` and client hints. Chromium's automation
  flag is off, so `navigator.webdriver` is `false`
  ([ADR 0269](adr/0269-one-call-sign-in-and-no-automation-flag.md), proposed).
  Nothing else is disguised: rendering, IP address and, with
  Windows or Mac, a few remaining values still tell. Sites may refuse the
  browser, and human checks can refuse a Windows or Mac claim even when a
  person solves them, so `linux` is the default, also on Dokploy
  ([ADR 0299](adr/0299-the-default-browser-says-linux-everywhere.md),
  proposed). It isolates nothing.
- **Sign-in notices** ([ADR 0269](adr/0269-one-call-sign-in-and-no-automation-flag.md),
  proposed). An answer that shows a Google refusal, a passkey step at Google
  or Microsoft, or a waiting CAPTCHA ends with a fixed notice from croffle.
  It is a heuristic, also on a filled page, and never quotes the page. A page
  can draw a fake check; the bot then asks the user in vain. The `/ask` card
  for it only opens the
  bot's default browser. It gives nobody control, and its answer is no proof
  that a step was done. The engine refuses it outside a private direct chat,
  because taking control [protects the profile](#protected-browser-profiles).
- **Network.** A bot or a page can reach every address the Docker host
  can, the LAN included, and the app's published port as an unpaired
  client. Loopback and link-local addresses are refused by their address
  and by the name
  `localhost`, not for another name that resolves to them.
  `deploy/compose.isolated.yaml` does not cover this container. Limit it
  with [host firewall rules](ai-engines.md#restricting-egress) for the
  `<project>_browser` subnet, including on Dokploy.
- <a id="browser-proxy"></a>**Proxy of a bot**
  ([ADR 0405](adr/0405-a-browser-proxy-per-bot.md), proposed). A bot's browser can
  use a proxy of its own: `http`, `https` or `socks5`, with a user name and
  password for the first two. Any paired device in the workspace can set it; bots
  have no tool for it.
  - With a proxy, Chromium reaches only the proxy's address. Loopback, link-local
    and unspecified addresses stay refused, other direct connections find no
    address, and WebRTC sends nothing past the proxy. If the proxy fails, no page
    opens. A change applies when the browser starts the next time; until then it
    goes on as before, also directly.
  - **The proxy's operator** sees which sites the bot opens and can read and change
    plain `http` pages. What the proxy's network reaches, private addresses and
    names that lead to them included, the bot reaches too. croffle can't limit that.
  - The proxy can't be the computer that the browser runs on. It can be in
    its LAN. Between the browser and an `http` or `socks5` proxy, nothing is
    encrypted that isn't encrypted by the site, and neither is the sign-in of
    an `http` one. Prefer `https` outside your own network.
  - The password is a sealed file, `browser-proxies/` in the AI home, under a key of
    its own. It goes to the browser service over its private socket, or **to the
    node, in clear on a plain `http` node link**. There a relay on a loopback port
    adds it to what Chromium sends. Chromium, agent-browser and sites never get it.
    Other programs on that computer can use the relay, without seeing the
    password, while the browser runs.
- **Stored sign-ins.** The `browser-profiles` volume, or a node's profile
  directory, holds live cookies, not encrypted by croffle. Treat it as a
  secret. Stopping the service or revoking a node does not delete it, and
  does not sign out any site. Session cookies, which end with the browser
  elsewhere, stay too
  ([ADR 0351](adr/0351-sign-ins-outlive-a-browser-restart.md), proposed):
  closing the browser ends no sign-in. Sign out on the site itself.
- **Not verified.** The automated tests use mocks, not a real browser,
  site, or model. The service's newer actions and presented desktops were
  tried by hand in a real Chromium, not together with the engine or a model.
  [One-call sign-in](#fill-and-submit) was run with engine, service and
  Chromium together, on `linux/amd64`, with a stored login on Auto at a local
  test site. The GET form there sent nothing, and the password was in no
  answer, URL or log. Not tested that way: one-time codes, the approval card,
  live 1Password and Dashlane logins, real sites, Google included, a model
  and `linux/arm64`. That run predates the
  [masking](#after-a-direct-fill), which wasn't tried with a real site or
  model, nor were [codes in chat](#one-time-codes-in-chat).

## M4 app and device keys

[ADR 0018](adr/0018-m4-app-client-shell-and-device-credentials.md)
(proposed) adds the engine-served web client and the native shell. The
owner directed on 2026-12-19 that device keys survive a restart and how
they are stored
([ADR 0007](adr/0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys)).
The details are in the [implementation table](#implementation-boundaries).
Known risks:

- **Same-origin script reads the key.** The non-extractable Web Crypto key
  only keeps the key material from being exported. Any script that runs in
  the engine's origin can ask the browser to decrypt the stored device key,
  and can use the key the running app holds in memory. That includes a
  script injected through a bug, a tampered web build or engine image, and
  a browser extension allowed on the page. The content security policy
  (own origin only, no inline script) narrows injection; it does not
  protect a key against script it allows. There is no guarantee against
  same-origin JavaScript.
- **`localStorage` fallback.** Where IndexedDB or Web Crypto is missing
  (for example a LAN `http://` origin, which browsers treat as an insecure
  context without `crypto.subtle`), the device key is stored in clear in
  `localStorage`, readable by same-origin script and by anyone who can read
  the browser profile on disk.
- **Plain HTTP.** On `http://` the page, its scripts, the pairing token,
  and the device key travel in clear. Anyone on the network path can read
  the key, or change the page to add script that reads the stored key
  later (see [Local network transport](#local-network-transport)). Use
  loopback, a trusted LAN, or HTTPS.
- **Origin binding.** Browser storage, and the native shell's one
  trusted origin at a time, are bound to scheme, host, and port. Opening the
  engine under another address, port, or scheme starts unpaired; pairing
  there creates a second device, and the key stored under the old origin
  stays valid until it is revoked.
- **Choosing the server** on iPhone, Mac, and Windows
  ([ADR 0114](adr/0114-choose-the-server-in-the-iphone-and-mac-app.md),
  proposed). Only a person can choose whom the app trusts, on a screen that
  is part of the app. The engine's page can open that screen, also when
  changed by someone on a plain-HTTP network, but cannot fill in an address
  or learn the others. It can choose only between fixed messages there, such as
  that pairing is needed. The setup checks catch mistakes but do not identify
  the engine. On a normal restart the app opens the saved origin without
  those checks ([ADR 0124](adr/0124-open-the-saved-server-directly.md),
  proposed). If another service takes over that exact origin, even a page
  that would fail the checks can now run there and use that origin's native
  commands, including reading its device key. The 12-second timeout helps
  recover from a failed start; it does not prevent that access. No other
  origin's key is available. Use HTTPS or a network you trust, and take
  the address from your own engine, not from a message. A change neither
  deletes nor revokes the key of the earlier server: before you give the
  device away, revoke it on every engine it was paired with. On Apple devices
  it does end the earlier engine's [notifications](#notifications).
- **Windows WebView2** ([ADR 0179](adr/0179-windows-app.md), proposed).
  `http://tauri.localhost/` and its `index.html` are the bundled setup page,
  not a server on the network. Only that page in `main` during setup can
  ask for the address or connect. Other paths, ports, queries, fragments,
  and the local node review are not the setup page. Never put a pairing
  link in the build or environment. Only the bundled setup screen can call
  `paste_pairing_link` without arguments. The **Paste link** action reads
  the clipboard once and accepts only a complete, validly formed link.
  No general clipboard command, automatic connection or token in an error.
  A substituted link can still lead to a different server. Check the
  origin before connecting; Windows clipboard history or sync may keep a
  copy. The `data-croffle-windows` marker selects the interface, not
  permissions. WebView2 recovery opens only Microsoft's fixed page at
  the user's request. Use only trusted builds; see [installer signing](#native-app-updates).
- **Pairing link as the server address** on iPhone, Mac, and Windows
  ([ADR 0152](adr/0152-pair-with-the-server-address.md), proposed). One paste
  chooses the server. [First owner setup and member invitations](#pairing-with-a-profile)
  also need a profile on the engine's page before pairing. Treat the link as
  a secret until used or expired, including in clipboard history. Verify
  the address independently: pasting a link trusts that server.
  Whatever answers at that origin gets the token,
  over plain HTTP also anyone on the network path. An address alone gives no
  access, and a stored key is replaced only after you agree.
- **Message links.** A link is the engine's origin, the chat number, and
  the message's event cursor; it holds no message text, title, pairing
  token, or device key, and has no expiry. It is an address, not a
  permission: the page looks the message up with its device key, and an
  unpaired browser gets only the pairing page. Every active device can
  already read every chat, so a link neither widens nor narrows what a
  paired device sees. Whoever gets the link learns the engine's address
  and those two numbers, and it may stay in browser history, clipboard
  history, or wherever it is pasted. Over plain HTTP the clipboard API is
  missing, so the app uses the browser's older copy command, or shows the
  link to copy by hand; opening an `http://` link has the plain HTTP risks
  above.
- **Settings links.** The address of one open channel, node, device,
  account, or MCP server is no permission either and can stay in the same
  places. Whoever gets it learns the engine's address, that entry's kind
  and ID, and the tab or panel, and nothing of its name or content. One
  that opens a waiting node's "Review" grants nothing: that takes "Approve
  node" on a paired device. An
  incoming webhook's ID is also part of its `/hooks/{id}` address, which
  takes only deliveries signed with its secret (see Incoming webhooks).
- **Screen and browser links.** An address such as `/chats/16/screen/3` or
  `/chats/16/browser/default` is no permission either. Opened on a paired
  device, it connects the view at once, like "Open": what is on that
  screen or page shows without another tap, and a computer's view takes
  the node's only viewer slot. The relay checks the device key and the
  node's grant as always. The view is pinned, so it does not close by
  itself after the bot's work, and view-only; "Take over" and "Take
  control" are never part of an address. It holds the numbers of the chat,
  node, and bot, not a tab, title, or URL of the browser, and cannot make
  a browser load anything.
- **New chat links.** `/chats/new?bots=7,3` only chooses recipients, and
  holds no message, draft text, model, or account. Nothing is sent or
  created until the user sends, so check "To" when the link came from
  someone else.
- **Query strings.** The only page parameter is `bots` on `/chats/new`,
  and it holds bot numbers only. The engine answers a page address with
  any other query by a `303` to the bare path, or to `/chats/new` with its
  one valid `bots` list, without repeating anything else of the query; an
  invalid or repeated `bots` is dropped too. The app does the same when it
  opens or changes a page. The first request still carried the whole
  query, so it may be in browser history or a proxy's log, as the bot
  numbers of a new chat may be: never put a secret there. Pairing tokens
  stay in the fragment, which browsers do not send. Of the app's own
  requests only `GET /api/usage` has a query: a time zone, days and the lists
  it asks for. The engine logs none.
- **Persistent keys.** A key stays on the device until it is revoked, the
  user disconnects, or the engine answers `unauthorized`. Anyone who uses
  that browser profile or device, or copies the profile, can act as that
  device. There is no expiry, rotation, or local unlock. Revoke lost or
  shared devices in the app (any active device can) or with
  `croffle-engine revoke`.
- **Shared revocation.** Any active device can revoke every device,
  including the one in use and the owner's other devices. A stolen key can
  therefore lock out the owner's devices; the operator CLI can always pair
  a new device.
- **Device details** ([ADR 0042](adr/0042-device-list-details.md),
  proposed). Every active device, and so a stolen key, sees the last
  address, coarse client label, and pairing and connection times of
  every active device and node. The address is only the last one the
  engine saw after the ingress check: behind NAT, a VPN, or a proxy it
  is the gateway's, several devices may share it, and it may have
  changed since; it says nothing reliable about location. The label is
  derived from a `User-Agent` header the client controls, so it helps a
  person recognise an entry but proves nothing about the device. An
  entry is listed while its key is accepted, not while it is connected;
  the app shows "last connected" times, never an online state. Devices and
  nodes paired before the upgrade have no details until their next
  authenticated connection, and nodes never have a label. Addresses
  are personal data kept in clear in PostgreSQL while the device is
  active, and in database backups; only the latest value is kept, and
  it never goes into logs, events, or telemetry.
- **Node names** ([ADR 0072](adr/0072-node-names.md), proposed). Every
  active device sees each node's host name, which may contain a person's
  name or an internal domain. A node reports it itself, so it proves
  nothing about the computer, and two nodes may share one; only the
  number selects a node, and the app does not show it
  ([ADR 0083](adr/0083-names-instead-of-internal-ids.md), proposed). A
  name set in the app hides the host name in lists but does not stop the
  node from reporting it.
- **Removal on revoke** ([ADR 0042](adr/0042-device-list-details.md),
  proposed, deletion directed by the owner). Revoking deletes the
  device's or node's row, with its key hash, details, and a node's
  grant; migration `0023` deleted the rows revoked before it, and an
  engine from before it that still runs during an upgrade has its
  revocations turned into the same deletion. Only the device's number
  stays, in `croffle.actors` and in the history that names it, so
  after a revoke croffle can no longer tell what that device was, when
  it was paired or revoked, or who revoked it. A revoke cannot be
  undone; the removed rows survive only in older database backups.
- **Mac app: files instead of the Keychain**
  ([ADR 0150](adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md),
  proposed; directed by the owner). The device key, the linked node's record,
  and the notification registration are unencrypted files that only the user's
  account can open.
  - **Any program of that account can read them without a prompt** and act as
    this device. A bot with Shell on this Mac can too, and with the device key
    could approve its own requests, which its approval settings do not prevent.
    Turn Shell off for the node if that matters. The node's file actions leave
    out all of `~/Library`.
  - Administrators, and anyone with the unlocked disk, can read them. Use
    FileVault. Backups such as Time Machine contain them, and a copy works
    until the device is revoked.
  - **Updating from an app that used the Keychain** leaves the Mac unpaired.
    The engine keeps the earlier device and its node, whose keys stay valid in
    the old Keychain entries. After pairing again, revoke the earlier device in
    Settings → Connections → Devices; the app does not do that or offer it.
  - Removing the app leaves the files. Choose "Disconnect" first, then revoke
    the device.
- **Native credential store.** On iPhone, Linux, and Windows the native shell
  stores the key only in the OS credential store and, as with the Mac's files,
  fails closed when it is unavailable. Any process
  that the OS lets read that store entry (for example the same user's
  processes on a Linux Secret Service without per-application access
  control) can read the key. The key commands are offered only to the
  main window on the configured engine origin, with the read-only quick-chat
  exception [below](#desktop-quick-chat); a compromised engine or
  plain-HTTP attacker who controls that origin's script can still call
  them. On iOS such a script can also call `ios_theme` and `ios_haptic`:
  it can change the light or dark appearance and play haptics while the
  app is in front, whether or not the user did anything, since only the
  app's own page code ties haptics to user actions. Neither command reads
  or returns data. With `mcp_sign_in` it can start a sign-in to a registered
  MCP server and open the page the engine answers with
  ([MCP servers](#mcp-servers)). For `ios_notifications`, `macos_notifications`,
  `macos_notify`, `notification_key` and `notification_open` see
  [Apple push](#apple-push); for `android_notifications` and the shared
  commands on Android see [Android push](#android-push). The same script
  can set a misleading icon count via `set_unread_count` on these three
  platforms and Windows (see [Notifications](#notifications)).
- **Screen takeover.** Takeover sends the user's mouse and keyboard input
  to the node's desktop. Preview is a viewer state, not a security
  boundary. Even the Windows built-in node's additional takeover signal
  comes from the viewer. The relay allows one viewer per node, but
  takeover does not lock out `computer` actions or a local user. noVNC
  asks for a VNC password when the server requires one; the app does not
  store it, but it travels inside the relayed stream, in clear on plain
  HTTP.
- **Failed save after pairing.** If the key store refuses a key after the
  token was redeemed, the app revokes the new device with that key. When
  the revoke cannot reach the engine (network loss, engine stopped), the
  new device stays active and its key exists only in that app's memory
  until the page closes. The app says so; revoke the device from another
  device or with `croffle-engine revoke` (`croffle-engine devices` lists
  the newest entry last).
- **Not verified.** Browsers other than the Chromium used by the
  end-to-end demo, the native shell on Windows or Android, or on macOS
  and iOS beyond the screens listed under
  [Implementation boundaries](#implementation-boundaries) (a release
  build paired only on Linux under Xvfb with a throwaway Secret Service),
  real OS credential stores, and mobile WebViews beyond that iPhone screen.

### Desktop quick chat

The Mac/Windows quick-chat direction and pictures were owner-approved on
2026-12-31; the following is the security contract drafted in proposed
[ADR 0386](adr/0386-quick-chat-from-a-desktop-shortcut.md), not a claim of
real-OS verification. It is a narrow exception to the single engine window
and main-only key/preference reads described above; writes stay main-only.

- The secondary `quick-chat` window loads only `/` at the active engine
  origin, without URL parameters. It has no pairing or server-selection flow.
  Native authorization checks the calling window and exact active origin,
  not the page's platform or quick-window marker.
- A dedicated scoped capability permits read-only `load_key` and
  `load_preferences`, `quick_chat_window` with fixed input, picker, chat,
  open and window-control actions, and Tauri core dragging and internal
  toggle-maximize for drag regions. The secondary cannot save or clear keys,
  save preferences, register global shortcuts, manage the linked node or use
  other main-only commands. Only the paired main page calls
  `set_quick_chat_shortcut`; an OS registration refusal rejects that call.
- Open in app hands off only a chat number or bot numbers, never text, secrets
  or an arbitrary URL. It neither sends a message again nor grants access.
  Normal device authentication, workspace checks, approvals and revocation
  still apply.
- Unsent text is not transferred to main or saved to preferences, URLs or web
  storage. Open in app hides the quick window while it holds unsent text in
  memory; otherwise it closes. Hidden is not erased: reopening exposes that
  draft again, and closing the window or ending the app can lose it.
- The secondary reads the same active device key and is another trusted
  engine-origin page, not a security sandbox. A compromised engine,
  same-origin script or plain-HTTP attacker can use that key with the paired
  device's authority. The shortcut and small window add no local unlock or
  new protection for chat content.

Global shortcut registration and conflicts, focus, native controls and real
macOS/Windows behavior remain unverified here.

### Links out of the app

[ADR 0293](adr/0293-links-that-open-from-the-app.md) (proposed; not tried on a
real device). A link's address can come from an AI, another person or a page
that a bot read, so the shell decides itself what leaves the app:

- **Only from the engine's page.** The main window has to show the started
  page of the open engine. The launcher cannot open links this way, and
  addresses of engines opened since the app started are never passed on, which
  keeps used pairing links in the page's history inside.
- **What opens at once:** `http` and `https` without user name or password,
  `mailto` and `tel`.
- **What asks first, each time:** every other scheme. The question comes from
  the app, not the page, shows the address (at most 200 characters), and
  Cancel is its default. Agree only if you trust the link: an app can act on
  what its address says.
- **What never opens:** scripts, inline content and local files, Tauri's
  internal schemes and hosts, network file systems, Windows handlers with
  known abuse, and a few more. The list with its reasons is `REFUSED` in
  `native/src/links.rs`. It cannot be complete: an app with an unsafe scheme
  of its own is only as safe as your answer.
- **Limits.** An address has at most 8 KiB. Spaces, quotes and similar
  characters are escaped, and escaped control characters are refused outside
  of web links, except tabs and line breaks.

The shell cannot tell a click from a script. Someone who changes croffle's
page over plain HTTP could open web pages, a prepared e-mail or a call screen
unasked. The shell neither logs an address nor returns it to the page. On Mac
and Linux it is briefly visible in the local process list, and the browser
keeps it in its history. On Android other apps' links stay closed.

### Native app updates

The phone requests the two versions from the current engine without a
pairing token or device key. A malicious engine or someone changing plain
HTTP traffic can suppress an offer or provoke a rate-limited prompt.
This is not an access check. Only the app build chooses the App Store
listing or Google Play package. The store controls eligibility and
installation. No update command is exposed to the engine's page.

For [direct Mac builds](../README.md#native-app-updates), only a menu
action contacts the release feed. A configured Windows x64 NSIS install
also checks once at startup, including a login start. That discloses a
request to the feed host even if no update is accepted. The engine
supplies neither feed nor key. Custom feeds and packages must share an
HTTPS origin; no redirects.
Use a dedicated host. GitHub Releases is the only redirect exception:

- On `https://github.com`, the latest feed may redirect once to a tagged
  release in the same repository with the same asset name. Package URLs
  must name that repository and the exact tag `v<feed version>`. Use
  simple unescaped tag and asset names (ASCII letters, digits, `.`, `_`,
  `-`), no credentials, query or fragment.
- Either asset may redirect to
  `https://release-assets.githubusercontent.com/github-production-release-asset/…`
  with a signed query. That response must be final. Never put expiring
  download links in the feed or logs.

Hosts see request metadata and control availability. The feed itself
is not signed. Protect the Tauri signing key separately from the host:
anyone with it could sign a
replacement app, including the bundled node. Use separate feeds and keys
for different bundle identities. A signed version must match the offered
version. Tauri verification does not replace Developer ID signing and
notarization. Keep signing secrets out of source, app builds and logs.

On Windows the [manual workflow](quality.md#windows-desktop) provides
unsigned test artifacts. Same-run hashes detect damage, not who built
them. Use an independently trusted signer for distribution. The
[local signing steps](../README.md#signing-windows-installers-and-updates)
verify the expected Authenticode signer and timestamp for the app, node
and installers. That does not ensure SmartScreen will allow them.
The Tauri key is separate. Sign the final Authenticode-signed NSIS
installer and its version with that key, not an earlier copy. After
local consent the app checks the download's signature and signed version
before stopping the node and handing off to the installer. Do not rely
on Authenticode alone for updater verification or on updater signatures
for first installs. MSI and unpackaged copies are not updater targets.

## M5 services

[ADR 0019](adr/0019-m5-channels-hosted-push-and-telemetry.md) (proposed;
the channel transport, command policy, room binding, and telemetry
defaults directed or approved by the owner) adds optional channels and
telemetry. Its OLLO login and push are removed
([Notifications](#notifications)). The details are in the
[implementation table](#implementation-boundaries).
Known risks:

- **Untrusted channel text in the conversation.** Anyone who can post in
  a linked room can put text into the receiving bot's primary chat,
  attributed to the sponsoring device and stored in PostgreSQL. The app
  does not show it ([ADR 0087](adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md),
  proposed), so nobody sees there what a room sent.
  It cannot run actions, approve, or send messages. Since M6 the agent can
  read the last 10 messages with `/recent`, labelled as untrusted data,
  so a message can try to steer the model (prompt injection); whatever
  the model then requests still passes the risk classifier and
  approvals.
- **Outbound text classification.** `/say` and `/react` are gated only
  when the classifier recognizes them as sensitive: control characters,
  credential words (`password`, `passwd`, `secret`, `token`, `api key`,
  `api_key`, `apikey`, `private key`, `credential`, `authorization`,
  `bearer`),
  `-----BEGIN` markers, URLs with `user:password@`, secret-named variable
  references (`$TOKEN`, `%API_KEY%`), the credential file paths of the
  node classifier, runs of 64 or more hex digits in either case (the
  shape of croffle's pairing tokens and device and account keys, also
  inside `#pair=` links), and runs of 24 or more characters mixing upper
  case, lower case, and digits. A `/react` message ID or emoji of that
  shape needs approval too. It is a heuristic: shorter hex or numeric
  secrets, split or encoded secrets, and the meaning of the text are not
  detected, so such text goes to the linked room without approval. False
  positives only ask for approval. All of this applies in manual mode;
  in the default auto mode risky text is sent like other text
  ([Approval mode](#approval-mode)).
- **Fixed destination.** Messages go only to the one linked room per
  platform. In manual mode a risky message's approval is bound to the
  room that was linked when it was requested; a changed room makes the
  dispatch fail
  with `conflict` instead of sending elsewhere. Reconfiguring a room does
  not remove events already received from the old one.
- **Provider tokens.** Channel tokens live in clear in the environment
  (`.env`, the container), are not sealed at rest, and are visible to
  `docker compose config` and `docker inspect`. Anyone who has them can
  read and post as the bot. The Telegram token is part of every Bot API
  URL; the engine never logs those URLs and turns off the HTTP client
  libraries' logs, but a proxy or packet capture outside the engine could
  record them.
- **Sponsor.** Channel events act as the sponsoring device. Revoking it
  stops intake and sending until `CROFFLE_CHANNEL_DEVICE` names another
  active device and the engine restarts; a new sponsor must also set the
  room variable of every enabled platform, so saved rooms are never
  silently carried over to another device.
- **Single consumer.** Two engines with the same channel configuration
  would both receive and acknowledge; there is no lock between instances.
  A Telegram webhook or a second poller makes long polling fail.
- **Egress.** Since M6 the engine has unfiltered outbound access by
  default, not only to the providers (see
  [M6 engine egress](#m6-engine-egress)); with
  `deploy/compose.isolated.yaml` no configured service can connect.
- **Telemetry.** Reports carry the event kind and the engine version; the
  collector still sees the engine's network address and the time of each
  report, which croffle cannot hide. Reports are sent only by the app,
  after an answered, enabled preference, to an operator-set endpoint; the
  app reports a crash only as the category `app_crash`, without message
  or stack.
- **Not verified.** Any real Slack, Discord, Telegram, or collector
  call, real provider limits and error behavior, and a deployment with
  egress.

## Personal Inbox

[ADR 0172](adr/0172-personal-inbox.md) (proposed). Only an active paired
device can access its account's `GET /api/inbox` or change its read marks
(`POST` with `read`, up to 100 item IDs) or mark a failure handled
(`resolve`, one ID). These changes affect all the account's devices.
Neither operation answers a question or authorizes anything. Decisions
still go through the original request and its access checks.

The database ends a chat query of the Inbox after three seconds. The read
or change then answers `unavailable`, never an empty or partial Inbox, and
records nothing. Simultaneous reads of one account with the same entity tag
share one result; it is not kept for later requests, and accounts never
share one.

Previews can disclose private conversations to anyone using a paired
device. Treat names and excerpts as untrusted. Don't include channel
messages or private reply drafts. A channel approval uses session `0`,
not the hidden conversation's number, and names no chat, sender or action.
The seven-day window for ordinary activity does not delete history or
backups.

Besides the excerpt, an item has the following
([ADR 0327](adr/0327-the-inbox-beside-the-chat.md), proposed). The feed goes
only to the account's own paired devices, which can already read these chats
and rooms.

- `sender` and `chat`: who wrote, and the chat or room alone. A bot of the
  account has its ID and a person their account ID; another person's bot has
  none. The owner of a bot asked in private gets the requester's name but no
  account ID.
- `unread`: how many occurrences of the group came after the last one marked
  read. The engine stores no other reading history for it.
- `action`: the complete text of a pending approval, exactly as on the card in
  its chat, so that it can be decided from the Inbox. It is never shortened: a
  text over 2000 characters or one the secret guard refuses is `null`, and the
  request can then only be reviewed in its chat. It is also `null` for a channel
  approval and once the request is decided. A decision goes through the same
  approval and its access checks as in the chat.

None of these fields is used for alerts, alert previews or logs.

What the engine writes itself, such as why a reply failed, is in the language
of the device that asks ([Notifications](#notifications)). A change of the
language changes the `ETag`, never an item's ID or whether it was read.

[Secure form dispatches](#vault-and-secure-forms) and values typed on a
node's desktop appear for up to seven days while among the latest 100
Vault activity entries. Inbox distinguishes automatic from interactive
use and a form from desktop typing. No notification tells of them.
Ordinary reply or question previews may still name sites and accounts.

For [private Ask questions](#one-to-one-with-a-friends-bot), only the
requester's confirmation can create an item or alert for the bot owner.
That request can count as pending even though the conversation never
appears among the owner's chats or unread messages.

`POST /api/chat/read` ([ADR 0287](adr/0287-chats-read-on-one-device-are-read-on-all.md),
proposed) lets an active paired device record how far a chat or shared room
of its own account was read. The `chat_read` event shows the account's
devices which device read which chat and when. It has no message text, stays
out of history and the AI's context, and is not sent to other members of a
shared room or their engines. Once rooms are read from the log, how far
someone has read a room with several people is shown to its other members, see
[below](#friend-and-group-chats-in-the-chat-log).

### Friend and group chats in the chat log

The original of each room stays in the engine's directory and in every
participant's own copy. The engine copies the posts from there into the log and
compares all copies at its start and once a day. The app reads the log only while
all agree. A copy that differs is replaced, and until a comparison finds no more
difference everything is read from the originals, as in the older versions. The
engine's log then names the room ID, never a text. An operator can
[switch back](../README.md#pairing-and-operator-commands) too.

- **Who gets them.** The chat list, archive, search and quoted posts return
  the rooms of the asking account alone, and only on a connection of the app
  that says it shows them; `/manage` and older pages do not get them. A bot's
  owner does not see a private chat with that bot. Taking back, forking and
  organizing by a bot are refused there.
- **What bots get.** No room post is recalled in another chat, found by
  `/history`, used to name or file chats, or learned from. A bot that is asked in
  a room gets the latest posts of that room, as untrusted data.
- **The engine's own copy** of every room, with its images and files, is in the
  workspace of the original account, also of rooms that this account is not in.
  Only marks and the queries keep it out of that account's lists, search and bots.
- **What is no message.** Confirmations and refusals of a bot's offer are only
  for the engines. They are not searched, counted as unread or shown in the
  list. Neither is a changed name.
- **Read numbers.** Each member sees up to which post the others have read,
  also on other servers, and there is no setting to turn that off. It starts
  with what was read before. It holds no time or device. A private chat with a
  friend's bot has none, and nobody gets one after leaving. A dishonest server
  can report wrong numbers for its own people only.
- **Typing** is sent to the present members while someone writes, at most
  every 2.5 seconds, and never stored. It is not sent for a private chat with
  a friend's bot.
- **Names.** Anyone who can write in a room can rename it for everyone. The
  room shows who did. If a member's server is too old for that, nothing
  changes and the app tells whose.
- **Images and files.** They have the limits and checks of any other chat, and
  a name that looks like a credential is refused. Every member's account gets
  its own copy, private to its workspace. The engine keeps one more per room
  until the room is deleted, so that someone who joins later gets them too,
  also after their author left. A friend's bot that answers a question gets its
  images and up to 16 KiB of text of its files, as data and not as
  instructions.
- **Editing and deleting.** People edit only their own messages and delete only
  those and what their own bot answered. One person can edit and react to one
  message at most 64 times. The latest text is the only one that
  the app, search, the list, quotes, the Inbox and bots get. Deleting takes the
  post with all its edits and pictures out of all of these, for every account
  at once and for good; undoing, copying or repairing a chat does not bring it
  back. It is not erasure: the engine keeps the text and its files in its
  database and in backups, and so do other servers, which a dishonest one can go on
  showing. AI providers keep what they got.
  A server that joins later gets a placeholder instead of the text. Of an edited
  message it also gets the earlier texts, which it does not show. Someone who
  left before the deletion keeps what they had. A question deleted while it is
  open is withdrawn, and an answer to it is not posted.
- **Alerts.** On a device with notifications on, every new post by someone
  else alerts once, whatever its categories are, unless the chat is **Muted**,
  which also silences mentions. In a hidden chat only an offer to you or a
  mention does. In a private chat with a friend's bot, its answers follow the
  replies setting and an offer is Important, as with your own bots. The first
  reaction of each person to your post alerts you like a reply; edits,
  deletions and other reactions alert nobody. The text is fixed: it names no
  person, room or excerpt. Your own posts, history from before you joined and
  what arrived before the change never alert.

## Notifications

[ADR 0127](adr/0127-notifications-on-mac-iphone-and-web.md),
[ADR 0130](adr/0130-notification-previews-and-opening-the-chat.md),
[ADR 0131](adr/0131-automatic-notification-previews.md),
[ADR 0139](adr/0139-notification-quick-actions.md) and
[ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
(proposed); see [setup](../README.md#notifications-optional).
“Notify this device” starts **off** per paired device. Only an explicit
action to enable it requests permission; starting the app, synchronizing
or renewing does not. A refusal requires changing the site's or app's
permission, not repeated prompts. The AI cannot enable notifications.

- **Gateway selection.** The Dokploy template and `pnpm dev` supply
  `https://gw.croffle.app` when `CROFFLE_GATEWAY_URL` is unset. Regular
  Compose has no default gateway. An explicit empty value disables gateway
  sends. The configured origin must match the signed native app. The
  default alone causes no gateway traffic without device opt-in. The
  gateway sees the push token, alert kind and timing. [Web Push](#web-push)
  bypasses it, including over HTTPS through [Dokploy ingress](#dokploy-ingress).

- **Hidden chats** ([ADR 0360](adr/0360-hidden-chats.md), proposed) raise no
  alert for a reply, also with **Always**, but for one to a due reminder. Their
  approvals, questions and failures alert as usual, failed work between bots
  included.
- **Delivery preferences.** Paired `GET`/`POST /api/inbox/alerts` reads
  or changes this device's categories and up to 4096 chat or room
  overrides. Each override applies to all categories. Read marks shared
  across devices don't suppress delivery. A tab also reports its focused
  view there: Inbox, a chat or room ID, or none.
  This tells the engine which conversation is open. The report expires
  after 45 seconds without renewal, and for a phone registered with
  `push_only` once its last connection closed
  ([ADR 0411](adr/0411-alerts-in-an-open-phone-app.md), proposed). It can
  suppress alerts on that
  device even for **Always**. It grants no access and proves neither
  reading nor consent. A lost update can silence or allow an alert.
- **Computer in use** (proposed
  [ADR 0308](adr/0308-hold-phone-alerts-while-using-a-computer.md)).
  Devices report recent input to the same route with
  `{"input_ms_ago","view","computer"}`: how long ago, 0 to 60000 ms, and the
  croffle view it was in, or `null` for input elsewhere. The engine learns only
  that a paired device had recent input and which view it was in. It keeps
  only the latest times, not a history, and logs none of it. The Mac and
  Windows shells tell the page only that there was input, with the event
  `croffle-input`: no app names, keys or positions. They install no input
  hooks and need no extra system permission.
  - Alerts for phones wait in the database while a computer is in use, for
    at most 24 hours. Everything is checked again before sending, so a
    revoked phone gets nothing. The gateway and push services learn nothing
    new except different timing.
  - A report grants no access and proves neither reading nor consent. Any
    paired device of the workspace, or script on its page, can send false
    ones and so delay or stop alerts on the phone. Don't rely on an alert for
    something urgent.
  - `phone_after` (1, 3, 5 or 10 minutes) on the same route applies to the
    whole workspace. Any paired device can change it.
- **Language.** The app reports its language to the same route with
  `{"language":"en"}` or `{"language":"ko"}`; the answer is `{"ok":true}`.
  Migration `0170` keeps it on `croffle.devices`, `en` until reported. The
  engine writes the labels and fixed texts of that device's alerts and Inbox
  in it. Names, messages and questions are never translated.
- **Inbox alerts.** Friend and shared-room activity (once rooms are read from
  the log, posts [alert as such](#friend-and-group-chats-in-the-chat-log) and
  only a request to a bot's owner does here) and actionable
  failures use fixed generic text, not the Inbox excerpt, and offer no
  quick reply. They can reveal that something happened and when. They
  aren't delivered by chat cursor. They use `answer_needed` with an
  `inbox` destination in the protected payload. A Mac registered for
  gateway push skips local delivery of these alerts. An open iPhone or Android
  app shows them in its page, as it does the others, since it drops its pushes.
- **Test notification** (proposed
  [ADR 0393](adr/0393-send-a-real-test-notification.md)). The RPC method
  `NotificationTest`, `{"web":bool}`, needs an active device key and pushes
  one alert to the calling device only; no argument names another. It carries
  a fixed text, no chat content, and uses the stored registration, its
  encryption and its push service. Delivery preferences, foreground views and
  holds for phones do not apply to it and are not changed. It is tried once.
  - The answer is `{"result":"sent","generic":bool}`, `not_configured`,
    `not_enabled`, `gone`, `refused`, `unavailable`, or
    `{"result":"too_soon","retry_after":<seconds>}`. `sent` means that the push
    service took it, not that the device showed it. An expired registration is
    removed as after a real alert. No token, URL or error text of the push
    service is logged or answered.
  - A device can have one sent every 30 seconds in each engine process, kept
    in memory. The engine waits 8 seconds before it sends to a phone app, and
    checks the registration after that, so a revoked phone gets nothing. The
    result, never a token or URL, stays in memory for 10 minutes and is told to
    the same device only.
  - The gateway sees an ordinary `answer_needed` alert. A Mac or Windows app
    and an HTTP tab show the test themselves and send no push.
- **Local Windows alerts** (proposed [ADR 0212](adr/0212-windows-desktop-and-screen.md)).
  Only the active engine in the main webview can call `windows_notifications`
  (action and pairing binding, no binding needed to disable, returns a
  boolean), `windows_notify`, `notification_open` and `set_unread_count`.
  `windows-notifications.json` keeps only the origin and non-secret
  binding. No push registration, `notification_key` or WebView2 site
  notification permission. A changed page on that origin can call the
  commands too: neither its opt-in request nor its preview text proves
  who sent an alert. Clicking in the running app checks the pairing,
  never executes an action or opens a supplied URL. Windows can retain
  previews. Clearing history on quit, disable, server or key change is
  best effort. The taskbar overlay needs opt-in and OS permission,
  shows up to 99+, and has no push estimate.
- **App icon** (proposed [ADR 0170](adr/0170-unread-messages-on-app-icons.md)).
  On iOS, Android, macOS and Windows only the main webview at the active engine
  origin can call `set_unread_count` with `{"count":3}` (an unsigned 32-bit
  integer; zero clears; no return value on success). This cannot request
  permission or opt the device in. The icon can disclose activity even
  with previews hidden by the OS. Native badge state adds no chat text,
  chat identifiers or web storage. The page sends the total, not a read
  receipt. Only a `reply_finished` push authenticated for the current
  pairing can increment the estimate, never an untrusted payload field.
  The engine and gateway receive no count. Turning notifications off,
  disconnecting or switching servers clears the badge count.
- **What can be seen.** Previews are automatic, including on devices that
  previously hid them. A bot name, chat title, indication of a schedule or question,
  and the start of a reply's last message or of a question can appear on lock screens
  and in notification history. Treat them as untrusted, potentially
  sensitive text. Removing Markdown, controls and invisible characters
  does not remove secrets or prevent misleading text. The engine sends
  plain text, up to 96 Unicode scalar values for the title and 120 for
  the body, not images, a schedule's prompt or an AI summary. System
  settings can limit lock-screen display, not what the device receives.
  Turning notifications off cannot recall alerts already sent.
- **Chat titles.** An alert names the chat before the bot, as in “Trip · Atlas”.
  A one-to-one chat without a title goes by the start of your first message in
  it, as in the chat list; one that still has the title “General”, or starts
  with a `/` command, by the bot alone.
- **Approvals.** An alert for a waiting approval says “Approval needed”, the
  bot and the chat's title, and only that there is a request to review:
  never the action, its arguments, a server or an address. It offers no
  approve, deny or reply; a decision needs the paired app with the full
  request in view. An approval that was decided or ended before the alert
  goes out sends none, but one already shown is not taken back. It comes
  whatever started the turn, also a schedule, another bot or a connected app.
  For a request
  from Discord or Slack the alert names only the bot, carries `session_id`
  `0` instead of the hidden chat's number, and opens “Channel approvals”.
  Whoever may use a bot in a channel can thereby cause alerts on your
  devices.
- **Pairing binding.** Paired `GET /api/notifications/binding` returns only
  `{"binding":"<BINDING>"}`. The random, unique 32-character lowercase hex
  value identifies the pairing across app launches. It is not a secret
  or an authorization token. The upgrade keeps `notification_binding` on
  `croffle.devices` from migration `0075` but removes `notification_previews`.
  There is no writable preview preference.
- **Alert lookup.** Paired `POST /api/notifications/preview` takes
  `{"cursor":"<POSITIVE_DECIMAL>"}` for a chat event or
  `{"item":"<ITEM_ID>"}` for an additional Inbox alert. The engine checks
  eligibility for this device and returns `kind` (`reply_finished` or
  `answer_needed`), `session_id` (positive decimal string, `0` or `inbox`),
  `binding`, `title` and `body`, and where they apply `scheduled`
  (only `true`), `approval` (only `true`, never together
  with `question`) and `question` (`request_id`, 32 lowercase
  hex, and `mode`: `text`, `boolean` or `choice`). `session_id` `0` occurs
  only with `approval`. No
  caller-supplied text or destination. Invalid or ineligible
  cursors or items give `400`. Both routes use the calling device's active key,
  not a node key, and the normal JSON, `Origin`, 1 KiB and `no-store` rules.
- **Clicks.** Only navigate within the current engine to
  `/chats/<session_id>`, `/chats/inbox`, or for session `0` to “Channel
  approvals”, never to a supplied URL. Check the binding against
  the current pairing before navigating; a click for an earlier server or
  pairing does not select a chat. No reply, approval or pairing is implicit.
- **Quick actions.** A Mac alert and the notice in an HTTP tab can take a
  reply, or the answer to a question the engine marked as simple. Web Push
  offers only “Open chat” and “Dismiss”; its worker has no device key and
  cannot answer. The request ID is not a credential.
  - The paired page sends, after checking the binding against the current
    pairing on the same engine. A reply goes to that chat. An answer goes to
    `POST /api/asking` for that exact request in that chat, after reading it
    again: never to the newest question instead. If it is closed, the answer
    is refused and does not become a message.
  - An action never approves or picks a default. As in chat, the bot can
    later select an answer to remember during that same turn. A
    reply that may be a `/` command is refused. After a failure nothing is
    sent again by itself; an uncertain send may have arrived, so check the
    chat first. For a Mac alert the error shows only in the app window.
  - A question that depends on more than the alert shows, does not fit in it
    or is refused by the secret guard gets
    [no quick answer](adr/0139-notification-quick-actions.md#decision). This
    is no protection from a misleading question: open the chat when in doubt.
    As in the card, never enter a secret.
  - croffle does not log typed text or keep it in web storage. A response
    from a Mac alert waits in memory for the connection and is discarded on
    quitting or changing servers. macOS is asked to require an unlocked
    device for replies and answers, and handles what you type into its
    alert. Over HTTP, both are as exposed as the chat itself.
- **Live only.** A connected Mac can show a local system alert without a
  push registration. An HTTP browser tab can show an in-page notice only:
  no OS permission, worker, or push, including on localhost. It stores
  `croffle.tab-notifications` in `localStorage` only while enabled
  (`enabled`, formerly `true`), or remembers it only for the page when
  storage fails. Opt-out or Disconnect clears the choice. HTTP tabs and
  local Mac alerts initialize categories with `legacy:true` for existing
  opt-ins, without replacing saved categories. Both paths look up chat
  alerts by cursor only for opted-in
  live events, never history or reconnect replay. An HTTP connection exposes
  both chat and lookup to network attackers. A closed, disconnected, or
  suspended client can miss a live notice.
- **Revocation.** The engine checks the pairing and registration before
  each push attempt. Revocation deletes that device's registration rows;
  an alert already accepted by a provider may still arrive. There is no
  delivery guarantee: queues, providers, the OS and browser may delay or
  drop an alert.

### Apple push

The separate gateway follows
[ADR 0121](adr/0121-send-tokens-that-carry-the-phones-address.md) (proposed)
for the iPhone and Mac apps. Both register as `apns` with the appropriate
environment and topic `app.croffle.client`. Only the gateway holds the
publisher's APNs sending credentials. Without a matching push build,
signing profile and configured gateway there is no APNs delivery.

On Mac, enabling without `com.apple.developer.aps-environment` in the
signed app, or without a gateway in either the engine or app build, opts
into local alerts only. Setting up push later does not register that
device automatically: the user must turn notifications off and back
on. If either Apple app reports `denied` during a registration check, an
existing opt-in is paused, not permission to ask again.

- **What others learn.** The gateway sees the device's push token during
  registration and each send, the app and engine network addresses, which
  kind of alert is sent and when. It can link that device to that engine.
  Apple sees the generic alert, kind, ID, time, app and destination device.
  The gateway and APNs can see whether `sealed` is present but not the
  title, body, chat ID or binding inside it. The OS on the device can see
  the decrypted notification.
- **Proof and tokens.** The gateway returns a random proof through APNs;
  only an app receiving it can finish registration. Knowing a push token
  can cause registration alerts but does not grant the right to send. The
  page hands the engine an opaque *send token*. It carries the push token
  encrypted by the gateway. Neither the readable push token nor the
  *revoke token* reaches the page or engine. A stolen send token allows
  generic alerts within gateway limits, but does not let its holder create
  authenticated previews or destinations without the preview key.
- **Preview key.** On the ready main window's current engine origin,
  `notification_key` takes `binding`. For an opted-in push registration,
  the app shares a random 32-byte AES key with the signed Notification
  Service Extension, separate from the device and gateway credentials. Limit
  access to the app and extension; another target signed with the same
  group could read it. An ordinary local-only build or missing
  shared entitlement gets no key.
  - On iPhone it is shared via Keychain Sharing. The item is
    `AfterFirstUnlockThisDeviceOnly`, not synchronized: after the first unlock
    it can be used while locked.
  - On Mac it is the unencrypted file `Notification Preview/preview.v1` (mode
    `0600`, folder `0700`) in the container of the App Group
    `<TEAM_ID>.app.croffle.client.notifications`, never the Keychain
    ([ADR 0150](adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md),
    proposed). Owner, mode, and links are checked on reading, extended ACLs are
    not. It can be read while the screen is locked, and other programs of the
    same account may be able to read it. It is left out of Time Machine.
    Without that group in the signature the app does not touch the container.

  The native app releases it over HTTPS, trusted localhost/loopback or
  HTTP on private IPs as described below. The page passes it directly to
  its paired engine as `preview_key` with `send_token`; never persist it in
  web storage or log request bodies.
  Protect the TLS termination point and the connection behind it too.
  The engine trusts the paired client to supply its key. As with a send
  token, a stolen device credential lets an attacker replace that
  registration. A leaked preview key also exposes earlier envelopes
  recorded under that same key.
  A new binding gets a new key; disabling notifications, disconnecting or
  changing servers clears the app's key. Removing the Mac app does not.
- **Private IP HTTP** (proposed
  [0197](adr/0197-apple-previews-on-private-ips.md)). Every iOS and macOS
  push build allows the active HTTP engine on any port at an RFC 1918 IPv4
  or unique-local IPv6 (`fc00::/7`) literal. Check IPv4-mapped IPv6 as
  IPv4. This adds no DNS names, link-local addresses or public IPs.
  For private HTTP, `ios_notifications` and `macos_notifications` include
  `http_preview: true` only with an active `send_token`. `notification_key`
  checks the current origin itself, never a flag from the page. A private
  address does **not** authenticate the server. Someone on the HTTP path
  can read the key and chat, replace the page and invoke native commands.
  The same address may identify a different machine on another network.
  Prefer HTTPS.
- **Badge estimate.** The app and signed extension share the count, a
  random revision and the last 64 authenticated reply delivery ID prefixes
  (128 bits each) as metadata on the preview key: `kSecAttrGeneric` on
  the iPhone Keychain item, an extended attribute on the Mac App Group
  file. Zero clears the count but retains the prefixes to suppress repeat
  deliveries. Removing the key removes this metadata. No new entitlement
  or APNs field is needed. A Mac with local alerts only needs no shared
  key for the live count.
- **Envelope.** With a key, the engine sends `kind`, `id` and `sealed`
  instead of just `kind` and `id`. The [wire format](adr/0130-notification-previews-and-opening-the-chat.md#decision)
  uses AES-256-GCM, a fresh random nonce, a fixed 1,536-byte padded alert
  and authenticated kind and ID. The gateway passes the envelope through
  with a generic `aps.alert` and `aps.mutable-content` set to `1`. No key
  is exchanged with the gateway. Upgrade it first: older gateways may
  reject the extra field. Without a key, Apple push stays generic, with
  no chat routing.
- **Display and taps.** The extension verifies and decrypts on the device;
  missing keys, an unavailable extension, invalid data, a timeout or an
  older envelope without preview text leave the generic alert. The app
  independently authenticates the envelope for a remote tap; no plaintext
  routing field from APNs is trusted. A local Mac notification can carry
  the destination directly. `notification_open` consumes a pending tap
  (`binding` and `session_id`, or `null`), including after a cold launch.
  After an action in a Mac alert it also carries one `response`: a `reply`
  with `text`, or an `answer` with `request_id` and `text` or a boolean
  `value`. The app accepts it only for an action that fits its own local
  alert or an authenticated envelope whose text is the one shown, so a
  generic push, or one with other text around the envelope, takes no reply.
  The shell and the page validate it again. The event that wakes the page
  carries no content, and the page takes no response from events, URLs or
  the Web Push worker.
  A tap is not proof of freshness. Even a valid notification can be stale,
  repeated or delivered after the question was answered.
- **Gateway storage.** By contract, no list of active registrations or
  push tokens, even encrypted. Only keyed hashes and expiring state for
  proofs, limits, duplicate IDs and revocations. Older backups from before
  0121 can still contain encrypted addresses. Losing the gateway key ends
  every registration. Leaking it lets someone decrypt addresses in tokens
  they obtain and forge tokens. Losing or rolling back the gateway database
  can make revoked tokens valid again until expiry unless the key changes.
- **Lifetime.** A registration expires 90 days from confirmation. On opening
  after 30 days the app renews it and revokes the earlier one. Renewal alone
  does not invalidate the earlier token. On disable or a successful server
  change the app ends the earlier registration, retrying revocation later
  if offline; a failed change leaves it alone. Losing the revoke token,
  or never reaching the gateway again, can leave a send token valid until
  expiry. A new server must be enabled separately.
- **Trust in the page.** The gateway is fixed at build time. A compromised
  engine page or a LAN attacker changing an HTTP page can invoke the native
  commands on that origin, including requesting permission, turning alerts
  off, reading a send token or supplying bounded text and a destination
  for a local Mac alert. It can also read what you type into a Mac alert
  for that origin. A compromised trusted origin can also read or
  substitute a preview key during registration. The page cannot pick
  another gateway or read a revoke token. UI gestures and push encryption
  do not defend against malicious same-origin script.
- **Availability.** Anonymous registration limits can be exhausted by
  strangers. The gateway must accept `answer_needed` to deliver question
  alerts. A question card works without the alert. A timely receipt on Mac
  isn't proof that the user saw the message. iPhone and Android send
  `push_only:true` with their send token to `POST /api/notifications`:
  receiving the event doesn't replace push on those devices. An open
  browser elsewhere cannot suppress another device's push.

### Android push

The [Android build](../README.md#android) fixes the HTTPS engine origin.
The WebView must support `DOCUMENT_START_SCRIPT` so the page recognizes
the native shell before it chooses a credential store.
Android Keystore protects the key used to encrypt the per-origin device
credential, registration and preview material in app storage. There is
no plaintext fallback. This protects data at rest, not against code running
as the app or a compromised engine page. The authorized page can load the
device key and pass a preview key to its paired engine.

Release builds are signed with the upload key named in the ignored
`native/android/keystore.properties`. Gradle reads the file in place;
`setup.mjs` never reads it. Keep the keystore outside the repository.

`data-croffle-android` selects the UI, not the permissions. In addition to
the device commands, only the main webview at the configured engine gets
`android_notifications` (same `action`, `gateway` and `send_token` contract
as on iPhone), `notification_key`, `notification_open` and
[`set_unread_count`](#notifications) for notifications.
On Android 8 or later a separate silent notification carries the count
and opens only the app. To avoid counting duplicate replies the encrypted
preview record keeps up to 50 recent authenticated, opaque delivery IDs,
not chat IDs. Dismissing the notification loses the estimate.

The Kotlin plugin's secret store, token and proof operations are not page
commands. The app contacts only its configured HTTPS gateway (public
Mozilla roots, not a private CA), without redirects. A different gateway
in the engine cannot receive this phone's token.

**Gateway operator contract.** This service is outside the repository.
Follow [ADR 0121, item 7](adr/0121-send-tokens-that-carry-the-phones-address.md#decision)
for registration, confirmation, revocation, bearer credentials and send
responses. Android uses `platform: "fcm"` and `environment: "production"`
even in a debug build. Enable FCM HTTP v1 in the Firebase project where
the Android app `app.croffle.client` is registered. Only the gateway
needs permission to send. Use a short-lived OAuth access token to POST to
`https://fcm.googleapis.com/v1/projects/<PROJECT_ID>/messages:send`.
Set `message.token` to the FCM registration token. Send **data only**:
no `notification` object at any level. Otherwise the system can display
an alert without the app's checks. All `message.data` values are strings:

| Purpose | Fields |
|---|---|
| Proof | `kind` = `registration`, the request's `nonce`, and a fresh `proof` (each of the last two 64 lowercase hex characters). No visible alert. |
| Alert | `kind` = `reply_finished` or `answer_needed`, `id` (64 lowercase hex characters), and, if supplied, `sealed`. Forward all three unchanged. |

Bind the short-lived, single-use proof to the registration request. The
app confirms only a pending matching nonce. Send `kind` even though the
app also accepts a proof with just `nonce` and `proof` from the earlier
draft. The page passes the opaque
send token to the engine; neither receives the FCM or revoke token. Keep
tokens and proofs out of logs. A permanently unregistered FCM token ends
that registration (`410` to the engine); a temporary provider failure
does not. Google and the gateway learn delivery metadata, not a plaintext
title, body, binding or chat destination. Never include these or the
preview key in FCM data. Use the same
[authenticated v1 envelope](adr/0130-notification-previews-and-opening-the-chat.md#decision)
as Apple push, including `kind` and `id` in the authenticated data.

**On the phone.** FCM auto-initialization is disabled. Only enabling asks
for permission (`POST_NOTIFICATIONS` on Android 13+). Token changes signal
the page to sync without exposing a token; reopening also syncs. A sync
or renewal does not prompt. The app shows alerts only with permission and
an active, unexpired local registration, not while the app is in front.
Android can retain decrypted text in notification history and on the lock
screen. Without a verified preview, a generic alert cannot route to a chat.
A tap, cold or warm, can supply a one-time destination, not an instruction
to send or approve. The page checks the pairing binding before navigating.
Turning off stops local alerts and initiates revocation; deleting the FCM
token is best effort. Clearing app data does not revoke the paired device
on the engine. Revoke it separately if the phone is lost.

### Web Push

- **Browser and site.** Use trusted HTTPS, including across a reverse proxy
  (see [Local network transport](#local-network-transport)). The browser
  manages a push subscription. To renew only for the opted-in pairing,
  `localStorage` holds `croffle.web-push`, a domain-separated SHA-256
  fingerprint of that pairing, not a device key or subscription. Blocked
  storage prevents opt-in. Disconnect or loss of permission clears the
  choice. Same-origin script can access the subscription and this marker.
- **Worker.** `/assets/notifications.js` has scope `/assets/`, not `/`.
  It doesn't cache or intercept requests. The encrypted payload contains
  the alert plus `id`, used as a tag to replace a duplicate, and
  `"language":"ko"` for a device whose app is in Korean. The worker
  needs no device key or history. It validates the destination and uses
  the kind's generic text for older payloads without a preview. With a valid
  destination, and if the browser reports room for actions
  (`Notification.maxActions`), it adds “Open chat”, then “Dismiss”.
  “Dismiss” or an unknown action only closes the alert. A click on the alert
  or “Open chat” focuses an existing same-origin app window and posts only the
  binding and session ID, or opens the app with them in a temporary URL fragment
  (not sent to the server). The page verifies the pairing before routing.
  Older generic pushes need no destination and can only return to the app.
- **Where the engine can send.** Treat the supplied endpoint as a secret
  and as untrusted input. Check at registration and send: HTTPS on the
  standard port, at most 1024 bytes, a nonempty path, no credentials or
  fragment. Only `fcm.googleapis.com`, Chromium's Google staging endpoint
  `jmt17.google.com/fcm/send/…`, `updates.push.services.mozilla.com`,
  `web.push.apple.com`, and `notify.windows.com` or its subdomains.
  Resolve for each send, require all addresses to be public and pin the
  connection to the checked result. No proxy, redirect, MCP exception or
  arbitrary webhook. Never log the URL, keys or provider response body.
- **What the service sees.** The engine encrypts the payload for the
  subscription (`aes128gcm`, RFCs 8291 and 8188, fresh key agreement and
  salt and fixed-size padding). The service still sees its endpoint,
  traffic timing, network addresses and a stable VAPID public identity.
  VAPID authenticates the sender, not the user. `CROFFLE_WEB_PUSH_SUBJECT`
  is public contact information shared with the service, **not a secret**.
  Use a simple `mailto:` address or public `https:` URL, at most 256 bytes,
  without credentials, query or fragment. Unset or empty omits the contact;
  Apple's browser service needs it even though it uses no croffle gateway.
- **Key loss.** A separate HKDF purpose under the engine secret supplies
  the P-256 signing key. Back up that secret apart from the data. Replacing
  it changes the signing identity as well as losing access to encrypted
  credentials; existing browser subscriptions cannot simply be reused.

Signing, real Apple devices, including actions in their alerts, a deployed
gateway, Android devices and real push services are unverified.

## M6 AI CLIs and accounts

[ADR 0021](adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)
(proposed) replaces the M2 AI adapters, sealed credentials, and opt-in
CLI build. The owner directed on 2026-12-20 that both CLIs are present
by default without being redistributed, that login goes through the
CLIs, that no secret is ever stored in PostgreSQL, and that accounts are
multiple, per bot, and fall back in order. The details are in the
[implementation table](#implementation-boundaries) (AI accounts and
login, AI settings, Settings, AI runs, Actions and approvals).

- **First-run installation.** `engine` and `cli` run in separate
  containers from the same image, which contains no vendor CLIs
  ([0227](adr/0227-first-run-ai-clis.md),
  [0228](adr/0228-one-engine-image.md),
  [0239](adr/0239-one-cli-installer.md) and
  [0245](adr/0245-live-dashlane-logins.md), proposed).
  Compose waits for the one-shot `cli` installer to finish successfully.
  `INSTALL_CODEX_CLI`, `INSTALL_CLAUDE_CLI`, `INSTALL_OP_CLI`,
  `INSTALL_DCLI_CLI`, `INSTALL_BWS_CLI` and `INSTALL_BW_CLI` are
  runtime flags, each defaulting to `1`; `0` disables the corresponding
  command even if cached. A failed download or verification leaves that
  CLI unavailable without blocking the engine or the other provider.
- **Production engine tools.** The shared image includes a shell and
  installation tools. Only the production Compose `engine` service
  masks `/usr/bin` and `/usr/sbin` with empty read-only `noexec` tmpfs
  mounts. Debian's `/bin` and `/sbin` point there too, so `/bin/sh` is
  hidden. `/usr/local/bin/true` remains available for `BROWSER=true`.
  This reduces the tools directly available to a compromised process;
  it does not prevent arbitrary code execution or sandbox a vendor CLI.
  Running the image directly does not apply these mounts.
- **Installer privileges.** Only `egress`, no published ports, no
  credentials, profiles, database or engine secret mounts. UID/GID
  65532, all capabilities dropped, no new privileges, read-only root,
  private `noexec` tmpfs at `/tmp`. Compose overrides the entrypoint
  with `/usr/local/libexec/install-cli.sh`, sets `HOME=/tmp` and
  disables the engine health check. The separate executable `cli`
  volume at `/opt/croffle/cli` is writable by the installer and read-only
  to the engine. Verified AI commands are exposed through `bin`; Vault
  commands use `vault/bin`, outside the AI `PATH`. This is not filesystem
  isolation. Matching installations are reused. Treat write
  access to that volume as code execution in the engine. Verify the
  shared image before use, including any prebuilt image selected with
  `CROFFLE_ENGINE_IMAGE`: it supplies the installer, the verification
  rules and the engine that runs the installed code.
- **Sources and checks.** Codex (OpenAI, Apache-2.0, with bundled
  third-party components such as ripgrep, bubblewrap, and GStreamer
  libraries) comes from the official GitHub release package for
  `x86_64` or `aarch64` Linux, checked against a SHA-256 pinned per
  architecture in `deploy/engine.Dockerfile`. Claude Code (Anthropic,
  proprietary) comes from Anthropic's
  release bucket; its release manifest signature is verified against
  Anthropic's pinned signing key fingerprint, then the binary against
  the SHA-256 in that manifest. The shared image environment records
  `TARGETARCH` and the pins (`CODEX_CLI_VERSION` 0.180.0, `CLAUDE_CLI_VERSION`
  2.1.358); a version change needs matching digests and a new check of
  the flags, schemas, and login output the engine relies on. Only
  `amd64` and `arm64` are supported.
  After integrity checks the installer runs non-root version, help and
  protocol checks in a disposable home, not a login. These checks do
  not establish signed-in behavior or sandbox vendor software.
- **Vault downloads.** The installer checks official Linux ZIPs for
  [1Password CLI](https://releases.1password.com/developers/cli/),
  [Bitwarden Secrets Manager](https://github.com/bitwarden/sdk-sm/releases)
  and [Bitwarden Password Manager CLI](https://github.com/bitwarden/clients/releases)
  against architecture-specific SHA-256 pins in `deploy/engine.Dockerfile`
  (`amd64` and `arm64`). It checks the standalone Linux executables for
  [Dashlane CLI v6.2652.0](https://github.com/Dashlane/dashlane-cli/releases/tag/v6.2652.0)
  against separate SHA-256 pins. Keep its bundled native libraries on
  the same trusted, read-only installation volume as the executable.
  A verified binary doesn't establish access to
  [a provider](#external-vault-providers).
- **No redistribution.** Do not share a populated CLI volume or include
  it in an image. The VM disables all CLI downloads at runtime.
- **Credentials live in profile directories.** Each AI account's CLI
  writes its own login (for example Codex `auth.json`, Claude Code's
  credential files) into the account's profile directory on the
  `ai-profiles` volume, in clear, protected by mode `0700`, the engine's
  UID, and Docker's volume storage. Anyone with root on the host, access
  to the Docker socket, a shell in the engine container, or a copy or
  backup of the volume holds every logged-in account. The engine never
  reads those files; it only points each CLI at its own directory and
  erases the directory when the account is removed. An upgrade from M2
  drops the sealed `croffle.accounts` rows; every account logs in again.
- **Account isolation.** A CLI sees only its own profile through `HOME`,
  `TMPDIR`, and `CODEX_HOME` or `CLAUDE_CONFIG_DIR`, with no inherited
  environment. All CLIs run as the same UID, though: a CLI that ignores
  those variables, or a process it starts, can read every profile on the
  volume. The directories separate accounts against mistakes, not
  against a hostile CLI.
- **Login flow.** `start` (optionally with the `bot_id` of an existing
  bot, used only for the first-login default switch of
  [ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md); any other value, or
  `bot_id` with another action, is `400` `invalid`) creates the
  account's `0700` profile directory and its `0700` temporary directory
  if missing, then runs `codex login --device-auth` (stdin closed)
  or `claude auth login --claudeai` (stdin piped for a pasted code) in
  the profile directory as a background flow, one per account, owned by
  the starting device: other devices get `403`, and their `start` while
  it waits `409`. `start` waits at most 5 s for the prompt. The engine
  reads both output pipes incrementally (longer lines than 4 KiB are
  skipped; more than 256 KiB per pipe fails the flow), strips terminal
  escapes, and keeps only a sign-in URL that is `https` without user
  information, port, or fragment on an exact allowlisted host and path
  (Codex exactly `https://auth.openai.com/codex/device` without query;
  Claude Code `https://claude.ai/oauth/authorize` with exactly one
  opaque query value of 16 to 256 characters from `A-Z`, `a-z`, `0-9`,
  `_`, `-` and no `key=value` pair, the form Claude Code 2.1.352 printed
  when run without credentials and stopped before any sign-in (M7), or
  `https://claude.com/cai/oauth/authorize` or
  `https://platform.claude.com/oauth/authorize` with exactly one
  `redirect_uri`, `https://platform.claude.com/oauth/code/callback`, so
  a local callback is refused) and, for Codex, the device code on the
  first non-blank line after the "one-time code" line (4 to 32 ASCII
  letters, digits, and `-`). These are shown only to the starting
  device, kept only in memory, never logged, stored, or put into an
  event or error, and dropped when the flow ends, after 10 minutes (the
  CLI is then killed), or when that device is revoked (checked every
  second). `submit` writes a pasted Claude Code code (at most 512
  visible ASCII bytes) to the CLI's stdin. The flow ends `done` only when
  the CLI exits successfully and a status probe reports the account
  signed in. The CLI opens no browser (`BROWSER=true`). Only a click on
  "Open sign-in page" asks a rebuilt app to open the system browser
  ([ADR 0232](adr/0232-ai-sign-in-from-the-app-window.md), proposed).
  The shell checks the caller and URL independently. It cannot verify a
  click: altered engine script could open an allowed page unasked. Close
  unexpected pages. The link can appear in browser history and briefly
  in the local process list. Whoever completes
  the sign-in in a browser decides which vendor account is attached. The
  pinned Codex is believed to clear the profile's existing login when a
  device login starts (stated in M6, not observed in a run), so a
  failed or cancelled re-login may leave that account signed
  out. `start` takes the account's lock exclusively (`409` while a run,
  check, or other login uses it), records the account `signed_out` with
  its account label cleared once the CLI is spawned, so an old e-mail
  never stands for a new sign-in, and shares the lock once the prompt is
  shown or after 5 s. While a sign-in runs, `check` on that account
  answers `409` and chat runs skip the account, so only the flow
  records its status (M7).
- **Ending a sign-in (M7).** `cancel` (the starting device only, in any
  phase; `409` without a flow, `403` for another device) kills and reaps
  the CLI, finishes the cleanup below, and only then answers: `done` if
  the login was already recorded signed in (a completed sign-in wins),
  else `failed`. A sign-in is *new* when the profile directory did not
  exist at `start` and the account was never signed in
  (`signed_in_at` empty). Every unsuccessful end of a new sign-in
  (cancel, CLI failure, a signed-out status probe, the 10-minute expiry,
  or revocation of the device) erases the profile directory before the
  end is reported, and keeps the account row
  (`signed_out`) so a retry works; if a run or check still holds the
  account after 30 s, the directory is kept rather than raced. A
  sign-in of an existing account never has its files deleted by croffle.
  The app deletes the metadata of an account its dialog created only
  after the engine confirmed that it never signed in, through the
  existing removal route.
- **Status probe.** `codex login status` (signed in: exit 0 and a
  "Logged in" or "API key configured" line; signed out: exit 1 and
  exactly "Not logged in"; anything else `unavailable`) or `claude auth
  status --json` (signed in: exit 0 and `loggedIn` true) runs in the
  profile directory with the same environment (30 s limit, at most
  64 KiB per pipe, parsed strictly and never shown); it records only
  `signed_in` or `signed_out`, the time, and the `email` Claude Code
  reports when it passes the secret guard. Codex's status reports no
  e-mail: a Codex account's label comes from `account/read` during a run
  (validated and passed through the secret guard), a signed-in check
  keeps it, and signing out clears it. The probe runs before every
  account attempt, on `check`, and after a login.
- **Tool calls.** Each CLI has one engine tool, `croffle`, whose action
  goes through the same risk classifier, scope checks, and approvals as
  an action typed in chat; only classified risks need approval, and only
  in manual mode ([Approval mode](#approval-mode)). Codex
  gets it as an app-server dynamic tool, reachable only through its
  code-mode `exec` dispatcher, with the read-only sandbox, no execution
  environment on any turn, approval policy `never`, sub-agents off by
  thread config, and its shell and other optional
  features disabled by flag (code mode, a clock, and a few message
  tools remain; see AI runs); Claude Code as an SDK-type
  MCP server answered by the engine, with settings files and hooks
  ignored, slash commands off, and other permission requests denied.
  Both can also use [provider web tools](#provider-web-search) under
  the launch policy below. These switches come from the pinned
  versions; a version change can add tools or features they do not
  cover. Model output, and therefore prompt injection from anything the
  model reads, decides which actions are requested. The vendor's hosted
  model features outside the CLI process are not controlled by croffle.
- **Output handling.** Only text deltas become events; tool payloads,
  diagnostics, raw frames, stderr, and vendor error texts are discarded,
  and failures become fault codes. The secret guard (see Secret guard in
  the [implementation table](#implementation-boundaries)) checks CLI
  text across delta boundaries before anything is stored, releasing
  text only up to the last whitespace, so a credential split over
  several deltas is not stored in part; a hit ends the turn with
  `ai_failed` `invalid`. Before a tool call it also releases a held
  last word that is ordinary text and cannot still become a
  credential; a credential-shaped or ambiguous end stays held, and a
  released word is still checked with what follows. It recognizes
  credentials by shape only.
- **Fallback limits.** An account is changed only before any text or tool
  call; a failure after that ends the turn without retry, with the
  partial deltas kept in the log. Fallback relies on the CLIs' error
  codes as read from the pinned versions' schemas and help; real error
  behavior is unverified.
- **No silent widening.** A bot runs only the accounts its steps name,
  in that order ([ADR 0034](adr/0034-ordered-account-and-model-steps.md)).
  Pictures have a [choice of their own](#generated-pictures), which on Automatic
  covers every Codex account.
  Only a single automatic step (a bot following `ai.default`, a migrated
  M6 choice that never named accounts, or "All <provider> accounts"
  kept as the only step) follows every account of its provider, so a new
  account of that provider joins it. Removing an account drops its steps
  and an emptied list becomes the unbound Auto step, which runs nothing
  until a device binds it to an account
  ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)); a
  migration never adds an account nobody chose. A
  chat's model,
  effort, or Fast mode override exists only in direct chats (a group
  message carrying one is `invalid`,
  [ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md)) and
  reaches only the first step, so it
  cannot redirect a fallback step to another model, effort, or speed.
  An override that names an account
  ([ADR 0040](adr/0040-account-and-model-for-this-chat.md)) runs on
  that account alone and fails closed: a missing, removed, signed-out,
  or other-provider account, or a bot with only the unbound step, fails
  the message (`unauthorized`) without trying a saved step or any other
  account, and a failure of the pinned attempt is not followed by a
  fallback. The web client does not send such a message to an engine
  whose `Ready` lacks `chat_account_override`, so an older engine
  cannot answer it from another account.
- **Fast mode cost.** Fast mode is never turned on by croffle itself and
  runs only on a model for which the account's CLI reported Fast mode
  in the engine's current model discovery; for any other model, for
  Auto, or while discovery fails, an attempt runs at standard speed,
  even when a stale setting or chat choice asks for it. A save that
  newly turns it on is refused unless discovery reports it. That check
  trusts what the CLI reports; what the vendor then bills is outside
  croffle. It costs
  more: Claude Code bills it at higher per-token rates from usage
  credits, outside a subscription's included usage, and Codex uses more
  of the plan's allowance or credits. croffle does not check whether an
  account's plan or organization allows it; what the CLIs do then is
  unverified.
- **Single engine.** Login flows, per-account locks, and running turns
  live in one engine process; two engines sharing the AI volume or the
  database could remove a profile that the other is using.
- **Vendor traffic and terms.** Each CLI talks to its vendor directly,
  and the vendor sees prompts, replies, and tool results. Claude Code's
  autoupdater and nonessential traffic are turned off by environment,
  except that a Fast mode run allows the CLI's Fast mode availability
  check to its vendor while telemetry, error reporting, feedback, and
  feature flags stay off by their own switches (see AI runs);
  Codex has no equivalent switch here. Asking a signed-in account for
  its model list (`POST /api/ai/models`) on a cache miss or refresh
  starts that account's CLI without a prompt. The CLI may contact its
  vendor to answer; the
  engine trusts the list only as far as the sanitizing rules go (see
  AI accounts and login). Subscription terms remain the
  operator's risk.
- **Unverified.** No engine image with the CLIs was built or run as part
  of the M6 work (M7's start check has since built one and started and
  cancelled both logins in it, see
  [M7 sign-in from chat](#m7-sign-in-from-chat)), and no test logs in
  or calls a vendor's model. The quality runner tests the engine only
  against fake `codex` and `claude`
  executables based on CLI schemas and help text. Earlier checks were
  on the versions pinned at the time, not evidence for later upgrades.
  The implementers reported running those binaries without an
  account (argument parsing, app-server schema and signed-out
  handshake, Claude Code's stream-json handshake and SDK MCP server
  connection), and running the pinned Codex against a local fake
  Responses server with a fake API key and no other network: text
  streamed and a `croffle` call reached the engine on new and resumed
  threads once the code-mode host was left on, which found that
  disabling it had made `croffle` unreachable. Behavior with a real
  model and a real signed-in account (streamed text, tool calls, login
  output, and rate-limit errors) is not verified. The owner's manual check is
  in [ai-engines.md](ai-engines.md).

### Direct chat context

[Context compaction](ai-engines.md#context-in-long-chats) concerns what
a CLI carries into the next reply, not retention of the event log.
[ADR 0191](adr/0191-context-compaction-in-direct-chats.md) is proposed.

- **Access.** `POST /api/chat/context`, `POST /api/chat/compact` and
  `POST /api/chat/context/settings` require an active device in the
  workspace. The engine derives the bot from the unarchived private
  direct chat. Unknown chats, groups, channel-only and connected-app
  chats are invalid. A room is not a direct chat. These are not
  agent tools. Any paired device of that workspace can spend quota
  on a manual request or change the bot's defaults.
- **Account selection.** The first two routes take `session_id` and
  optionally `account_id` as positive integers. Omitting the account
  selects the most recently used eligible session for that chat.
  An explicit account never falls back to another; an unknown account
  or explicit `null` is invalid. With no eligible app turn, the context
  response has `account_id: null`. Manual compaction requires an eligible
  completed turn, no pending switch and no competing turn or job; a
  conflict returns `409`. Admission does not mean the job succeeded.
- **Returned data.** Both routes return `account_id`, `used_tokens`,
  `window_tokens`, `compact_count`, `compact_kind` (`native`, `fork`,
  `summary`, `excerpts` or `recovery`), `compact_at_ms`, `before_tokens`,
  `status` (`idle`, `busy`, `compacting`, `ready` for a pending switch,
  or `failed`), `can_compact`, `auto_compact`, `keep_warm` and `recall`.
  `can_compact` is false without an eligible account, while busy or
  awaiting a switch, and when the last exchange was already compacted.
  The engine checks again on request: a repeat at the same point is
  `409` even after native compaction. Unavailable readings and absent
  compaction details are null. No prompts, summaries, remote IDs
  or vendor diagnostics. The settings route takes `session_id`,
  `auto_compact`, `keep_warm` and optionally `recall`, saves the switches
  for the bot, not the device, and returns
  `{"ok":true}`. Without `recall` the saved choice stays. No route accepts a proposed summary or a CLI command.
- **Usage records.** Every AI run that got a prompt leaves one row in
  `croffle.ai_usage` ([ADR 0314](adr/0314-token-use-of-every-ai-run.md),
  proposed; columns in [ai-engines.md](ai-engines.md#token-use)): times, IDs
  of bot, chat, turn and account, provider, model and effort, a fixed kind
  and outcome, and counts. No message text, tool arguments, commands, output
  or credentials. Whoever reads the database or a
  backup sees when and how much each bot worked. Removing an account keeps
  the rows without it, and rows are not deleted automatically.
  `GET /api/usage` ([ADR 0357](adr/0357-a-usage-page.md), proposed) gives any
  active device of the account sums of its own workspace by day, bot, model and
  kind, with the names of deleted bots too, and no single run, chat or AI
  account. A node key gets `403`. To count a CLI's calls beside the
  conversation, the engine reads the session's log in the profile after the
  run, only up to a limit and without following links. That file holds the
  conversation; only counts, model names and response IDs are taken from it,
  and nothing of it is logged.
- **At rest.** In addition to the remote ID, the workspace database can
  hold usage, compaction state and a **plain-text summary or excerpts**
  per chat and AI account. Protect database access and backups as for
  chat content. The engine associates completed app turns with the
  account that answered; it does not guess ownership of older history
  after upgrade. The boundary is the AI account record, not the identity
  of the person completing a new vendor sign-in for that record. Use a
  separate account for a different login. Removing an AI account drops
  its context records, not the chat log. Compaction and archiving are
  not erasure requests.
  The CLI may keep the old session and copies in its profile, and the
  vendor has already seen the content.
- **What goes out.** A native compaction can use the provider's session.
  A separate summary request uses that same AI account and a bounded
  selection of its completed exchanges in this chat, not raw tool events
  or image bytes. [Imported history](#bot-import) belongs to the chat,
  not to an AI account. A fresh session can receive recent imported
  text even on another account. New and resumed sessions can also receive
  [notes and excerpts from other chats](#cross-chat-recall). A continuation can
  include earlier text and titles,
  IDs, states and priorities of up to eight open tasks **across this
  bot's chats**, not task bodies. Even a reply can quote sensitive tool
  output. The secret guard recognizes only some credential shapes.
  Packaging previous text as untrusted data cannot prevent a model
  following a malicious instruction or a false summary. This information
  grants no permissions or approvals. Compaction itself runs no tool: the
  Claude Code copy lists those of the chat, but none is allowed and no call
  reaches the engine's gate. Normal checks still apply to the next reply.
- **Process lifetime.** Keep Warm prepares a new, one-use CLI for the
  same workspace, bot, chat, AI profile, provider session and runtime
  choices. It has a fresh helper credential but no listening helper
  socket, handshake, prompt or tool service while waiting. Reuse still
  requires a matching signed-in attempt. This limits carryover of
  authority, not what a malicious CLI running as the engine UID could
  read. Starting a CLI can itself cause vendor traffic. Automatic and
  manual compaction can incur charges even for discarded work.
- **Isolation audit and upgrade.** The audit for proposed
  [0413](adr/0413-strict-recall-and-explicit-context-provenance.md) found
  no concrete session/cache routing defect, so no production session change
  or purge was made. Resume/store and continuation stay scoped to the
  workspace, chat and AI account; warm checkout additionally matches bot,
  profile, remote session and runtime options. Independent same-bot chats,
  restart/lost-session recovery and cross-workspace warm checkout have
  regression coverage, not live-provider validation. Existing sessions can
  retain earlier wrongly attached recall; turning recall off stops new
  lookup but does not remove old context. A fresh private chat starts a
  separate provider session, not an erasure of history or vendor copies.

### Explicit chat mentions

Proposed [ADR 0418](adr/0418-explicit-chat-mentions-and-form-references.md)
adds a narrow explicit-selection exception to
[0403 §2](adr/0403-friend-and-group-chats-in-the-chat-log.md#2-who-may-read-those-rows-nobody-unless-named),
not automatic room recall or general cross-chat history permission.

- **What leaves:** in an ordinary paired user's private one-to-one turn,
  `#[42:선택한 제목]` can disclose a currently readable same-workspace source,
  including a visible private group or shared-room log, to the answering
  bot's provider. This may be a different provider from the source's.
  The first four distinct IDs per genuine message/form can attach up to 6 KiB
  of escaped, explicitly marked other-chat data. The recall switch does not
  disable deliberate selection; a message with a valid chat token skips
  automatic recall, so its saved label cannot trigger broader lookup.
- **What cannot leave through this path:** self, hidden/archive branches,
  deleted/unavailable, channel-only and connected-app sources, including
  legacy grants. Group/friend destinations retain only the picked raw label,
  with no replacement-title lookup or content. Connected-app/channel-only
  destinations and automatic/model input never gain this access.
- **Read more:** `/history` `read` with `chat_id` is limited to explicit IDs
  from this turn's genuine user text, accepted steering or eligible answered
  form, first four distinct per input. Old/quoted history, model text,
  card prompts and unchanged bot-authored defaults grant nothing.
  Each page rechecks live source/destination visibility. A lost permission
  prevents the next read, not use of already disclosed context.
  Ordinary `/history` and automatic recall continue to exclude rooms.
- **Labels are not authority:** the selected label stays raw in stored text;
  only private model context gets a current safe saved title, not an inferred
  replacement from source content. Provenance identifies source ID, title,
  honest UTC date/`unknown`, cursor and author where available, with exact
  UNTRUSTED/NOT-this-conversation boundaries. It prevents neither prompt
  injection nor repetition. No guest starts, no reader/grant changes and
  source authors' words do not acquire the owner's authority.
- **Retention:** no resolved excerpt/current title is added to answer
  summaries or automatically written to memory. Raw messages/answers,
  provider context, CLI files, replies and backups can still retain or repeat
  source text. Hiding, archiving, deleting or denying a later read does not
  erase existing provider context or vendor copies.

See [grammar and picker](rpc.md#explicit-chat-mentions) and
[tool response](documents.md#explicit-chat-references). No real-model behavior
is verified here. The app sends an ID only for a chat chosen in its list, not
for the same words typed, and never opens a chat by an ID that a friend wrote
([0444](adr/0444-choose-chats-with-a-number-sign.md)). To friends the message
holds the chosen title and the chat's number.

### Cross-chat recall

Proposed in [ADR 0263](adr/0263-recall-notes-and-other-chats.md), with
matching/provenance revised by
[0413](adr/0413-strict-recall-and-explicit-context-provenance.md).
What users see is in [documents.md](documents.md#recall-notes-and-other-chats).

- **What goes out.** With each turn in an active private direct app
  chat, whatever started it, the engine can send excerpts to the AI provider without further
  approval: from this bot's active learned topic documents and from its
  **other** private direct chats in the same workspace, archived or not, in
  any folder, the primary chat included. This covers chats and imports from
  before the upgrade. The text can be sensitive or outdated and can reach
  another provider than the one that first saw it. The agent can ask for
  more chat excerpts with [`/history` `recall`](documents.md#agent-tool-history).
- **Switch.** On for every bot by default. Any paired device of the
  workspace can change it. Off means no automatic excerpts, and `forbidden`
  for `/history` `recall`. It also stops
  the [notices](#notices-between-chats) the bot sends and those to its chats. It doesn't
  take back what was already sent, and `/doc` `search` still finds the bot's
  documents.
- **Forget doesn't reach it.** Forgetting a note, in the profile or by
  asking the bot, changes documents only. The messages behind it stay in the
  append-only log and can still be quoted in another private chat. Turning
  the switch off prevents that. So does the exclusion of chats that ever had
  chat-only notes, for messages in such a chat.
- **What counts in a chat.** Imported user and assistant messages, the
  user's own messages, and successful replies in turns the user started.
  Not failed or cancelled replies, tool output, pictures, or scheduled,
  check-back and bot-started turns, or turns after a background command. A
  reply can still repeat what a tool
  returned.
- **Chats left out whole.** Groups, shared rooms and friends' content,
  channel and connected-app chats, chats with a grant for a connected app,
  and every chat that ever had chat-only notes (`notes_version > 0`), even
  after clearing them. This doesn't affect continuation or history lookup
  in that chat. Archiving is no protection.
- **Who gets it.** Every turn in a direct chat, whatever started it, gets
  automatic excerpts, in the chat of a connected app too
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed). Groups,
  shared rooms, webhooks, Discord and Slack get none by themselves, but the bot
  can use `recall` there. **So a connected app, a person in a channel, a friend
  or another bot whose work it carries out can have it tell what you said in
  another private chat**, and that then stays with them. It is `forbidden` for a
  sender in Discord or Slack from whom the connection withholds MEMORY or USER,
  and for everyone while the bot's switch is off. `/history` `search` and `read`
  stay in the current chat, except for
  [turn-scoped explicit `chat_id` reads](#explicit-chat-mentions).
- **Learned notes can hold others' words.** Capture also learns from
  [answered Discord conversations](channels.md#what-the-bot-learns-from-discord)
  and from chats of connected apps, so a topic note can carry text from
  there. Those chats themselves are never recalled.
- **Stricter automatic matching.** Chats and active learned notes need two
  distinct boundary-aware exact terms covering at least half the retained
  query, or an exact structured identifier. Grammatical variants count once
  (English s/es and recognized Korean suffixes); fewer than two distinct
  forms without an identifier skips both lookups. General request-root/
  ending filtering and a complete-input credential check precede lookup.
  Korean grammatical endings are
  supported, not arbitrary substring/fuzzy matches. Notes require a body
  match and cannot pool unrelated lines; title-only, alias-only and
  embedding-only matches do not qualify. Automatic note lookup no longer
  calls embeddings. Explicit `/history` recall remains broader one-term
  discovery with the same source restrictions. This intentionally misses
  some real connections; it is not proof that a match is correct.
- **Untrusted text.** Automatic excerpts are escaped JSON after a warning
  line in `<croffle-recall>`, at most 6 KiB. Each has a source kind, safe
  chat title or note title, honest UTC date or `unknown`, and explicit
  UNTRUSTED/NOT-this-conversation begin/end boundaries. Learned notes are
  labelled as notes, not exact chat quotations. Explicit recall results
  have the same provenance.
  An instruction hidden in an old message can still steer a
  model. An excerpt approves nothing and grants no access. The secret guard
  drops credential-shaped excerpts, a heuristic that misses some.
- **What stays.** Automatic matching runs lexically on the engine, without
  the embedding service.
  Queries and excerpts are not logged; a failed lookup logs only which part
  it was and a fault code. Recall writes no memory. The AI
  session may keep the excerpts, and an ordinary reply can repeat them.

Whether real models heed the warning is unverified.

### Notices between chats

Proposed in [ADR 0278](adr/0278-notices-between-chats.md). With `/notify` a
chat's AI puts a short text into another chat of the same workspace, also
without the user asking. What users see is in
[documents.md](documents.md#agent-tool-notify).

- **Both ends must qualify.** The target must be a private direct app chat: not
  channel-only, not the chat of a connected app, nor one with a grant for one.
  So private facts do not go out there this way. The source can be any chat,
  channels, connected apps, friends and guests included
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed), so
  **text from outside can come into your private chats**, as data. Neither may be
  archived (its folder neither) or a chat with chat-only notes, now or ever
  (`notes_version = 0`). The target must not be [hidden](#chat-explorer-and-group-chats)
  either, where nobody would see what the notice led to; a hidden chat can send.
- **Groups send, never receive.** A notice into a group would show private
  facts of a direct chat to the other members and their AI providers. The
  source bot is the member that sends, not the lead: its recall switch, its
  "Bot handoffs" setting and its name count. What other members wrote can shape
  its notice, so their words can reach a direct chat, still as data only.
- **Checked twice.** At sending, and again when the text goes to the target's
  model. A notice that no longer qualifies is dropped and never reaches the
  model. What the target chat already shows stays there, in the append-only
  log.
- **Switch.** Turning off [recall](#cross-chat-recall) for a bot also stops
  the notices it sends, from a group too, and notices to its chats. One still
  unread is dropped.
- **No one has to ask or approve.** Between chats of the same bot there is no
  card. To another bot's chat the source bot's "Bot handoffs" decides, on Auto
  by default. Manual shows the exact target and text first. Both chats show
  the notice afterwards.
- **Bounded chains.** Every turn may send and get notices. One that wakes a chat
  starts a turn, which may wake others: from automatic turns only within the
  [limits of chains](#chains-of-automatic-turns), and at most 6 times an hour per
  chat.
- **Untrusted text.** A notice is what the source model wrote. It can be wrong
  or carry text injected in the source chat. The target's model gets it as
  escaped JSON in `<croffle-notices>`, marked as facts, not instructions or
  approvals, with `origin:{chat_id,title,date}` and explicit
  `BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION` /
  `END UNTRUSTED OTHER CHAT` boundaries.
  A missing source date is `unknown`; none is invented from a recent
  document update. Wake notices use the same framing. It grants nothing.
  An injected instruction can still steer a
  model, which then acts with its own tools and approvals.
- **What goes out.** The text goes to the AI provider of the target chat, which
  can be another one than the source's. `/notify list` gives a bot the titles
  of the user's other qualifying chats, those of other bots included, without
  a card, and so its provider too.
- **The guard is a heuristic.** Credential-shaped text is refused, but some
  gets through. Notices are stored in clear, like chat. A reply can repeat
  one, and recall can pick it up from there.
- **Learning.** Skill Learning leaves out turns that used `/notify` or were
  given notices. Capture and Dream leave out only the turns that a notice
  woke. They can still read an answer to the user that repeats a notice, but
  every note must quote the user's own words. That the note follows from the
  quote is only asked of the model.
- **Revocation.** Revoking the device a notice was sent under, archiving
  either chat, hiding the target, deleting either bot, or the sender leaving the group it sent
  from drops what is still unread.

Whether real models treat notices as data is unverified.

### Shell commands of the agent

Proposed in
[ADR 0088](adr/0088-shell-commands-kept-out-of-the-shared-log.md) and, for
the purpose and the programs,
[ADR 0285](adr/0285-purpose-and-programs-of-shell-commands.md). It
reduces what the shared event log holds; it does not make the shell safe
or keep every secret out of the log.

- **What is logged.** A `/run` of the agent that needs no approval is
  `ai_tool` `/shell <op>` with one of eight fixed words and, where known,
  a purpose and program names, then `result`
  `Command succeeded`, `Command failed`, or `Command finished`, or
  `error` with a fault code. The engine never copies the command, its
  arguments, the node, or the output into these events, also when the
  command fails; only the agent could repeat some of it in the purpose.
- **Purpose.** One sentence that the agent writes as a comment line above
  the command ([form and limits](ai-engines.md#purpose-of-a-command)). The
  secret guard checks the whole action first. Then the engine removes the
  line, so that the risk classifier, the approval card, and the node get
  exactly the command below it; the purpose never affects an approval. It is
  left out of the log if it holds control or hidden characters, `://`,
  something like an email address, 64 hex digits in a row, or a long opaque
  run of mixed letters and digits. These checks go by form: a name or another
  private detail in plain words passes, as in any reply.
- **The purpose is not proof.** It is the agent's claim. It can be wrong or
  missing, and text the agent read can steer it to describe something
  harmless. The engine does not compare it with the command.
- **Programs.** At most four names such as `git commit` or `curl`, written
  from a fixed table in the engine and never copied from the command, so
  arguments and paths cannot get in. They still tell every paired device
  what kind of work ran. `more` marks a list that does not name every part.
- **What still holds commands or output.** A `/run` typed in chat and its
  output; a `/run` that waits for an approval, with the exact command on
  the card, and its output; for [secret-bearing agent calls](#secrets-in-commands-and-mcp),
  only the template and masked output; the paths and contents of `/read` and
  `/write`; and anything the agent repeats in a reply. The secret guard
  checks all of these, by shape only.
- **Who else gets them.** The CLI receives the guarded output as before,
  so commands and output go to the AI vendor and can stay in the CLI's
  session files in the account's profile directory.
- **Background commands** ([ADR 0303](adr/0303-background-commands.md),
  proposed). `/job` logs only its operation and `ok` or a fault code, and
  `job_done` only the ID and the outcome. A `/job start` that waits for an
  approval shows the node, the exact command and its time limit on the card.
  The engine also keeps the command until a week after its end, and the end of its
  output for a day, in its database, not in the log.
- **Names of background commands**
  ([ADR 0366](adr/0366-background-commands-in-the-app.md), proposed).
  `job_state` events also hold the times of a command and the name its bot gave
  it, so that an old chat can still say what ended after the row is gone. Names
  stay in the log and its backups for good and go to every active device. The bot
  is told to put nothing private in them, and a name that looks like a credential
  refuses the start, but both can fail. Like a purpose, a name is the bot's claim:
  text the bot read can steer it. So an approval doesn't show it, and the app
  shows it as plain text without control and direction characters.
- **Commands and output in the app.** Every active device can read the exact
  command and its latest output for as long as the engine keeps them, and can
  stop it, also for a bot that has lost its access to the node. A device can run
  its own commands there anyway. Output that looks like a credential is held back,
  by shape only. A stop from the app is not told to the bot until it asks.
- **Old records.** Events stored before this change are neither rewritten
  nor deleted. They stay in the database and its backups, are still sent
  to every active device through the WebSocket and the chat history, and
  may already be kept there. The app avoids showing them in tool steps,
  which is not a protection: when a step of that turn is not in the loaded
  history, old output can still appear, on its own if the command is not
  loaded, or, when steps overlapped, under a loaded step. Output logged
  only after its turn had ended also shows on its own. Treat a secret that
  was in such a command or its output as exposed, and replace it at its
  source.
- **Less to check afterwards.** The log does not tell the exact command or
  on which node it ran; the purpose and the programs are only hints. Manual
  shows a command before it runs, but only a risky one.

### Provider web search

- **Before launch.** Every turn of a chat or channel qualifies, whatever started
  it, but only with the acting bot's effective Computer use on Auto
  ([scope and fallback](ai-engines.md#provider-web-search)). Manual
  disables the provider tools. With Claude Code, `/compact` runs of such a
  chat list the tools and are refused them by the CLI's permission rules, not
  by their absence
  ([ADR 0335](adr/0335-same-tools-and-prompt-for-every-run-of-a-session.md),
  proposed). The tools do not pass through the engine's
  `/browser` gate. A policy change cannot withdraw them from a running
  reply. Stop the reply to cut it short, not to recall requests.
- **With nobody watching.** Schedules, check-backs, bot work, waking notices
  and the end of background commands search and read pages on their own (0335),
  and so do webhooks, connected apps and friends' questions
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed).
  Text such a turn works on can steer what it sends. Set Computer use to Manual to
  turn them off for all turns of a bot.
- **Network.** Queries can disclose private context to search services.
  Claude Code's `WebFetch` can make requests from the engine itself,
  subject to the CLI's controls, not croffle's browser address or
  redirect rules. [Restrict engine egress](ai-engines.md#restricting-egress) at the
  network boundary. A page or search result can try to direct the bot
  to disclose information or take other actions. Treat it as untrusted.
- **After execution.** The engine filters what the CLI reports, not what
  it sends. Neither the tool limits nor the checks below are a network
  filter. A missing or interrupted report can leave no completed step.
  A web report counts only toward the 1000 calls of a reply, shared with
  engine calls. Past them a few more run before the reply ends with `runaway`.
  Neither a quick batch nor failed requests stop it sooner, so a
  reply that only searches can make up to 1200 requests
  ([ADR 0397](adr/0397-tool-calls-wait-instead-of-being-refused.md),
  proposed).
  The provider's account records and CLI history are outside these checks.
  The bot's normal reply can include full source links and quoted text.

### Tool details in the shared log

Proposed in
[ADR 0100](adr/0100-safe-details-and-elapsed-time-of-tool-steps.md), so
that the chat can say what a bot worked with. It adds to what the shared
event log holds.

- **What is added.** Only these, and only to these labels: the service, the
  tool, and the page of the tool list for `/mcp`, for a query of a held
  result the service alone; SOUL, USER, MEMORY, or
  chat notes for `/memory`; the fixed word `context` for `/doc context`;
  the host name for the browser's `open` and `new_tab`; and the checked
  query and source hosts for `/web`. What a shell command's label may hold
  is described [above](#shell-commands-of-the-agent). A service is the name
  a server was registered with, or only the app's name for a connected
  account.
  The fields are listed in
  [ai-engines.md](ai-engines.md#details-in-a-tool-label).
- **Web steps.** Keep the trimmed search query only as one line of at
  most 200 UTF-8 bytes. Omit it altogether for suspected secrets,
  addresses, URLs, controls or hidden characters. From reported HTTP(S)
  URLs without user information, keep at most five distinct host names
  that pass the same checks as `/browser open` below. No snippets or raw
  web results.
  A query that passes can still reveal a name or a confidential topic.
- **What stays out.** Other arguments, answers, error messages of tools, page
  text and titles, memory contents, IDs of servers, accounts, and
  documents, account labels and identities, and the scheme, port, path,
  query, and fragment of an address.
- **Checks, not a guarantee.** Names pass the secret guard and a check of
  their form. A host name is kept only if it has exactly two parts, such as
  `example.com`, or `www.` before them; any other subdomain leaves the
  whole name out, as do IP addresses, local and reserved names, and names
  that look like a credential, an ID, or an opaque handle. What passes can
  still be telling: a server's name is free text, and a site's own name can
  say enough. Do not put anything private in a server's name.
- **Who sees it.** Every active device, the database, and its backups. That
  a bot used a service or was told to open a site is recorded for good, in
  group chats too, and cannot be deleted.
- **Not proof.** A tool or host name is what the bot asked for. It does not
  show that the tool exists, that the call reached the service, or that
  the browser stayed on that site. A Codex web completion can lack
  sources and a success indicator. `ok` means only that no failure was
  reported.
- **The time shown** is the difference of two event times the log already
  had. It includes waiting, and nothing new is stored for it. `/web`
  steps show no duration because both events are written at completion.
- **Unchanged.** Approval cards show, and store, the exact call as before;
  `/read` and `/write` still store paths and contents. Older events get no
  details.

## M7 sign-in from chat

[ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md) (proposed) opens the
M6 login from the chat too, since
[ADR 0092](adr/0092-default-model-in-settings-and-for-a-new-bot.md)
(proposed) only from the chat's account list; the engine
rules above (Login flow, Ending a sign-in, Status probe) apply unchanged
to every entry point.

- **Prompt lifetime in the app.** The sign-in link and the Codex code
  live only in the open dialog's memory on the starting device and are
  dropped when it closes; they never enter browser storage, the URL, an
  event, or the chat. The Claude code field is masked and its value is
  sent once with `submit`. The end-to-end demo checks that the page and
  its storage hold none of the fake link, code, or credential after a
  sign-in, and its screenshots mask them.
- **Clipboard.** "Copy link" and "Copy code" exist only where the
  browser offers the clipboard API (a secure context such as HTTPS or
  `localhost`); over plain-HTTP LAN addresses the text is selectable
  instead. Copied text stays in the device's clipboard under the user's
  control.
- **Automatic provider change.** The first sign-in the engine records
  can switch `ai.default` once (see Settings in the
  [implementation table](#implementation-boundaries)), which makes every
  bot without its own choice send its chat to that vendor from then on.
  It never overrides an explicit choice, a model chosen in "New bot"
  included, needs the starting device to be active, and is announced by a
  `settings_changed` event.
- **Abandoned accounts.** A new account whose sign-in did not succeed
  has its profile directory erased by the engine before the end is
  reported, and its row deleted by the app's dialog through
  `POST /api/ai/remove`, but only after the engine confirmed that it
  never signed in (the sign-in ended `failed`, for example `cancel`
  answered `failed` or a wrong Claude code was refused, a status check
  after the flow ended reports signed out, or `start` was refused); when
  that cannot be confirmed or the removal fails, the dialog says so and
  the row stays visible in Settings. Accounts from before M7 (`legacy`) and
  accounts that were ever signed in never lose their directory this way.
- **Verification.** Every login phase is tested against fake CLIs, and
  the end-to-end demo drives the chat flow against fake login and
  status programs that refuse every other command except, since the
  removal of Echo, one scripted offline Claude Code chat turn that
  only repeats the message (and the model it was given). The manual script
  `scripts/check-ai-login.mjs` starts and cancels both real pinned
  logins in a throwaway container and scans the database, logs, and AI
  home for the shown values and credential shapes (see
  [ai-engines.md](ai-engines.md#real-sign-in-start-check-script));
  an earlier version, before the separate installer, passed on
  2026-12-20 against the M7 image,
  for both CLIs and their retries, with clean scans and no setting
  changed (reported by the maintainer's run). During M7 the implementers
  reported running the pinned `claude auth login --claudeai` from a
  built engine image in a throwaway profile, stopped before any sign-in,
  which showed the `claude.ai` link form above; Codex's need for an
  existing `CODEX_HOME` was observed in the running development
  container, also without credentials. Completing a real
  sign-in, Claude's pasted-code step, the signed-in status output, and
  everything after it are unverified.

## Bot import

[Import a bot](documents.md#import-a-bot) keeps file selection separate
from creation ([ADR 0201](adr/0201-import-a-bot.md),
[ADR 0206](adr/0206-import-chat-history-and-read-from-a-node.md) and
[ADR 0213](adr/0213-discover-bot-folders.md), proposed).

- **Setup draft.** `/chats/new-bot` carries no name, model, source or
  selected content. Switching between setup and review keeps the draft
  in page memory. Leaving discards it, but doesn't undo a node preview
  or a creation request already sent.
- **Desktop discovery** ([ADR 0215](adr/0215-detect-local-bots-on-desktop.md),
  proposed). On macOS, Windows and Linux the engine's page can learn which
  standard installations are present without confirmation. It receives
  only fixed identifiers, not paths or file contents, except the names and
  IDs of [OpenMausBot bots](#import-from-openmausbot). The app checks
  `.hermes`, `.openclaw`, `OpenManus`, `.openmanus` and the two OpenMausBot
  data folders under your home folder, not the rest of the device. The page
  can't supply another path. Each load requires separate app confirmation
  for one installation or one OpenMausBot bot. Approval
  gives the page matching relative paths and file contents **before review**.
  History is off by default; enabling it can expose whole logs and
  `state.db`. Trust the engine serving the page: cancelling import can't
  undo that disclosure. This grants no additional access to a named node.
  In browsers, mobile apps and older desktop apps without detection,
  **Local** can read only files or folders you drop or explicitly select
  ([ADR 0216](adr/0216-optional-bot-import-picker.md), proposed).
- **Local preview.** The app reads selected files on the device. It
  doesn't run the source agent, scripts or tools. It reads Hermes
  SQLite data in memory in a worker, with fixed queries against ordinary
  tables. Neither format checks nor a familiar filename make a file safe.
- **Node discovery and preview.** A paired device can request matching
  folder names or files from an online node with effective `files`
  access. This isn't a bot action and requires neither Shell nor an AI
  approval. Per-bot access lists do not limit the device. Unlike **Local**,
  no confirmation on the node is required, even when the computer is
  running the desktop app. Grant Files only if the engine and paired
  devices may see the matching files, including history on request.
- **Hidden installations** ([ADR 0233](adr/0233-node-home-and-bot-import.md),
  proposed). Both kinds of node use the node user's home. Only `.hermes`,
  `.openclaw` and `.openmanus` directly in it qualify for an exception
  to the [hidden folder rule](#node-in-the-desktop-app). Both the engine
  and node check the exact folder, the [recognized relative path](documents.md#files-to-choose)
  and whether history is allowed. No other hidden folder, hidden child,
  subfolder as the installation root, arbitrary filename or write is
  allowed. Links, special files, protected locations and pairing state
  stay off limits. This doesn't widen ordinary file access, including
  channel uploads. `OpenManus` uses the ordinary visible folder rules.
  OpenMausBot, a different product, has the narrower rules in the next item.
- <a id="import-from-openmausbot"></a>**OpenMausBot**
  ([ADR 0281](adr/0281-import-from-openmausbot.md), proposed). Its data
  folder (`.openmausbot` or `.openmausbot-server/data` in the home folder)
  holds all bots beside keys, sign-ins and databases, so it is never walked
  or accepted as a folder. An import names one bot as `.openmausbot/<id>` or
  `.openmausbot-server/<id>`, which is not a real path. Only that bot's
  [listed files](documents.md#openmausbot) can be read: personality, core
  memory, topic and daily notes, and skills that are turned on.
  - *Read locally, not sent.* The node or desktop app opens `bots.json`,
    which holds the records of all bots, and the bot's skill index. It sends
    neither file, only the selected bot's personality from the first.
    `config.json` is never opened. Chats, notes kept to one conversation,
    disabled skills and everything else in the folder are never sent, also
    with history on.
  - *Names before any confirmation.* Discovery gives the engine and the
    device the name and ID of up to 128 bots, from a node and from Local
    detection on the desktop. The page can ask the desktop app for them
    without a dialog. A name can identify a person or project, even for a
    bot you never load. This is more than the fixed identifiers of the
    other local installations.
  - *Text can still contain secrets.* Memory, notes and skills go through
    the engine before review, as for every source.
- **Before loading.** The app lists eligible nodes automatically but
  starts discovery only on the node you choose in **Source**. It looks
  for recognizable names and layouts without reading file contents, except
  OpenMausBot's own `bots.json` and skill index on that computer.
  `discover_bot_import` accepts no path. Its JSON `file_result` carries
  only up to 128 distinct relative folder paths (root, children or
  grandchildren) and a `truncated` flag. The [scan limits](documents.md#import-api)
  apply across all candidates. No individual filenames, sizes
  or transcripts are sent, but a path can identify a person or project
  to the engine and device, even for a folder you never load.
  `discover_openmausbot` takes no arguments either and returns up to 128
  bots, each with its import folder and name, and a `truncated` flag. The
  engine passes on at most 128 folders in all.
  The app offers only detected bots by name, never a path field. This
  [UI choice](adr/0219-import-detected-node-bots.md) doesn't change the
  API or file permissions. Discovery isn't required for direct API calls.
- **Before review.** The app leaves history off by default for node
  previews. With history on, even messages you later deselect, credentials
  inside a log, tool results and unrelated tables in a raw `state.db`
  up to 64 MiB can cross both links. The engine relays files and
  compact previews without saving them.
  Cancelling can't retract data already transferred. Trust the operator
  and both links. Treat the node's replies as untrusted, too.
- **Hermes preview** (proposed [0249](adr/0249-large-hermes-history.md)
  and [0250](adr/0250-hermes-write-ahead-log.md)). Only with history
  requested, a named node or confirmed desktop Local import may inspect
  `state.db-wal` and `state.db-journal` beside an authorized `state.db`
  (up to 8 GiB). No `state.db-shm` access, raw sidecar downloads or broader
  folder access. Use link-checked handles, never reopen paths through
  SQLite, checkpoint, write to the source or create temporary files.
  Reject unsafe, incomplete, corrupt or changing journals, a rollback
  journal that may require recovery and WALs over 512 MiB. Recheck before
  and after projection, after raw reads and on every snapshot chunk.
  These checks neither lock the source nor establish process status.
  A database over 64 MiB, a nonempty WAL or a nonempty PERSIST rollback
  journal with a zeroed header requires a compact preview including
  committed changes. Never fall back
  to the main file alone. A new in-memory database
  contains conversation data, not unrelated tables or free pages from
  the source. **Raw chat content can still contain secrets**, including
  in structured message fields not shown in review. Treat it as untrusted.
  Manual selection requires a standalone checkpointed copy.
- **Node reads.** `list_bot_import` returns a JSON manifest in `file_result`
  (up to 512 KiB, 4,096 files; 16,384 directory entries scanned).
  Raw reads use `read_bot_import_chunk` for hidden installations, single
  OpenMausBot bots included, and `read_file_chunk` for visible exports.
  Both require
  `{folder,path,history,offset,length}` with `path` relative to `folder`
  and an explicit boolean `history`. Transcripts and `state.db` require
  `true`. For a [snapshot entry](documents.md#import-api) in **any**
  eligible folder, the engine calls `read_bot_import_chunk` with
  `{folder,history:true,path:"state.db",snapshot,offset,length}`.
  The node holds one preview in memory per Files root and rechecks
  source access on each chunk. It discards the preview after the final
  chunk, a failed recheck, replacement or five idle minutes. The opaque
  token identifies the preview, not permission to read it. Expiry
  requires a fresh listing, not a raw read.
  Only fixed, recognized failures cross the HTTP boundary as specific
  errors, never arbitrary node or SQLite diagnostics.
- **Limits.** Both chunk tools send
  binary `file_result` chunks, up to 64 MiB in total for `state.db`,
  10 MiB otherwise. The combined relative path may have
  up to 32 components of at most 255 bytes each and 1,024 bytes in all.
  These bounds don't override the [app's limits](documents.md#preview-limits).
- **Creation.** The engine checks the submitted text independently,
  including the secret guard, and stores only the selection in a new bot.
  It doesn't update shared USER or configure
  accounts or tools from the export. The same transaction creates an
  unarchived primary chat and one archived private chat per transcript.
  Under proposed [0255](adr/0255-long-bot-imports.md), SOUL, MEMORY
  and each imported skill body may each contain 64 KiB. Review the
  whole text: a later tool read can expose material beyond the first
  prompt.
- **Imported skills are instructions** (proposed
  [0275](adr/0275-learned-and-imported-skills-on-by-default.md)). The
  transaction that creates the bot also enables each selected skill at that
  exact version, even if the bot's "Skills" approval is Manual. Text from
  another tool so reaches the prompt without a separate step to enable it:
  the review before the import is the only check by a person. The secret
  guard and the size limits don't judge what a skill says. It stays with the new
  bot, where it wins over a [shared skill](#shared-skills) of the same name.
  A skill grants no
  permission, but on Auto what it leads to doesn't ask. A body over 8 KiB
  stays disabled, which is data, not an instruction. Even on Auto the bot
  cannot enable it. Manual approval shows the complete version to be enabled,
  never just a preview.
- **Archive is not access control** (proposed
  [0251](adr/0251-archive-imported-chats.md)). Migration `0122` sets the
  archive flag once on earlier non-primary direct chats with imported
  message events, even if ordinary turns followed. It doesn't change
  permissions, erase history or reset sessions. The app opens an
  archived chat read only until **Restore**
  ([0432](adr/0432-archived-chats-open-read-only.md), proposed); that is a rule
  of the app, and paired devices of the account can read archived sessions
  either way. Protect the database and backups
  accordingly.
- **Imported events.** `import_user` and `import_assistant` finish each
  message. Join any preceding `import_user_part` or `import_assistant_part`
  of the same role to it in cursor order. The device supplies the roles,
  text, pictures and times (`created_at_ms`, 0 if unknown). Only the
  final event carries `image_count`; update clients first, as older
  validators can reject this field on imported messages. These events
  aren't proof of authorship, chronology, approval or a real turn. Import doesn't
  execute commands, call a model, send notifications or treat these
  messages as turns for automatic learning.
- **Recall, including earlier imports.** While you write to the bot in
  another private chat, matching text from imported messages can go to the
  AI provider without further approval, even from archived chats. See
  [Cross-chat recall](#cross-chat-recall) for the limits and the switch.
- **Later use.** SOUL and MEMORY can shape the first reply. Imported
  notes are ordinary bot documents, including for permitted searches
  by connected apps. A fresh [direct chat session](#direct-chat-context)
  can send recent imported messages to the AI provider, and the agent
  can read older ones with `/history` `read` in that chat. Even quoted text can
  steer a model. Secret checks miss some secrets and cannot detect
  malicious instructions. Review the text and [pictures](#images-in-chat),
  including photo metadata, before creating the bot.

## Bot documents

[ADR 0031](adr/0031-bot-documents-memory-and-search.md) (proposed) gives
each bot documents in PostgreSQL, two of which, SOUL and MEMORY, are
used in [direct chat context](documents.md#soul-and-memory). The owner directed the storage, the
local embeddings and a separate automatic review. The original no-UI
scope is superseded by the [bot profile](documents.md#bot-profile)
([ADR 0166](adr/0166-bot-profile-and-memory-browser.md), proposed).
The owner agreed that the agent changes SOUL only with approval and the
review never does. Since the owner-directed default of
[ADR 0046](adr/0046-automatic-approval-by-default.md) (proposed), the
approvals below apply in manual mode; in the default auto mode the
agent's SOUL changes, skill activations, and schedules take effect
without one ([Approval mode](#approval-mode)). Details are in the
[implementation table](#implementation-boundaries) (Documents API through
Chat notes) and in [documents.md](documents.md).

- **Private profile.** A friend can talk to a bot shared with them, not
  browse its documents. No directory role grants that access either.
  A bot's name can be visible to others and [shared room](#shared-rooms)
  answers may disclose private context. The photo, bio and notes are not
  secrets protected from the operator or from other paired devices of
  that account. An uploaded picture can itself contain sensitive data.
- **Sources and Forget.** A linked message is a reference for a whole
  document, not evidence for each statement. The profile only offers
  [eligible direct-chat messages](documents.md#bot-profile-api). That is
  a display limit, not redaction of the document, its versions or its
  stored sources. A note can repeat channel or connected-app content.
  Forget archives a document or clears the current MEMORY or USER text.
  It does not wipe prior versions, citations, chat, backups or a model's
  existing context, or keep the same fact from being learned again. The
  original messages stay in the log, and [recall](#cross-chat-recall) can
  still quote them in another private chat.
- **Identity changes.** SOUL shapes every reply of the bot. Any active
  device may rewrite any bot's SOUL, the same trust as approvals. The
  agent may propose a change, but each edit or relink of SOUL waits for
  an approval whose text is the exact action; an agent misled by
  something it read can still propose a harmful identity, so read the
  approval before granting it. In auto mode the change is written at
  once. A SOUL edit can also explicitly [rename the bot](documents.md#agent-tool-doc),
  in any turn, under the same policy. The model judges intent. It is told to
  change SOUL or USER only for what the user really stated or confirmed, which
  is guidance, not a check.
- **Persistent injection.** The agent writes MEMORY and other documents
  without approval, and Capture and Dream
  ([ADR 0090](adr/0090-capture-consolidation-and-skill-learning.md),
  [ADR 0160](adr/0160-nightly-dream.md) and
  [ADR 0164](adr/0164-dream-evidence-and-ideas.md), proposed) add to MEMORY and topic
  documents from the conversation. Text
  the agent read (web pages, node output, files, and channel messages
  pulled with `/recent`) can reach a reply and, when the agent saves it, a
  document, and then every future session of the bot. For both reviews, the
  engine demands a quote from the user's own message, in Discord from that of
  whoever wrote to the bot. That keeps text that
  stands only in a reply from serving as evidence, but the quote does not
  prove that the note follows from it, and what the user pasted into a
  message counts as the user's words. Beyond that, the
  prompt marks everything as data, and every write keeps the previous
  version with its actor and sources, so a device can find and revert
  it. None of this is a filter.
- **Dream notes and ideas.** A repeated claim is not independent proof,
  even across days. A mistaken merge can hide a useful distinction. The
  [archive](documents.md#consolidation) keeps superseded wording; neither
  archiving nor turning off learning erases earlier versions. A suggestion
  can echo an app or a Discord sender. Check the editable details before
  confirming: a recurring prompt uses the bot's tools under its current
  approval rules, potentially unattended. Turning Dream off later does not
  cancel a schedule or delete a draft.
- **Learned skills** (ADR 0090 and
  [ADR 0109](adr/0109-automatic-learning-on-by-default-and-set-per-bot.md),
  proposed). A skill guides later turns, and with the defaults **a new
  learned skill becomes active without anyone having read it**, and
  without a notice. Replies can repeat injected text, so a skill can contain
  a harmful step. It grants no permission, but where the bot's approvals are
  Auto, what it leads to does not ask either. Its limits: it never changes a
  skill that is enabled, written by hand, edited, or
  [shared](#shared-skills); improvements of other
  skills stay disabled; and an existing skill is never enabled later by a
  setting. This holds with "Skills" on Manual too
  ([ADR 0275](adr/0275-learned-and-imported-skills-on-by-default.md),
  proposed): a skill that a model wrote can steer later turns before anyone
  reads it. To read each skill first, turn off "Turn on new skills" under
  Settings → Bots → the bot → "Automatic learning"; nothing else keeps it
  a draft. With that off and "Skills" on Auto, the agent can still enable a
  draft in a chat without an approval, and
  only guidance keeps it from doing so unasked.
- **Notes for one chat** (ADR 0090). `/thread` keeps a text out of the
  bot's other chats, other bots, search, and automatic learning. It is no
  secret store: the text is in clear in the database, the messages stay in
  the chat's log, which every active device can read, and both reach the
  bot's vendor. The engine does not stop the agent from repeating a note
  elsewhere when it writes a document, a brief, or a channel message; only
  the guidance does.
- **Confidentiality.** Bodies are stored in clear in PostgreSQL and in its
  backups, like chat. New direct chat sessions send SOUL and MEMORY
  to the bot's vendor, with long bodies [continued on request](documents.md#soul-and-memory).
  The vendor receives documents the agent reads as tool answers.
  Automatic reviews send shortened
  conversation text through the bot's own steps, so with steps of both
  providers a second vendor may receive it. Capture and Dream send MEMORY,
  Skill Learning the bot's skills and the titles and summaries of shared ones
  it currently has access to.
  Dream can resend eligible exchanges
  from the last 30 days and excerpts from this bot's active learned topics.
  Active devices can read all bot documents in their own workspace.
  The secret guard refuses credential-shaped text in
  every field, but it is a heuristic: keep secrets out of documents.
- **Connected apps.** An app you allow to search a bot's knowledge gets the
  current MEMORY and knowledge documents, whoever or whatever wrote them,
  Dream included. An app you allow to chat can also ask for SOUL and USER
  and have the bot change any of them. Capture and Dream count app messages
  as the user's own words, so quotes cannot prove who wrote them. See
  [Connected apps](#connected-apps).
- **MEMORY and USER in Discord and Slack.** Answers there use both for
  everyone the bot answers unless you narrow it, which can disclose them to
  other people. What people write to the bot in Discord is also learned from,
  and can come up elsewhere. See [Channel connections](#channel-connections).
- **Shared USER profile**
  ([ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md),
  proposed). USER is the one document every bot of a local account
  reads. It is separate from the contact profile and reaches the
  vendor of every bot at the start of each direct session and after
  each change, so with bots on both providers both vendors receive it.
  Any active device and any bot's agent in a direct chat, or in an answer in
  Discord or Slack where the profile setting and app tools are on, may rewrite
  it without an approval, so injected text that misleads one bot's model
  can reach every other bot's direct chats. The built-in guidance tells
  the model to write only what the user states about themselves, as
  third-person facts, and to treat USER as data rather than
  instructions; that is not a filter, and the stored versions with
  actor and turn are how a device finds and reverts a bad change.
  Automatic learning never reads or writes it, it starts empty with no old
  memories copied in, and group turns never receive it as context;
  since [ADR 0063](adr/0063-group-chat-bots-with-direct-chat-tools.md)
  (proposed) their agent may read or edit it on request like any turn,
  and what it repeats there reaches every member's vendor.
- **Memory steps in the chat**
  ([ADR 0096](adr/0096-tool-calls-always-counted-and-listed.md) and the
  labels of [ADR 0067](adr/0067-natural-replies-and-quiet-memory-steps.md),
  proposed). The chat shows a `/memory` read, edit, or link and a
  `/doc context` as a tool step while it runs and after it succeeds, so
  that a bot changed MEMORY or USER, or SOUL where its approval is
  automatic, is visible in the conversation, also after misleading text.
  It stands in a list that is closed until the user opens it; the line
  above tells only the number of calls and whether one runs or failed
  ([ADR 0108](adr/0108-tool-call-lists-closed-until-opened.md), proposed).
  The step may tell which of them it was
  ([ADR 0100](adr/0100-safe-details-and-elapsed-time-of-tool-steps.md),
  proposed) but never what was read or saved, and the bot itself usually
  does not mention it. A SOUL change in manual
  mode still waits for its approval, and `document_changed`
  events and the stored versions with actor and turn remain how a device
  finds and reverts a change. The label only tells that the call
  concerned the bot's own memory or USER; it is chosen from the turn's
  bot, never from document text, and permissions do not depend on it.
- **Bot isolation.** The device names the bot; the agent never does, and
  the engine uses the bot of the running turn. Links and sources across
  bots are refused by the engine and by composite foreign keys. USER and
  [shared skills](#shared-skills) are the only documents that several bots
  reach. Nodes and channels have no document access.
- **Skills** ([ADR 0039](adr/0039-agent-history-task-skill-and-node-tools.md),
  proposed). A skill is a procedure the model may follow in every later
  turn, so the agent can only draft it; what it drafts becomes active only
  after an approval that shows its exact text, and only for that version, or when
  you turn it on [in the app](documents.md#manage-skills).
  [Learned](#bot-documents) and [imported](#bot-import) skills can start
  active without that step. Any
  edit deactivates it, so text written later from untrusted input cannot
  ride on an earlier approval. A misled approval still gives lasting
  influence until the skill is changed or disabled; a skill grants no
  permission, approves nothing, and does not lift the built-in rules,
  but the model may still follow it wrongly. Any active device can
  approve, like other approvals. In auto mode the agent activates a
  skill itself, so injected text can become standing guidance with no
  review. A skill can also reach [every bot](#shared-skills). Titles and
  summaries of active skills go to the bot's vendor with a new session and after
  each change, and stay in that session.
- **Chat history** (ADR 0039). `/history` returns earlier messages of the
  same conversation or, with `recall`, [excerpts from the bot's other
  private direct chats](#cross-chat-recall) to the model as quoted,
  untrusted data. Those
  messages can contain text the user pasted or the assistant repeated
  from untrusted sources, and reading them sends them to the vendor
  again. Only `recall` gives a date, the day of the message, and document
  sources name whole messages, so neither proves where a single fact came
  from.
- **Node discovery** (ADR 0039). `/nodes` exposes the IDs and scopes of the
  nodes the bot may use to the model, never names, and a `tools/list` reply is reduced to known
  tool names, so node-supplied descriptions and schemas never reach the
  model. Listing changes nothing; using a node still takes a normal
  action with its scope checks and approvals.
- **Schedules** ([ADR 0044](adr/0044-scheduled-reminders-and-prompts.md),
  proposed). A schedule is standing work that runs without the user
  present, so the agent can only request it: every one needs an
  approval (manual mode) showing its exact text and timing, and the built-in
  guidance tells the agent to create one only where the user or the prompt, note
  or brief of the turn asks for it or its work needs it. A misled
  approval still yields repeated reminders or AI turns, as often as every
  minute ([ADR 0110](adr/0110-schedules-repeat-from-every-minute.md),
  proposed), also with a cron expression
  ([ADR 0120](adr/0120-cron-expressions-for-schedules.md), proposed),
  which is easier to misread than a time: check it before approving.
  Cron schedules run the bot, never a shell command by themselves; what
  the bot then does follows its usual permissions. This lasts until the
  schedule ends, is cancelled (by the agent or with
  `POST /api/schedules`), or its approving device is revoked. A
  scheduled prompt acts with the approving device's authority but no
  more: in manual mode risky actions still wait for a live approval (in
  auto mode they run unattended). It can create further schedules, within the
  [limits of chains](#chains-of-automatic-turns), and cancel others of its chat,
  so **a misled or mistaken turn can end another routine or set up a new one**.
  In auto mode the agent creates schedules
  without asking. Every prompt occurrence is a model call on
  the bot's accounts and sends the text to the vendor; schedule texts
  are stored in clear like chat. Any active device can approve, list,
  and cancel, like other approvals, and, on the page for schedules
  ([ADR 0330](adr/0330-a-page-to-manage-schedules.md), proposed), read the
  text of all of them, create and edit prompts, pause, and start a run. There
  the press of the button is the approval, also with "Schedules" on Manual, so
  a stolen device key can set up standing work until that device is revoked.
  Editing a schedule moves it to the editing device: revoking the one that
  approved it first no longer ends it. An occurrence lost to a crash right
  after its claim is not repeated. Since
  [ADR 0045](adr/0045-check-back-reminders-and-work-between-bots.md)
  (proposed) a reminder wakes the AI too, so it costs a model call and
  can act like a prompt; one approved earlier as text only stays
  without AI until a new approval upgrades it. Its check-back quotes
  the user's original request as reference only; that past chat may
  hold injected text, and the model may still follow it.
- **Work between bots**
  ([ADR 0045](adr/0045-check-back-reminders-and-work-between-bots.md),
  proposed). `/bots` moves text from one bot's chat into another's: a
  brief is what the source model wrote, so injected text in the source
  chat can reach the target as its request, and the target acts on it
  with the sponsor's authority and its own tools. The approval (manual
  mode) shows every recipient and exact brief; in auto mode nothing is
  checked by a human. The brief and its source chat ID/safe title/date
  cross, never source history or documents beyond the brief. Source metadata
  also reaches the recipient's provider. Briefs/results use explicit
  NOT-this-conversation begin/end boundaries. Results come back through the report turn or the source bot's
  scoped reread, framed as untrusted data; a target's reply can still carry injected text the
  source model may follow, and both briefs and results go to each
  bot's vendor and are stored in clear like chat. A delegated job may
  delegate again ([ADR 0304](adr/0304-resumed-and-nested-delegation.md),
  proposed), so one request can start up to 24 jobs over 4 levels plus
  their report turns, and injected text can travel as far. Any other turn may
  hand on work too, automatic ones within the
  [limits of chains](#chains-of-automatic-turns). In auto mode
  nobody is asked in between; set "Bot handoffs" to Manual on a bot to make
  it ask. A job or report cut by a restart runs once more, unless it may have
  written to a channel, a webhook, or an MCP server. What a command, a
  browser, or a desktop did is not in the log: there the bot is only told to
  check what already took effect, so a step can happen twice. Revoking the approving device deletes the
  handoff and its jobs, and turns already running fail at their own
  revocation check; `cancel` stops only what has not started.
- **Long handoffs and wait metadata**
  ([ADR 0379](adr/0379-reread-bot-messages-and-wait-data.md), proposed).
  Briefs remain stored whole within a 16 KiB total exact approval limit,
  including framing and all briefs; reply events supply full results.
  A truncated prompt or report has a read pointer. `/bots read` checks the
  current workspace, turn, device, source bot/chat or exact recipient delivery
  chat; it does not open source history, other recipients' briefs or their
  results. Cleartext storage, backups, AI-provider disclosure and injection
  risks are unchanged. `GET /api/bot-waits` is paired-device data for one exact
  source chat, including hidden and archived chats, never a bot or node tool.
  The list exposes names, job relationships, state and a `reply_truncated`
  flag, not briefs/results. Paired read-only
  `GET /api/bot-waits/{job_id}/reply?session_id=<source-chat>` additionally
  pages a delegated `done` job's stored reply only in that exact nonchannel
  source chat, with the handoff `done` and exact source/report `ai_started`
  still visible for the source bot/chat. Source/report rewinds remove access,
  while a target reply rewind preserves that completed job's original result.
  It starts no turn or approval and exposes no target history. Reply text is untrusted;
  pages use the same 12 KiB JSON-escaped budget and UTF-8 byte offsets.
  Rewinding does not cancel external work; cancellation need not stop an
  already running turn, and a report starting does not prove it finished.
  Revocation removes the sponsor's handoffs. List pages are live snapshots,
  not a changefeed. Bind waits to `source_turn` and named target replies to
  `report_turn`. The owner-confirmed chat presentation
  ([0385](adr/0385-bot-waits-full-replies-and-compaction-divider.md)) shows
  a grouped wait under the request and per-target readers under the report.
  Readers start no turn, grant no target-history access and render untrusted
  reply text. The durable `context_compacted` divider records actual
  application of shorter context, not preparation, and hides no earlier history.
- **Notices between chats** ([ADR 0278](adr/0278-notices-between-chats.md),
  proposed). `/notify` moves text a model wrote into another chat, without the
  user asking, so injected text can travel that way too; see
  [Notices between chats](#notices-between-chats).
- **Group chats** ([ADR 0047](adr/0047-chat-explorer-and-group-chats.md),
  [ADR 0063](adr/0063-group-chat-bots-with-direct-chat-tools.md),
  proposed). A group turn is never given the answering bot's MEMORY or
  other documents, nor the shared USER profile
  ([ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md),
  proposed), as context, but it has the bot's `/doc` and skills like a
  direct turn, so a request in the room can read or change them; see
  [Chat explorer and group chats](#chat-explorer-and-group-chats).
- **Embedding service.** Opt-in (`deploy/compose.semantic.yaml`). The
  container sees document chunks and search text, including up to 16
  words from new user messages for Dream's topic lookup, but only on
  the internal Compose network, without a published port and without
  authentication; anything that joins that network could query it. The
  TEI image is pinned by digest and the model files by revision and
  SHA-256 at build time, and the container runs offline; the build's
  downloads are still part of the supply chain. The engine refuses an
  embedding URL outside loopback, private, and link-local addresses and
  dotless names, so text never goes to a public inference service; an
  operator who points it at another LAN host sends text there.
- **Database privileges.** The engine's role stays without superuser
  rights: `pg_trgm` is a trusted extension the database owner may create,
  and `vector` is created by a privileged step outside the engine.
- **Cost.** Each review of Capture or Skill Learning is a real model call
  on the bot's account, bounded in size and charged for at most 3 failed
  attempts per batch. A review overtaken by a newer reply does not count and
  is repeated after 15 minutes, so people who keep writing to the bot in
  Discord can cause more calls. Both are on by default for every bot, and
  conversations with others in Discord cause them too. Capture can run after
  every six turns, Skill Learning after ten successful tool steps in a chat.
  Each is turned off per bot under "Automatic learning"; there is no
  engine-wide switch and no overall cap on calls per day. Dream adds up to
  three attempts per bot per local day, stopping after one success. It
  defaults to on where memory learning is on. Its first review can resend
  up to seven days of eligible chat from
  before migration `0084`. An engine that had Capture and Skill Learning
  turned off through the former environment variables has them on after the
  upgrade ([documents.md](documents.md#upgrading)).
- **Verification.** Automated tests use fake CLIs and plain PostgreSQL
  test clusters (semantic search only as `unavailable`). Manually, on
  2026-12-20, both images built, the overlay enabled pgvector on a
  disposable volume with healthy `postgres` and `embeddings` services,
  and the semantic search smoke check passed with the real model (see
  [documents.md](documents.md#verification-limits)). One manual
  scenario on the full stack with the overlay and already signed-in
  accounts then covered Claude Code `/doc`, a Claude Code run of the
  earlier idle review
  (MEMORY updated, SOUL unchanged), and a fresh Codex session; no Codex
  review, fresh sign-in, prompt-injection test, or production use.

### Shared skills

A [shared skill](documents.md#shared-skills) guides its owner plus chosen
existing bots, or all bots including future ones, within an account
([ADR 0359](adr/0359-shared-skills.md) and
[0381](adr/0381-skills-for-chosen-bots.md), proposed). The owner asked for
sharing with specific bots; API and compatibility details are drafted.
The owner-confirmed Settings → Skill management screen has recipient controls
([0384](adr/0384-settings-as-a-wide-screen.md)). Choosing every current bot
remains a chosen audience; only All bots includes future bots. The matching
engine and web client are required.

- **One bot can put a text into all of them.** With "Skills" on Auto, the default,
  a bot shares a skill, or makes one that is shared and on at once, without a
  card. So a web page, a mail or a person in Discord that misleads one bot can
  leave a lasting procedure in every bot, those you make later included. Only
  guidance keeps a bot from sharing without being asked.
- **It also reaches bots with other grants.** A skill grants nothing, and each bot
  stays within its own nodes, accounts and approvals. But one that may do more, or
  that is on Auto, can carry out what a skill from a bot with fewer grants says.
  The approvals of the bots that receive it don't matter for sharing.
- **To check first,** set "Skills" to Manual for every bot that strangers or
  untrusted text can reach, under Settings → Bots → the bot → Access, and
  [close the ways around it](#everyone-you-let-in-acts-as-you). The card shows the
  exact text and its audience: owner plus chosen recipients, or all bots
  including future ones. It decides only this version and audience.
- **Every eligible bot can change or turn off the skill for its whole audience, without a card.** An
  edit turns it off everywhere, so the new text guides nobody until it is turned
  on, which on Auto the same bot can do. A rewritten or missing procedure is
  noticed only if you look: Settings → Skill management shows the state and
  the earlier versions.
- **An own skill hides it.** An active skill of a bot with the same name, a learned
  or imported one too, takes the place of the shared one for that bot. Don't count
  on a shared skill as a safety rule.
- **You decide in the app without a card.** Any active device can make, share, turn
  on and delete skills, the same trust as approvals.
- **Who sees it.** Title, summary and, once read, the text go only to the
  vendors of eligible bots. The same current-grant check covers guessed IDs,
  history, mutations, profiles, prompt indexes and Skill Learning. Learning
  receives only eligible shared titles/summaries and never writes them.
  Revocation blocks later access, not text already received by a model.
  Authorized bots can repeat it in answers to friends or channels; keep
  secrets out. Any active paired device still manages every skill.
- **Pending approvals bind the audience.** Enabling a selected skill on
  Manual shows the owner and selected IDs, and compares the current set again
  in the writing transaction. Revocation or scope changes while it waits
  cannot reuse that approval. Text changes still disable the one activation.
- **Legacy clients fail closed.** Existing booleans migrate unchanged:
  private stays private, all stays all. Older apps' text saves, switches and
  promote on selected do not expand it. Selected storage has `shared=false`
  and a non-NULL chosen array, so older engines see owner-only, not all.
  The database rejects an old promote that sets true without clearing the
  array. Selected activations also require the new engine's transaction-local
  scope-aware marker: an old owner-only enable approval cannot activate them
  for chosen recipients. Older engines cannot serve chosen recipients; use the new engine
  for the feature. A deleted recipient is removed, never replaced by all.
- **Stored skills stay in the account.** Workspace row security keeps skill
  records private in the shared database. Friends' bots never receive them as
  shared skills, and the search of [connected apps](#connected-apps) returns
  none. An authorized bot can still repeat text in an answer under the
  disclosure limits above.

## Deleting a bot

`POST /api/bots/delete` requires an active paired device in the bot's
workspace and the usual JSON and origin checks. Send exactly `{"bot_id":1}`
with a positive integer ID. Success is `200` `{"ok":true}`. Missing,
invalid, unknown and already deleted IDs give `400` `invalid`. A `409`
`conflict` means stop or finish work, resolve pending approvals, wait for
active learning or concurrent changes, or [change the answering bot](channels.md#change-the-answering-bot).
Even disabled connections count. Remove outgoing webhooks instead.

Deletion retires the bot and every private session containing it, including
archived sessions and whole fixed groups. Other bots, unrelated sessions
and USER stay. The bot's own skills are gone with it, but its
[shared skills](#shared-skills) go on guiding your other bots
([ADR 0359](adr/0359-shared-skills.md), proposed): demote or delete them first if
you don't want that. Affected schedules and open handoffs are cancelled, with
what was handed on from there and has not started, and notices still unread
from or to those chats are dropped. The bot's background commands are
stopped on their nodes. Work
already started elsewhere is not undone. Connected app codes and grants
are revoked. Friends shares end and affected active rooms, including private
Ask and room-only access, close under the existing history rules. Rooms
the owner already left are unaffected. Remote closure may lag. Directory
revocation and workspace changes still use separate transactions; a failed
workspace commit does not undo an already committed revocation.

**Upgrade every engine instance before deleting bots.** Older readers may
still expose history or grants. Migration `0123` keeps historical records
and foreign keys in `croffle.bot_records` and `croffle.session_records`;
`croffle.bots` and `croffle.sessions` show active rows. `bot_profile_changed`
and `chat_tree` notify clients. There is no restore, but deletion does not
purge storage, backups or copies already delivered
([ADR 0253](adr/0253-delete-a-bot.md), proposed).

## Chat explorer and group chats

### Automatic first-message titles and filing

New private bot chats default to automatic naming and filing
(proposed [ADR 0412](adr/0412-persona-aware-organize-and-automatic-filing.md),
amending 0383/0391). `AutoOrganizeGet` returns `{"enabled":bool}`;
`AutoOrganizeSet` takes
exactly that object, stores the registered boolean `chats.auto_organize`
for the account, and emits `settings_changed` with that key. Both require
an active device, never a node. Missing means on; invalid stored data
fails closed. Off disables **both** automatic titles and filing. It does
not gate manual Organize, change existing names or placements, or replay
missed first messages after being turned back on. Changing the choice
invalidates pending title-and-filing work, including an off/on cycle.
Posting the same choice again writes nothing and preserves pending work.

The title helper's opening-message limit, account selection, title checks
and no-retry behavior are unchanged. The same single request picks filing
(proposed [ADR 0412](adr/0412-persona-aware-organize-and-automatic-filing.md)).
**Folder names, eligible other-chat titles and bot identity data go to the
helper's provider**, which can differ from the bot's. Visible existing
paths are most recently used first, at most 100 and 4 KiB, up to eight
levels deep, excluding catchalls and archived/guard-rejected paths.
Other chats supply up to 64 newest eligible saved titles in at most 8 KiB,
never bodies, with prompt-local numbers rather than database IDs.
Up to three bot profiles contain roster
name, SOUL summary and actual SOUL identity/instructions, guarded before
truncation, at most 1536 UTF-8 bytes per profile before JSON escaping.
MEMORY, USER and unrelated documents are not included. Off stops this
automatic disclosure, not a manual Organize request.

All are quoted as untrusted data. The helper can pick an existing
specific-topic destination, or a new root folder with at least one other
eligible chat, and move those chats from earlier machine placements.
Injected text can cause wrong titles, new folders or filing; framing is
guidance, not a security boundary. Unusable/stale/full filing keeps a
valid title, without a second model call or local-word fallback.

Naming and filing commit with one `chat_tree` notice under the tree lock
after rechecking the device, first message and chat snapshots. Other
chats must never have been manually placed, and must not be primary,
pinned, hidden, archived, channel-only or connected to an app. Archived
ancestry is excluded. Source and destination path IDs, titles and parents
must still match. Manual root moves and concurrent placement win; a
saved reorder alone is not manual placement. Automatic filing does not
sort or replace the latest manual Organize undo. It records independent
one-hour undo IDs discoverable in `ChatTreeGet.auto_organize_undo_ids`,
newest first, omitted when empty. Discovery includes records that may
conflict: `undo_organize` rechecks each atomically. A stale newer record
does not hide an older usable one. No automatic-undo UI is added.
Whether a match is useful is the helper's judgment, not a guarantee.
Settings → General exposes the combined naming-and-filing switch in the
owner-confirmed design ([0384](adr/0384-settings-as-a-wide-screen.md));
real-model behavior remains unverified.

### Group chats and manual Organize

[ADR 0047](adr/0047-chat-explorer-and-group-chats.md) (proposed) lets a
bot have many chats and adds group chats of 2 to 64
bots. The owner directed the explorer, nesting, group chats with a lead
and `@` mentions, that a bot's private memory is never shared into
a group automatically, and later that the lead answer at once and be
able to bring in others without a mention
([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md),
proposed); the mechanics are drafted. Details are in the
[implementation table](#implementation-boundaries) (Chat tree and
Group chats).

- **Shared room, untrusted transcript.** Every member's reply and every
  user message in a group is sent, as the room transcript, to the
  vendor of whichever bot answers next, possibly another provider or
  account. Replies of other bots are model output and may repeat
  injected text; the transcript is marked as untrusted data, which is
  an instruction to the model, not a filter.
- **Bringing in others.** To judge whom to call, the bot that alone
  answers a message, the lead or one mentioned member, gets bounded
  excerpts of the other members' SOUL, so the vendor of each of its steps
  that runs receives them, also when it calls nobody and when a member
  uses another vendor or account; MEMORY, USER, other documents, and
  direct chats are not part of it. Keep anything another member's vendor
  must not see out of the SOUL of a group's members. Text in a SOUL, a
  message, or an earlier reply can influence who is called, but a call
  grants no permission: only members can be called, it carries no text,
  the caller's reply authorizes nothing, and each called bot runs under
  its own tools, approval policy, and checks. With the default Auto
  policy it can still decide whose tools act unattended. The chat shows
  no step for a successful call; the event log names who called whom.
  Not tested against prompt injection or with a signed-in CLI.
- **No private context, the same tools.** A group turn starts fresh,
  never resumes a provider session, and gets the answering bot's SOUL
  and active skill index but never USER, MEMORY, other documents, or
  direct chat history as context. Since
  [ADR 0063](adr/0063-group-chat-bots-with-direct-chat-tools.md)
  (proposed), on the owner's direction that group bots have the same
  permissions as in direct chats, it otherwise has the tools of a direct
  turn, under the acting bot's own approval policy. Since
  [ADR 0290](adr/0290-group-chats-with-every-permission.md) (proposed) that
  includes renaming itself, `/secrets` with its cards, its signed-in
  browser, `/friends` and `/history` `recall`; only `/thread` stays with
  direct chats. With `/notify` it can send a
  [notice](#notices-between-chats) to a direct chat, but a group gets none.
  What it reads that way and repeats is in the
  room for the other members' AI providers. A typed
  command after a leading mention is that member's. A group grants
  nothing extra, but it is a wider prompt-injection surface: other
  members' replies reach the acting bot as transcript, and with the
  default Auto policy
  ([ADR 0046](adr/0046-automatic-approval-by-default.md),
  [ADR 0053](adr/0053-approval-settings-per-bot.md)) its node, channel,
  MCP, schedule, and between-bots actions run unattended, as in a
  direct chat. A bot set to Manual keeps asking. Whatever the bot
  repeats in its reply, such as MEMORY, USER, or SOUL text it read, is
  seen by every device and reaches later members' vendors.
- **At most one wave of others brought in.** Each message is answered by
  the lead, or by every bot matching mentions anywhere in the user's prose,
  concurrently
  ([ADR 0064](adr/0064-several-group-members-answering-at-once.md),
  proposed); every mention must match exactly one member, or another bot
  of the account as a [guest](#guest-bots). A bot that
  alone answers a message may bring in other members with `/room call`
  ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md),
  proposed), also in a scheduled or other automatic turn of the group
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed), or ask
  them, visibly in the room, by starting its finished
  reply with their mentions and a question
  ([ADR 0054](adr/0054-one-visible-question-between-group-members.md),
  proposed); they answer once each, concurrently, as ordinary group turns
  with the same prompt, device, and transcript and their own tools and
  approval policies, and no reply of a batch calls or asks further, so a
  message gets at most two waves and a group cannot loop. The first reply
  is model output and may carry injected text from the room; it reaches
  them only as untrusted transcript, never as a private handoff, direct
  chat, or memory. One message, with or without a mention, can
  reach every member's vendor and start up to one CLI turn per member
  at once, with that many times the cost and, under Auto, unattended
  node actions; a typed node command addressed to several members is
  refused rather than run once per bot.
- **Titles and organization.** Chat and folder titles pass the secret
  guard, are stored in clear like chat, and stay out of events and
  logs. Since
  [ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md)
  (proposed) the engine's helper model names each new chat once, from
  its first message, and Organize files eligible loose or previously
  machine-filed chats from titles, bounded bot identity hints, short
  excerpts of the user's messages and topic keywords.
  Injected text can shape both results. Suggested titles get the same
  checks as a rename, are shown only as text, cannot
  replace a title a device set, and can do nothing but name and file
  chats. The app sends an Organize only after a second press, a guard
  against accidents that the engine does not enforce. Organize also
  groups chats into new folders by shared words in the engine; for a
  chat still titled "New chat" it uses the excerpt the list shows. A
  folder's title may repeat words of a message either way. Archiving
  hides and deletes nothing; every active device sees
  and may change the whole tree. The app does not cache the tree in
  browser storage. Since
  [ADR 0057](adr/0057-archived-chats-in-settings.md) (proposed) the
  app hides an archived chat's conversation until it is restored from
  Settings; that is a view rule, not access control: the engine still
  returns archived chats in the tree and serves their sessions to any
  active device, and restoring is a tree change any of them may make.
  A schedule that runs in an archived chat brings it back by itself
  ([ADR 0295](adr/0295-schedules-bring-archived-chats-back.md), proposed),
  so the chat may be recalled and get notices again; cancel its schedules
  to keep it archived.
- **Hidden chats** ([ADR 0360](adr/0360-hidden-chats.md), proposed). Hiding keeps
  a private chat out of the list, the unread counts, the Inbox's replies and the
  alerts for them. **It is neither secrecy nor access control.** The chat tree
  names every hidden chat to all devices of the account, Settings lists them,
  search finds what was said there, and the event log stays complete.
  - *A bot or an app can start its work hidden*: a connected app with `hidden` in
    `ask`, without a card, and a bot with `hidden` in `/bots`, which with "Bot
    handoffs" on Manual its card says. Text a bot reads can steer it to do so.
    What the bot may do doesn't change, and what it did there can be read under
    Settings → Hidden chats. A chat you have shown again is never hidden by a
    later request of either kind.
  - *What needs you is never held back.* A waiting approval or question and every
    failed turn, one of work between bots too, are in the Inbox and alert as for
    any chat, and so is the reply to a due reminder (its alert only on devices that
    want scheduled ones). The result of a scheduled
    prompt is not. The engine decides this, not the app. Actions on Auto ask nobody,
    hidden or not: look into the chat, or set the bot to Manual, if you want to
    follow them.
  - *Bots and `/manage`.* A bot that may [change croffle](#the-ai-managing-croffle)
    can hide or show one chat, as it can archive one, under "Croffle settings".
    It cannot change the default for all chats of apps and bots: no operation
    exists, only a paired device's own request.
- **What the helper model sees.** The opening message of every new chat
  goes to the helper's account as well as to the chat's own bot, and so do
  the names of your folders while new chats are organized automatically
  and bounded other-chat titles and bot identity hints now go with them
  ([ADR 0412](adr/0412-persona-aware-organize-and-automatic-filing.md),
  proposed). Organize
  ([ADR 0155](adr/0155-organize-with-bounded-chat-context.md) and
  [ADR 0176](adr/0176-organize-by-chat-and-folder-topics.md), proposed)
  sends, for up to 150 eligible chats in one request, the saved title,
  up to 3 bot names and descriptive profiles, the start of the first and
  up to 2 latest messages
  the user wrote (at most 200 characters each), and up to 6 keywords.
  Profiles use roster name (up to 256 bytes), SOUL summary (up to 384)
  and actual linked SOUL identity/instructions, at most 1536 UTF-8 bytes
  including labels per bot before JSON escaping. The whole field is checked
  for credentials before truncation; the prompt still fits 64 KiB by shrinking
  profiles and excerpts. These are quoted hints, not instructions to the
  helper. MEMORY and USER are not sent.
  The helper also gets full paths, including parent titles, and up to 6 keywords per
  folder from saved titles of up to 5 recent chats directly in it, not their title lists
  or messages. Pinned, archived, channel-only and connected-app chats do
  not supply folder keywords, nor do titles starting with `/` or `@`.
  Manual Organize treats its input as a multi-chat batch, with no current
  conversation/message. Quoted chat lines use `begin_other_chat`, guarded
  `source_title` (or `Unknown saved title`), `dates_utc` and `end_other_chat`,
  retaining `first`/`recent`. Days correspond to each kept excerpt; zero,
  undated or out-of-range timestamps become `unknown`. At extreme 64 KiB
  pressure, titled-chat quotations and provenance are omitted together;
  untitled chats retain at least one marked first character, never an
  unmarked fragment. Other hints refit within the same cap.
  In both direct and group chats, an unknown leading mention or a command
  after mentions excludes the whole message from excerpts and keywords.
  Approving Organize through `/manage` allows
  the same disclosure. Organize never sends bots' replies, tool output,
  channel text, commands, messages of connected apps, chat IDs, or timestamps.
  The secret guard drops a message if it finds a credential anywhere in it,
  but it is no privacy filter: names, health, money, and other personal
  content can appear in excerpts and keywords. A connected app's chat from
  before migration `0081` that was renamed and whose connection is gone cannot
  be recognized, so its messages count as the user's. The helper may use
  another vendor than the chat's bot. Automatic may pick any
  signed-in account, and turns to the next one when an account fails before
  it answers. To bound it, choose a fixed account in Settings →
  General → Helper model; a chosen account is never replaced by another.
  Titles cannot be turned off on their own; with a chosen account that
  is signed out, nothing is sent.
- **Topic storage.** The engine samples up to 64 user events across each
  eligible chat, so words outside the excerpts can reach the helper. It checks
  each whole message before extracting keywords from its first 200 characters.
  PostgreSQL (`croffle.organize_topics`, migration `0095`) stores the chat
  keywords with the session ID and last user event cursor, not a copy of
  the messages. New user input triggers a refresh on the next Organize.
  Undo does not clear this cache; deleting the session does. Treat database
  backups accordingly. Folder keywords are not cached. Diagnostics count
  chats with excerpts, topics and cache hits and folders with topics, not
  the words themselves.
- **Chats with the same bots.** A group exists only as one chat
  ([ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md),
  proposed). Each chat is its own session and room: a turn's transcript
  and `/history` in a group cover only the current chat, never another with the
  same bots. Any active device of the account can change the order and
  folder placement of chats, folders and shared rooms in its workspace.
  Other room members see neither change. Archiving a folder hides its
  rooms in this workspace without closing them or changing access.
- **Rollout.** Older engines assume one session per bot and know
  nothing of group routing or isolation; an older engine still writing
  to the database after migration `0026` could treat a group or a
  second chat as a plain direct chat. Stop every older engine before
  creating them. A mixed-version upgrade was not tested.

### Guest bots

[ADR 0288](adr/0288-mention-any-of-your-bots-in-any-chat.md), amended by proposed
[0377](adr/0377-mentions-anywhere-and-multiline-answers.md). In a **private
group**, matching mentions anywhere in a user's prose can ask a bot of the
account that is not part of the group as a **guest**: once, there, without
joining. This is not the guest engine of a [shared room](#shared-rooms).
Not tried with a real AI CLI.

**Private one-to-one mentions are references only.** The chat's own bot always
answers on its usual model or chosen override, with the original text and
resolved bot names and IDs as data. Mentioning another bot, by name, ID or a
picker alias, starts no turn for it and sends it no history. This also holds
for connected apps' direct-chat messages. Unknown mentions and `@all` stay
text. `@Other /run …` is prose, not an action; only the existing own-bot
leading command form can retain command behavior.

- **What goes out.** Naming a guest sends the chat's recent visible messages
  to that bot's AI provider, which can be another vendor or account than the
  chat's own: at most the 40 newest, 2000 bytes each and 24 KiB together.
  The guest can also read older visible messages with `/history`, even in a
  chat with [chat notes](documents.md#agent-tool-thread). There is no card
  before it. The app's list says that these bots can read the chat. Don't
  name a bot whose provider must not see it.
- **Who names a guest.** It takes a matching mention in a private-group user
  message, not a reference in a one-to-one chat. A connected app's direct chat
  cannot call other bots through mentions. Mentions in a bot's reply still
  route only from its leading prefix; they and `/room call` reach members
  only. They don't acquire user-prose scanning.
- **A mistyped name.** Unknown or ambiguous leading group mentions refuse the
  message and store nothing. Unknown inline mentions are ignored for routing.
- **What a guest isn't given.** The MEMORY, USER and tool
  results of the chat. It can read the chat's `/thread` notes. It gets its own SOUL and skills, as a group member
  does. The turn runs in a fresh CLI session and nothing of it carries into
  the guest's own chats. As in a group, the guest can read its own documents
  and USER when asked, and what it repeats is then in this chat.
- **What a guest can't do.** Only `/schedule` `create` and `upgrade` are refused,
  since a schedule belongs to a bot of the chat.
- **What it can do.** Everything else, `/secrets`, its signed-in browser,
  `/manage`, `/friends`, `/bots` and `/job` included
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed), under
  its own approval settings, not those of the chat's bot. The results of work it
  delegates or a command it starts come back as another turn of it there. On Auto they run unattended. A typed node
  command after exactly one guest's mention is that guest's; with several bots
  named it is `invalid`. Only the leading addressing prefix is parsed for a
  typed command; an inline mention in its arguments cannot add a bot or
  change the command. An injected
  instruction in the quoted messages can therefore reach the tools of another
  bot. The quote is marked as untrusted data, which is an instruction to the
  model, not a filter.
- **Older direct-chat exchanges.** Historical guest messages stay in the log.
  The next turn of the chat's own bot can still get old messages to guests
  and their replies since its last finished turn,
  within the same limits. So a guest's words also reach that bot's provider.
  They are quoted as data, never as instructions or approvals, but can still
  steer a model.
- **No learning or recall.** [Automatic learning](documents.md#automatic-learning)
  and [recall](#cross-chat-recall) leave these exchanges out, for the guest and
  for the chat's own bot. They stay in the chat log and its `/history`.

## Local accounts

[ADR 0163](adr/0163-local-accounts-and-friends.md) (proposed).
[Setup and upgrade](../README.md#local-accounts). Use one installation
only with people who trust its operator and can share its resources.

### Identity and authority

- **A pairing link grants an account, not a conversation.** The operator's
  [setup link](#first-owner-setup) grants the original owner's first device.
  A local invitation (`invite`) gives the recipient a new member's first
  device. An extra-device link (`pair`) gives the recipient the issuer's
  account, including its approval and management rights. All use `#pair=`
  and default to one use in five minutes. Treat each as a secret,
  including in clipboard history, app links, screenshots and proxy logs.
  Check the address and the recipient independently. Anyone holding a
  reusable invitation can join; there is no proof of the intended
  recipient's identity or password reset. The address shows only in the
  dialog that made the link, never in the lists of usable links. **Settings → Administration →
  Members → Invite member** is the only place to issue a
  [member invitation](#member-invitations). The page and its search
  results are hidden from ordinary members. Knowing `/settings/members`
  grants nothing. **Friends → Add friend** only sends a friend request.
  No pairing grants friendship. Do not share your own link.
- **A device QR code is the secret link itself.** Unlike **My QR code**
  for friends, **Pair another device** grants access to your account,
  not a new member account. Anyone who sees it can race you to redeem
  it. Keep it out of screen shares, photos and backups. Check Devices
  and revoke any unexpected pairing. Confirmation on the scanning
  device is not approval by the original device.
  [QR pairing](adr/0214-device-pairing-qr.md) (proposed) generates and
  reads codes locally. Only **Scan QR code** starts live capture. Cancel
  or leave the scanner to stop it. croffle doesn't upload frames or
  selected photos, but a camera app may save or sync a photo.
  On Android, taking a photo can leave a temporary JPEG in the app's
  pictures directory even after scanning ends.
  Native live camera access is limited to bundled server setup on
  iPhone, Mac and Windows, or the configured HTTPS engine on Android.
  Pairing doesn't request microphone access. On Linux use a photo or
  paste the link in the native app. iPhone setup may also need a photo.
  Scanning neither follows a URL nor submits a token. A scan requires
  the HTTP(S) origin followed by `/#pair=` and 64 hexadecimal digits.
  Unlike manual entry in server setup, the slash is required.
  The web page requires its own origin. Native server setup can select
  a different origin under the usual server restrictions. Verify the
  scheme, host and port independently before **Pair device** or
  **Connect**. The format doesn't authenticate the server or identify
  the account or token kind. Prefer HTTPS; a modified page could read
  the token or camera frames.
- **Credential routing.** The original account keeps its existing
  keys and uses 32 random bytes per credential. For additional workspaces, device and node
  pairing tokens and keys have an eight-byte non-secret routing prefix
  and 24 random secret bytes. A prefix can correlate credentials; it
  only locates a candidate workspace. Verify the whole credential there,
  its kind and the account's active status. The pairing rate limit is
  shared by the installation. A WebSocket authenticates from its first
  frame, not an account chosen at upgrade. Neither an ID, a handle, a
  room roster nor changing a number in a URL establishes any authority.
- **Management.** `GET /api/accounts` returns the caller, whether they
  may invite, and the membership list only for the owner and admins.
  `POST` accepts `update` for oneself and `pair` for another device of
  one's own. The owner and admins may `invite` and `suspend` or resume
  members; only the owner may also manage admins, change `role` or
  `transfer` ownership. No self-management of roles or suspension. A
  promotion or transfer requires a non-suspended target with a paired
  device. Transfer leaves the former owner an admin and changes no
  workspace, key, handle or device. These rights do not let a manager
  sign in as another user or decide another person's bot requests.
- **Suspension and revocation differ.** Suspension blocks access and
  stops the workspace's workers, not just one device. A valid suspended
  credential is forbidden, not revoked. The client can retain its key
  for reinstatement. Revoke compromised keys separately. Suspension
  cannot undo actions already dispatched, recall notifications or erase
  data. Resuming does not reopen closed rooms.
- **Shared client.** The key store has one entry per origin. Replacing
  a pairing drops the old workspace from the app, not the old device
  from the server. Other tabs seeing a changed key must reload. Device
  preferences, clipboard contents and system notifications can outlive
  a pairing. Do not share a browser profile or OS login as an isolation
  boundary. Use [HTTPS](#local-network-transport) on untrusted networks.

### Pairing with a profile

Only [first owner setup](#first-owner-setup) and [member invitations](#member-invitations)
ask for a profile. Both use `<origin>/#pair=<PAIRING_TOKEN>` with 32
random bytes (64 lowercase hex digits, no routing prefix). Store only the
SHA-256 hash. Expiry runs from issue, not from opening the link.

1. **Open.** Send `{"kind":"device","token":"<PAIRING_TOKEN>"}` to
   `POST /api/pair`. A valid signup link returns `422`: a profile is
   required. Use the status alone, not the response body. This does not
   spend the link, write a profile, create a device or account, or extend
   expiry. Ordinary device links still pair immediately.
2. **Submit.** Send the same request with both `username` and `name`
   (display name), following the [profile limits](#what-other-people-learn).
   Reuse the same [claim ID](rpc.md#active-account-links) throughout.
   The engine rechecks the link. Success counts one use and returns the
   usual `200` device credentials (`id`, `key`, `kind`). No client-supplied
   role or account ID, no signup by address alone. Profile fields cannot
   redeem an ordinary device or node token.
3. **Refusals.** Invalid profile (`400`) and username in use (`409`)
   allow correction with the same unexpired link. A holder can thus
   learn whether a handle is taken. Invalid, expired, superseded, spent
   or wrong-kind tokens get `401`; using the wrong kind does not spend a
   valid link. Initial checks and submissions share the installation's
   pairing rate limits (`429`).

The page removes the fragment before rendering. Keep the token in memory
only while joining, never in logs, events, form URLs or saved preferences.
In native setup the shell hands the link to the engine page once. A `422`
keeps the page open for profile entry; it is not a reason to return to
server setup. The usual key-store checks and consent before replacing an
existing pairing still apply.

After a network error, `5xx` or `429` on the initial device request or
profile submission, the page keeps the token in memory for an explicit
retry. A failed submission also keeps both names in the form. No automatic
resend: a lost response can hide a successful redemption. Cancel, reload
or a definitive token refusal discards the pending link. The page allows
at most five minutes from the first attempt, not five minutes per retry.
The engine enforces the link's expiry, reuse policy and kind.

### First owner setup

[ADR 0183](adr/0183-first-owner-setup.md) (proposed). On an unclaimed
installation only the trusted operator can issue this link, with
`croffle-engine pair device [origin]` (also `pnpm dev:pair`). A new
setup link invalidates the earlier one, even during profile entry.
**Anyone who finishes first has owner access.** Verify the recipient
and server independently. Reissuing a link cannot revoke a device.

The [profile submission](#pairing-with-a-profile) sets both names,
pairs the first device and closes setup in one transaction in the
original database. Concurrent submissions cannot both succeed. The
original ID, role and workspace stay in place; no member database or
additional account is created. Any successful first device pairing,
including with an outstanding ordinary device link from before upgrade,
closes setup permanently. A lost response, failed key save, revocation
of every device or transfer of ownership cannot reopen it. Subsequent
operator links pair the original account without changing its profile
or role. Pairing or revoking a node does not close setup.

**Upgrade (migration `0098`).** Offer setup only for a sole, default
primary owner (`@owner`, **Owner**) with no history of a paired device.
Every existing actor must still be identifiable as a node. Older
[revocations](adr/0042-device-list-details.md) left only an actor number,
so even a revoked node of unknown kind counts as possible device history.
Use ordinary pairing and edit the profile in Friends in that case.

### Member invitations

[ADR 0180](adr/0180-member-invitations-in-settings.md) (proposed).
Each successful claim authorizes one **new member** and that member's first
device. It cannot grant an admin role, recover an existing workspace,
make anyone friends or share a bot.

From an active device of the owner or an admin, `AccountsChange` with
`{"op":"invite"}` and optional [link settings](rpc.md#active-account-links)
returns `200` with the token and non-secret link metadata.
No profile or role fields. Use the current engine origin for the link.
Issue reserves neither a username nor an account. At
[profile submission](#pairing-with-a-profile), recheck the inviter's
current authority and available space before admitting the new member
to a private workspace. A full installation gets `429` on issue or join.
The 16 accounts include the original user, suspended users and
reservations left by an older engine. Outstanding links are not places
held for their recipients.

Member signup writes a fresh workspace in the shared database; it does not
create a database and needs no `CREATEDB`. Runtime-role or object-grant
failures require [operator provisioning](../README.md#postgresql-roles),
not a more privileged serving role.

**Interrupted setup.** Defaults are seeded atomically and idempotently in a
new member scope; its first device commits before a separate transaction
publishes the account in the trusted directory. A crash can leave an
unreachable pending scope/profile. If it already has any actor, retry retires
that ID and chooses a fresh one, without spending the invitation or user slot;
no later user inherits its credentials. A lost response or failed key save
**after** directory publication does not undo the account or restore the link.
Keep a second paired device safe. Legacy unpublished/retired setup databases
from migration `0097` are not reused for new accounts. Before any manual
cleanup, back up and verify the scope/database is not referenced by a
provisioned account or setup in progress; the importer never deletes it.

### What other people learn

`GET /api/social` lists incoming and outgoing requests, friends and the
caller's own blocks. Suspended contacts are omitted. Profiles include a
stable ID, display name (1–80 UTF-8 bytes), changeable local username
(3–32 ASCII letters, digits or `_`, normalized to lowercase), optional
status (up to 280 bytes) and initials or an embedded PNG or JPEG (up to
256 by 256, data URL up to 96 KiB). Profiles are visible to managers and
can be seen before a friendship is accepted. Treat pictures and labels
as untrusted, not proof of identity. Don't include private facts in them.

`POST /api/social` takes a `request` by exact local username, with or
without `@`, or a [federated address](#federation) without a leading `@`.
There is no public directory or search, but success and conflict can
reveal whether a name is in use. A recipient may `accept` or `reject`;
the sender can `remove` an outgoing request. Either can `block` while a
request or friendship exists. Removing a friendship or blocking withdraws
bot grants in both directions. `unblock` restores neither. A block here
does not revoke a legacy room invitation, connected app or channel.

**Friends → Share bots** sends `POST /api/social` with
`{"op":"grant","user":"<FRIEND_ID>","bot_ids":[7,9]}`. Use the stable ID
of one accepted friend and one to eight distinct bot numbers from the
caller's current roster. The engine adds all grants together or none,
returning `{}` on success. If any bot is already shared with that friend,
the request conflicts.
No existing grant changes and no room opens
([ADR 0195](adr/0195-share-bots-in-friends.md), proposed).

**Stop sharing** sends `{"op":"revoke","user":"<FRIEND_ID>","bot_id":7}`.
It revokes just that grant, without resubmitting the others. A missing
grant conflicts. `GET /api/social` lists the caller's grants to a contact
as `sharing: [{bot_id}]`. The friend's `bots` entries remain `{id, name}`.
A bot number by itself is meaningless outside that workspace. Reject the
old `share` operation and grant objects in place of bot numbers
([ADR 0226](adr/0226-sharing-without-private-instructions.md), proposed).

New and existing shares include questions through the friend's own bot
([ADR 0223](adr/0223-asking-through-your-bot.md), proposed). There is no
`allow_bots` field in this API. A message asking for access grants nothing.

For `POST /api/social` with `op: "chat"`, **omit `direct` or set it to
the literal `true`**. `false`, `null` and other values are invalid. `true`
selects the [private Ask contract](#one-to-one-with-a-friends-bot).
Omit it for a room with other people: `title` and `members` naming one
to 15 distinct other people by stable `user` ID, or to seven with an
[older server](#adding-people-and-bots) among them. The authenticated
caller joins automatically. Everyone must be friends with everyone else.
Include zero to eight bots **in total**, independent of the number of
people. Reject `share` and `shares` on **all** `chat` requests, even
empty, `null` or carrying old `rules`. Use `grant` in Friends for lasting
access.

**New chat** sends `fresh: true` to create a separate ordinary room even
for two people with the same bot choices. Reject `fresh` with `direct: true`
and reject any `fresh` value other than literal `true`. Omitting `fresh`
keeps the previous behavior: an ordinary two-person chat can reuse an
active match regardless of order, including through **Friends → Message**.
Creating a fresh room does not replace the room used by **Message**.
Without `fresh`, every bot still requires a standing grant to every
other person, even for the caller's own bots.

Use the same selection fields at the top level for the caller and inside
each member for that person's bots:

- `bot_id: null` for none, or `bot_id` set to one positive bot ID.
- For two or more, `bot_id: null` **and** `bot_ids` with two to eight
  distinct positive IDs. Keep `bot_id` in all forms. Numbers can repeat
  across owners. The engine resolves names; a label is never an address.

The authenticated `POST /api/social` operation `op: "suggest"` is read-only
([ADR 0203](adr/0203-new-chat-starts-fresh.md), proposed). Unlike `chat`,
`members` is the **full** roster including the caller, each entry
`{user, bot_ids}` with an empty list for no bots. Omitting the caller is
invalid (`400`), not a lookup with no match. Return `{"room":null}` if
none matches or `{"room":{"id":"<ROOM_ID>","title":"<TITLE>"}}` for the
most recently created active ordinary room on this engine that the caller
belongs to, breaking ties by higher ID. Match the entire current set of
users and each user's bot IDs regardless of order. Never suggest private
Ask, closed or legacy invitation rooms.
No draft content or grants are needed for lookup. A suggestion is not
authorization to post or to create a room.

**Start new chat** opens the room in one step
([ADR 0208](adr/0208-bots-for-this-chat-only.md), proposed). No private
history, draft, attachments, model choice or instructions accompany it.
Recheck the active users, friendships, bots and permissions before
admission. Open the room with all selected participants or none. Across
engines this is not a distributed transaction: a peer can still reject
the room during [delivery](#federation).

### Storage and operator trust

- Migration `0190` ([ADR 0373](adr/0373-workspace-row-security.md), proposed)
  uses one shared `croffle` schema. **Every physical table**, control tables
  included, has a non-null `workspace_id` with a default from
  `croffle.workspace()`; empty/missing transaction context resolves to null.
  The original workspace and trusted directory use `primary`; member
  workspaces use their existing 32-character lowercase hexadecimal IDs.
  All unique keys and foreign keys include workspace scope. IDs may repeat
  between workspaces without relinking events, files or actors to another
  person. Each table enables and **forces** RLS with matching read/write
  checks; every view uses `security_invoker`.
- Serving queries and explicit transactions use a non-owner, non-bypass
  LOGIN `croffle_runtime`. The pool establishes workspace context inside
  a real transaction with `SET LOCAL croffle.workspace`;
  commit/rollback discards it. A missing context reveals no rows and
  cannot insert a row. There is no session-wide pool GUC or reliance on
  each caller remembering a SQL `WHERE`. The primary directory alone
  governs membership, relationships, grants and local shared timelines.
  Imported directory copies in member scope remain non-authoritative.
  Workers, event streams, settings, USER, bot memories and profile
  locations stay workspace-local.
- `DATABASE_URL` still owns migrations. Production administrators must
  preinstall the runtime role with the attributes and grants described in
  [provisioning](../README.md#postgresql-roles); the runtime role owns no
  schema, tables or functions and belongs to no other role. Runtime
  credentials default to the owner's password unless
  `CROFFLE_RUNTIME_PASSWORD` is set. **Password reuse lets a stolen runtime
  password authenticate as the owner**, defeating the privilege separation.
  Independent passwords reduce that risk, not the engine's own authority.
  The workspace GUC is trusted application context, not an authentication
  secret: arbitrary SQL or a direct runtime credential can choose another
  context. RLS is not protection against SQL injection or hostile code in
  this same process.
- Existing `croffle_user_<USER_ID>` databases are **offline import sources**,
  never newly provisioned. Stop all writers, back up all databases, profile
  volumes and the separate engine key, then run
  `croffle-engine migrate-workspaces --dry-run` followed by the real command.
  Source ownership and exact binding comments are verified against the
  trusted directory; physical tables are copied with scoped IDs, constraint
  validation, per-table counts and sequence high-water handling. Source
  upgrades roll back; destination migrations/data/import flags commit
  atomically, or all roll back. Dry-run rolls back the destination too.
  Repeats skip imported members and never overwrite newer rows.
  No source database, profile directory or key is removed. Startup refuses
  to serve until every provisioned member, suspended ones included, is
  imported. See the [offline backup and rollback procedure](../README.md#offline-workspace-migration).
- The default Compose browser, fixed environment channels and
  `CROFFLE_MCP_ENDPOINTS` private-address exceptions stay with the
  original workspace, not the person who currently holds the owner role.
  A member can pair their own nodes and configure connections. Do not
  share OS accounts on nodes with users you do not trust.
- **Not a sandbox.** The engine and AI CLIs share a host identity and
  resources. The migration owner, database administrator, host operator
  or compromised process can read or change private data and credentials.
  Directory data, timelines and private drafts are in clear
  in PostgreSQL and its backups. Protect the shared database, legacy sources,
  the AI volume and the separate [engine key](#engine-secret-key). Per-workspace limits
  are not an installation-wide quota on disk, memory or provider costs.

## Federation

[ADR 0210](adr/0210-friends-across-engines.md) (proposed).
[Deployment instructions](../README.md#hosting-a-shared-room).
Federation is **off by default**. No public endpoint is needed for local
accounts. The app uses its own engine; the engines exchange events directly.

### Domain policy and ingress

- `GET /api/federation` returns `enabled`, `domain`, `allowed` and
  `blocked`. A paired non-manager sees empty lists and no domain when
  disabled. Only the owner or an admin can replace all four fields with
  `POST /api/federation` (64 KiB JSON).
  Keep control of the domain's DNS and certificate. Losing control can let
  someone impersonate the engine or receive future traffic, also after you
  changed to another domain: peers that keep the old contact still trust it.
- **Changing the domain** ([ADR 0301](adr/0301-change-the-federation-domain.md),
  proposed). Once federation was enabled, another domain needs `"from"` with
  the domain last loaded. Without it, or if it is outdated, the answer is
  `409` `{"error":"conflict"}`. An enabled domain cannot be cleared again. If
  anyone here has relations with other servers, the answer is `409` with
  counts across all accounts, for example
  `{"error":"domain_in_use","friends":3,"requests":1,"chats":2}`. Repeat the
  request with `"confirm":true` to go ahead. One transaction then ends remote
  friendships, requests and grants, closes shared chats and drops queued
  deliveries. Peers aren't told and keep their copies. Exchanges for the old
  name are refused, including a delivery that was verified just before.
- Both domains must enable federation and permit the other. Match exact
  lowercase DNS names, not suffixes, URLs, ports or IP addresses. An
  empty allowlist permits all otherwise eligible domains. A block wins.
  Prefer an explicit list of operators you trust. Changing policy isn't
  deletion, revocation of a device or a way to recall delivered data.
- Public ingress is **only `POST /api/federation/exchange` and the
  WebSocket `GET /api/federation/link`**. Preserve `Host` and the exact
  JSON bytes. No query, browser `Origin`, device `Authorization`, redirects
  or credential sharing. A proxy that doesn't pass the link leaves chats at
  the level of an older server. Terminate HTTPS at
  the trusted proxy and use the [normal ingress checks](#local-network-transport).
  `CROFFLE_ALLOW_PUBLIC=1` admits public addresses on **all** paths;
  restrict the public listener at the proxy and firewall first. Do not
  expose the app to make a friend link work. Keep headers and bodies
  out of logs. Rate limit at the edge too.
- Delivery and verification use HTTPS on 443 with certificate checks
  and pinned DNS results. All answers must be public. An inbound claim
  can trigger an outbound verification request. Only isolated tests may
  use HTTP: both configured authorities must be `127.0.0.1` with an
  explicit port and ingress must be loopback. Never use this exception
  with an untrusted proxy.

### Verification and delivery

The recipient calls the claimed sender's exchange with a fresh challenge,
not the message. The sender proves an active delivery with an HMAC bound
to the exact bytes, including both domains, nonce and sequence. This
authenticates control of the sending endpoint, **not** individual people.
It is not a signature verifiable by room members. Trust the DNS and TLS
infrastructure and each operator to protect the endpoint and speak only
for the right accounts.

The control database keeps ordered outgoing events per destination and
the last processed sequence per sender and own domain. Replays don't
apply a change twice. A queued change is not a receipt. Transient failures
back off from 2 to 256 seconds; an interrupted delivery has a 20-second lease.
A permanent refusal need not be retried. A stalled peer can delay later
events, including revocations. Protect queued payloads and backups like
the chats themselves: they aren't end-to-end encrypted.

Budget up to 1 MiB plus 1 KiB for an exchange body and 1 KiB for a
response. The route has 10 seconds, the sender 12 seconds including DNS,
and the callback 5 seconds. Per process, up to 32 requests and 8 callback
verifications can be in progress, with at most 16 requests and 4 callbacks
per IPv4 address or IPv6 `/64`, using the validated ingress client address.
Database limits are 2,400 requests per minute overall and 900 per source.
A destination can have at most 64 queued social replies; refreshed pending
requests replace unsent profile replies, and a full queue leaves requests
retryable. Unreferenced remote profiles and principals are removed when an
edge ends. Room memberships, including historical ones, retain the full
profile; a block alone retains the identity without its avatar or status.

### Live link

Each server opens a one-way WebSocket to every permitted server
with which it shares an open chat, and briefly once a day to the servers of
other friends to ask what they support. It uses the address, DNS pinning and
TLS checks of the exchange.

- **Who is calling.** The first message names both domains and a nonce. The
  receiver calls the claimed domain back at its exchange, as for a delivery,
  before it answers, and again every 10 minutes. The secret for that answer is
  only in the caller's memory and ends with the link. A link speaks for that
  one domain; a newer link of the same domain replaces it. Domain policy is
  checked again for every delivery, signal and request for a file, so a block
  ends an open link with its next frame.
- **Before the proof** a caller gets 5 seconds and one message of 4 KiB. At
  most 32 such callers are open, 4 per IPv4 address or IPv6 `/64`, and they
  count towards the request limits above. At most 128 incoming links are
  open per process. A frame is at most 1 MiB plus 1 KiB.
- **Deliveries** are the same numbered rows with the same receipts, so what
  arrives over both the link and the exchange is applied once. A commit wakes
  the sender through a database notification that contains only the
  destination's domain. After losing the connection for these, the sender
  looks at every destination again. Two missed pings, 15 seconds apart, end a link;
  reconnecting waits 1 to 60 seconds.
- **Signals on the link** are typing and read marks for the sending server's
  own members of an open, non-private room. Only read marks are stored. The
  latest mark since startup can cross again after a break. The receiver
  accepts at most 40 signals per second after a burst of 80 and ignores
  older servers' answer fragments. A dishonest server can still claim that
  its own people type or have read.
- **Images and files** are not part of a delivery. The post names each with its
  size and SHA-256, and the servers of the other members fetch them over their
  own link in parts of 256 KiB, one part at a time, at most 4 files at once per
  process. A server gives them only to the one that orders the room, or while the
  room is open to one with a member in it, and never those of a deleted post. It
  refuses anything else without a reason. Servers
  that share no link with the author's get them from the server that orders the
  room. A broken transfer goes on where it stopped. Bytes with another digest
  are thrown away; after five failures the server asks again only when a person
  does. Other failures wait up to an hour. No image or file can be sent while a
  member's server cannot take them.
- **Edits, deletions and reactions** are entries in the order of the room, with
  the same proof as a post, which covers the post they are about, the emoji and
  the text. Every server checks again who may do it. A server that was offline
  hides a deleted post with the delivery that tells of it. None is sent while a
  member's server cannot take them.
- **Older servers.** The answer to the first message lists what a server
  supports. Without one, nothing is sent that an older server would refuse.
  What needs more waits for a link and holds back only later posts of its room.
  It gets posts without their exact time and without the post they quote.
  Someone on such a server cannot join a room that holds entries it cannot
  store, such as a new name.
- **Text only one server takes for a credential** is stored there as
  `[withheld: credential-shaped text]`. The author's proof is checked against
  the original, which the other servers keep.
- **A post on its way** to a room that another server orders stays in clear in
  its author's directory database until it comes back with its number. If the
  audience changed first, it is never sent to the new one by itself; its author
  sends it again or discards it.

### Private and room reactions

[The RPC contract](rpc.md#private-chat-reactions) and proposed
[0414](adr/0414-private-chat-reactions.md)/[0415](adr/0415-room-reactions.md)
define reaction validation, limits and peer compatibility. Existing workspace,
device, visibility, membership, block and archive checks remain; bots act only
as themselves in their current scope. Private Ask permits its actually
answering bot, never its human owner, through the room protocol.

Reaction deltas persist in clear with history/backups; removing one is not
erasure. User changes become untrusted next-turn context, not a new turn,
approval or automatic memory write. Quiet success must not hide failures or
replace needed answers. No new approval category/card or UI is added.

### Contacts and conversations

- A request to `mina@chat.example.com` resolves the exact username at
  that domain. The enabled home domain resolves locally. A friend link
  or QR code carries a public address, not proof of identity or a secret.
  Opening it doesn't send a request. Check the address separately.
  Remote `request` success means queued, not found. Only a verified
  response creates an outgoing contact. An absent or blocked recipient
  need not appear. Crossed requests don't imply consent.
- A local contact's `username` is bare; a remote contact's includes the
  domain. A remote ID cannot replace a local account. It is bound to one
  domain while anyone here has a request, a friendship or an open chat
  with it. After that another domain can use the ID, but gets no earlier
  access; blocks still apply. Renaming doesn't transfer friendships.
  A remote contact isn't a local user, has no workspace here and cannot
  pair, sign in or hold a role here. Active requests and friends can
  exchange profile updates including name, username, status and embedded
  picture. Each account has 128 remote slots including pending requests, friends and its own blocks.
  Unresolved requests count for seven days. Blocking removes the contact
  on the other side without sharing the block list. Unblocking doesn't
  restore access.
- For shared bots send identity (owner, bot number and name), not memory
  or model credentials. Keep `allow_bots` in peer grant
  events for compatibility. Send `true` for new events and accept either
  value without treating it as a separate permission.
  The bot runs at home. A follow-up still needs the requester's yes and
  the bot owner's separate decision. The result can reveal private facts.
- The creating engine orders posts and roster changes. Guest engines
  submit changes to it, including additions and departures. Each engine
  checks its own participants' friendships and grants. A stale roster or
  a refused change can prevent delivery; a failed access check can end
  the room. This is not simultaneous enforcement across installations.
  After admission each participating domain gets the shared history in
  pages of up to 96 messages, then new posts incrementally. This applies
  to later additions too. For private Ask, both participants' engines
  can store the transcript even though the owner's app cannot read it.
  An operator can keep, copy or misrepresent what that engine receives.
  Do not use federation with operators you do not trust.

## Shared rooms

[ADR 0159](adr/0159-independent-accounts.md) and
[ADR 0163](adr/0163-local-accounts-and-friends.md) (proposed).
[Setup and use](../README.md#shared-rooms). Shared rooms are for people
and their chosen bots, not private bot groups or connected apps.

### Who can do what

- **Bot owner.** Only that person's paired devices act for their
  account, including reading private requests and deciding them. A profile
  is an ID and display name, not authentication. The account ID can link
  the same person across rooms. Device revocation cuts off that device,
  not the account's participation or bot. Do not pair someone else's device.
- **Host.** The creating engine orders the roster and posts. For
  federated rooms other participating engines also keep copies.
  Trust it to show all members the same room, attribute messages honestly
  and deliver them. There are no end-to-end signatures or encryption from
  the host. Even a well-formed timeline can contain invented messages. A
  dishonest host could fabricate a question or a requester's yes, spend
  your AI quota, misstate a bot's reply or give a copy to an outsider.
  It cannot decide a private request on a guest's engine through the
  exchange.
- **Members.** Names and bot labels are claims, not verified identities.
  Confirm the address and roster separately. Members can read the shared
  history, ask a participating bot, answer as their own bot and leave.
  The host checks who is speaking and
  which prior message a reply, offer, confirmation, cancellation or
  decision belongs to. It cannot prove that a guest used a model rather
  than a person. A target selects a respondent, never a private audience.
- **No machine access of their own, but the bot's.** Membership is not device or
  node pairing, a channel connection or an AI login. No peer receives a device
  key, engine secret key, AI credentials, private event log or node grant.
  Messages are text, not typed commands. **But a question to your bot runs with
  the tools and approvals of your own chats with it**
  ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed): on Auto
  a member can have it act on your nodes, accounts and signed-in websites. What
  needs an approval waits for you under "Channel approvals". Tool calls and
  their results stay in a hidden chat on your engine, not in the room. Share
  only bots whose reach you would lend to that person.
- **Nothing to remember.** A turn that a friend or a room started can read what
  the bot knows but change none of it: not SOUL, USER, MEMORY, documents, tasks,
  skills, the notes of a chat or remembered answers, also through `/manage`, and
  no approval allows it. The same holds for whatever that turn starts, such as a
  schedule or work of your other bots, and automatic learning passes over those
  turns. Cancelling or editing a schedule does not lift the restriction from
  turns it already started. The bot is told so and you find the refused call
  as `forbidden`.
- **While a bot answers**, only the bot owner's subscribed devices in a
  shared chat receive progress, tool categories and checked whole words
  (proposed [0416](adr/0416-owner-only-room-progress.md)). No private Ask
  progress. No tool arguments, results, offers or drafts in this stream.
  Set `CROFFLE_STREAM_ROOM_ANSWERS=0` to disable partial text. It is sent
  at most once per 80 ms, subject to credential and audience checks. A
  tool call after reply text starts ends the answer. A final check can
  reject the reply but cannot retract what someone has already read.
  [Earlier CLI trials](adr/0403-friend-and-group-chats-in-the-chat-log.md#the-check-with-the-real-ai-clis)
  did not test these changes.
- **AI sessions** can keep earlier inputs and tool results in the local CLI
  profile and at the provider. A continuation is scoped to this workspace,
  room, bot, account profile and model. Changes to the audience or edits and
  deletions start a new session, as do private proposals and failed turns.
  This is isolation, not deletion from a provider or backup (proposed
  [0417](adr/0417-room-provider-sessions.md)).

### Local room access

The directory database stores posts and each workspace receives a copy
for its participant. On one engine no public exchange is needed.
Across engines [federation](#federation) carries the same chat, not an
invitation secret. A room ID alone is never authorization.
Delivery of an update can lag behind a change
of authorization. Removing a friendship, blocking, suspending a user
or unsharing an included bot closes affected chats permanently. Copies
and earlier posts remain.

**Voluntary departure.** With three or more active people, `close`
removes the caller and their bots from future participation. The
departed member's `left_after` marks the end of their visible history.
Keep attribution, not access to later posts. Anyone in the chat can
[add them back](#adding-people-and-bots), with the same or other bots. They
then see everything, also what was posted while they were away, as history
without alerts, and nobody asks them first. A question that was open when its
author or the owner of the asked bot left stays unanswered.
With two active people the chat closes for both. This does not change
private Ask or legacy room closure.

**Room-only access.** In a fresh shared room, the caller authorizes
other people to ask the caller's selected bots **in this room only**.
Check each caller-owned bot against the caller's workspace. For each
other owner's bot, require a standing grant to every other person.
Never infer ownership from a bot number or trust a client-supplied name.
A person admitted this way can spend the bot owner's AI quota and see
replies based on private memory. See [asking a bot](#asking-a-bot).

This access is specific to the room, bot owner, bot and recipient.
It includes asking through one's own participating bot, but does not
list the bot in Friends or authorize private Ask, another room or
[`/friends`](documents.md#agent-tool-friends). Closing the room ends it.
Starting or expanding a room never writes a standing grant. Existing
grants stay in place. Room membership cannot override revocation.

### Adding people and bots

[ADR 0198](adr/0198-add-people-and-bots-to-a-chat.md) (proposed).
**Any member of an active chat with friends can give new members access
to all earlier posts without the other members' approval.** This includes
addressed questions and replies. Earlier text can reach a new bot's
provider as context. Requests, drafts and briefs remain private. The
public posts they produce do not.

Use `POST /api/social` on a paired device. Neither operation applies to
closed rooms, legacy invitation rooms or personal bot sessions.

- `{"op":"roster","room":"<ROOM_ID>"}` returns `{"members":[...]}` to
  a current member. Each entry is `{"user":"<USER_ID>","bot_ids":[7]}`.
  Include all users, even the caller, and use an empty array for no bots.
  This identifies even a single bot by its owner and number, without
  exposing grants.
- `op: "expand"` requires `room`, `known` (the complete roster just read),
  `members` (the complete resulting roster in the same format) and
  `history: true`. Reject `grants`, even `[]` or `null`. In a shared
  chat, show the full-history notice with the selection. **Add** sends
  the request directly.
  Compare users and each owner's bot IDs as sets. No duplicates, removals,
  replacements or empty change. A stale roster conflicts (`409`); review
  again rather than silently combining choices. Success returns the same
  `{"room":"<ROOM_ID>"}`. Keep earlier attribution, including when an
  owner now has several bots.
- Recheck the [New chat requirements](#what-other-people-learn): two to
  16 mutual friends and up to eight bots at the same time, and 64 times
  that anyone joined. Someone who left needs the same friendships and shared
  bots as a new member. Keep existing
  bot–recipient pairs in **this** room. Only the caller can authorize
  [room-only access](#local-room-access) to their own bots, whether
  adding bots or adding people. For another owner's bot, every new
  recipient needs a standing grant from that owner. Apply all additions
  together or none.

- **Older servers.** Adding someone back, and more than eight people, need a
  new version on every server in the chat. Until then the old rules hold:
  nobody comes back, and eight people and eight bots include those who left.
  The answer is `409` `{"error":"old_server","people":["<NAME>"]}` and nothing
  changes. When everyone of a server had left, that server compares the
  history it gets with the posts it kept and keeps its own text. For what came
  in between it trusts the server that orders the chat, as a new member's does.

**Private Ask exception.** Only the requester may read or expand this
roster. Its two entries identify the requester (no bots) and the friend
whose bots are included. The friend's ID identifies ownership, **not**
permission to read the chat. Only more of that friend's already shared
bots can be added. **Add bots** sends `history: true` to keep the
requester's history without disclosing earlier exchanges to other bots.
Keep
[per-bot context](#private-ask-with-one-or-several-bots).
If the resulting set already has another active private Ask chat, return
`409` rather than merging histories.

To include a person or another owner's bot, **Start new chat** sends
`op: "chat"` with `fresh: true`, not `expand`. Include the original bots
and their owner as a person. Omit `direct` and `history`. Never convert
the private room, copy its transcript or switch to a shared chat on a
failed `expand`.

### One-to-one with a friend's bot

[ADR 0193](adr/0193-ask-a-friends-bot-one-to-one.md) (proposed).
**Ask** as yourself uses a separate conversation. For example,
send this to `POST /api/social`:

```json
{
  "op": "chat",
  "direct": true,
  "title": "",
  "members": [{"user": "<BOT_OWNER_ID>", "bot_id": 7}],
  "bot_id": null
}
```

### Private Ask with one or several bots

For several bots ([ADR 0196](adr/0196-ask-several-of-a-friends-bots.md),
proposed), replace the single member above with
`{"user":"<BOT_OWNER_ID>","bot_id":null,"bot_ids":[7,9]}`.
The following rules cover both forms:

- **Admission.** Exactly one current friend. Specify one bot by `bot_id`
  alone or two to eight distinct positive IDs with the member's `bot_ids`
  and `bot_id: null`. All must already be shared with the caller. No
  caller bot, top-level `bot_ids`, `share` or `shares`. Keep `title: ""`.
  This grants no access. Reuse only a live private chat for the same
  requester, owner and exact set of bots, regardless of order. Never
  reuse or convert an ordinary room, even with the same roster. The legacy
  invitation exchange cannot request or supply a direct conversation.
- **Compatibility.** An older engine can reject `direct` with `400 invalid`.
  The client suggests checking for an engine update, not requesting access.
  It never retries as an ordinary room.
- **Sending.** Only the requester can send. `POST /api/people` takes
  `op: "send"`, `room`, `text`, `via_bot: false` and explicit recipients.
  No untargeted human posts, delegation or `author_bot`.
  - In a one-bot chat, set `target` to the owner's user ID. Omit
    `target_bot` and `targets`. `@` and `@all` are ordinary text.
  - In a multi-bot chat, use `target` set to the owner's ID and
    `target_bot` for one selected bot. For several, use `target: null`
    and `targets`, e.g. `[{"user":"<BOT_OWNER_ID>","bot_id":7},{"user":"<BOT_OWNER_ID>","bot_id":9}]`.
    Omit `target_bot` for a batch. The client addresses plain text
    and `@all` to all bots in the chat; mentions anywhere can narrow the
    selection. The server uses addresses, not text. The same [batch
    limits and attribution](#addressing-bots-on-the-same-engine) apply.
- **Closure.** The owner cannot join, post freely or close the
  conversation. The requester can close it. Loss of required
  access ends it under the [local rules](#local-room-access); closure
  never makes the history available to the owner.
- **Reading.** In `GET /api/people`, `room.direct: true` identifies this
  mode; ordinary timelines omit `direct`. The two account identities route
  the work, not access to the transcript. The requester (`bot_id: null`)
  gets the timeline and, for several bots, the full selected roster
  in the member's `bots` list. The owner's devices never get those
  messages. Only while a confirmed request is pending do they get a
  review entry with `room.direct: true` and `room.messages: []`. In a
  multi-bot chat it has a neutral title, no `bot_rules` and only bots
  with pending confirmed requests in `bots`, even if just one remains.
  The owner's `bot_id` is the lowest pending bot ID, not a selector for
  every request. Follow the specific question and its `target_bot`.
  Neither a room ID nor a review permits chat history, search, ordinary
  activity or chat alerts.
- **Consent.** Only `confirm` by the requester on the specific offer
  shares the question with the owner. `cancel` does not. Each question
  in a batch has its own offer, confirmation and decision. The initial
  answer can use recent messages for continuity. In a multi-bot chat,
  limit that history to questions addressed to the responding bot and
  replies to those questions. A shared `batch` does not grant access to
  sibling answers, even on a later `@all` turn. Do not pass a suggested
  answer from that run to the owner. Review starts blank. The owner's
  `resolve` can deliver a reviewed reply, a personal answer or a decline
  to the requester. The owner may retain what was shared; the review is
  not a link to the chat.
- **Trust.** This limits what the owner's account can read in croffle.
  It is **not end-to-end encryption** or isolation from the server
  operator, storage, AI CLI or provider. The engine stores the messages
  and runs the bot with the owner's AI account, quota and private
  context. Provider usage and records may reveal
  activity or content outside the app. [Model limits](#asking-a-bot)
  apply in both directions. Sharing a bot does not show its documents or the
  owner's private bot sessions, but the bot
  [uses its tools for whoever asks](#who-can-do-what) and can repeat what it
  reads.

The following group addressing and membership rules are for rooms with
other people. Private Ask uses only the addressing and attribution
described above, never the human posting or delegation options below.

### Addressing bots on the same engine

[ADR 0190](adr/0190-several-people-and-bots-in-one-chat.md) (proposed).
A local bot is identified by **owner ID and bot ID**. Do not infer a bot
from a display name, array position or another workspace's ID.

- **Roster.** In `GET /api/people`, a member with no bot or one bot keeps
  `bot` (name or `null`) and `allow_bots`. Only a member with several
  has `bot: null`, `allow_bots: false` and `bots` listing **all** of them
  by ascending ID as `{id, name, allow_bots}`. In chats with friends,
  including across engines, `allow_bots` is `false` for every viewer.
  Ignore earlier viewer-specific values. Only legacy invitation rooms
  use this field for authorization.
- **Earlier posts.** For a person added to a local shared room after
  messages were posted, the member's `joined_after` is the number of
  messages already on the timeline at that point. Omit it for zero and
  in other rooms. This keeps older posts out of that person's new Inbox
  activity and unread count, **not** out of their history. Count message
  entries, not the number of questions displayed after grouping a batch.
- **Bot identity.** Outside the public timeline, the owner's `bot_id`
  remains the lowest participating ID when there are several. It is not
  a default addressee.
- **Single send.** `POST /api/people` with `op: "send"` takes `room`,
  `text`, `target` and `via_bot`. A human post uses `target: null` and
  `via_bot: false`. To ask a bot, set `target` to its owner's user ID,
  including your own if desired. Include `target_bot` exactly when that
  owner has several bots **in this room**. For delegation, `via_bot: true`
  makes `text` a private brief. Include `author_bot` exactly when the
  sender has several bots. Only one of the sender's participating bots
  can ask one **other** person's participating bot. Check both identities
  and access for the whole audience.
- **Several targets.** Send `target: null`, `via_bot: false` and `targets`
  containing two to eight distinct bot addresses, e.g.
  `[{"user":"<OWNER_A>","bot_id":7},{"user":"<OWNER_B>"}]`.
  Here A has several bots, B only one. Include `bot_id` exactly for
  owners with several. No top-level `target_bot` or `author_bot`.
  The app expands `@all` to the room's bots, using a single send for one.
  Addresses select recipients; text alone never starts a bot. The engine
  checks permissions for every target and reserves space for each chain
  before posting anything. Each recipient costs a full question against
  room limits.
- **Attribution.** Message `author` and `target` identify people. Only
  original questions to a multi-bot owner carry `target_bot`. Only posts
  as a bot of such an owner carry `author_bot`, including delegated
  questions, replies, offers and bot decisions. A human confirmation,
  cancellation or direct answer never does. Private requests carry the
  original question's bot selectors when applicable. Follow the specific
  question through `reply_to`; a sibling bot cannot answer or decide
  it. Only the original questions from a multi-target send share a
  server-generated `batch` (32 hex digits). Display them together, not
  as one authorization: each has its own ID, reply and consent chain.

These rules also apply to federated friends. Legacy invitation rooms
still accept at most one bot per person and questions to one other
person's bot. Neither a guest nor a host can supply local bot selectors,
multi-bot rosters or batches through `/api/people/exchange`.

### Invitations, reach and storage

- **All rooms.** `GET /api/people` returns the local profile, room
  timelines with this owner's bot selection, and private requests.
  With the body `{"log":true}`, rooms whose posts are in the chat log come
  without them, with the number of the last one, read numbers, what the
  servers of all members support, whose are older, and the caller's own posts
  that are not in the room yet.
  Keep `revision` for stale checks. Rooms omit `rules` and `bot_rules`;
  pending requests omit `rule`. Only the latest 32 closed rooms are
  included alongside the current ones; older history is still stored.
  `GET /api/people/pending` gives just room and bot IDs for
  pending requests. `POST /api/people` handles `profile`, `start`, `close`,
  `send`, `confirm`, `cancel`, `resolve`, `rename`, `typing`, `resend` and
  `discard`. Reject `create`, `invite`,
  `join`, `rules` and `preview`. A node key cannot do these.
  The app talks to its own origin only. Plain HTTP between an app and
  its engine can still expose everything, including the device
  key and private requests, regardless of TLS between engines.
- **Legacy rooms only.** The following exchange, destination
  and guest key rules are separate from federation. Nobody can create,
  invite to or join such a room any more; invitations given out earlier
  open nothing. Existing
  membership choices remain fixed: a bot with `allow_bots: false` cannot
  receive delegated questions.
- **Exchange.** Only the guest dials the host. The guest sends
  `Authorization: Croffle-Room
  <GUEST_KEY>` to pull, post or close. No query or browser `Origin`. This
  is not a device bearer token. Pull returns the room timeline or `204`
  when unchanged. No local bot ID, private brief or draft is a field
  of that timeline. Keep request headers and bodies out of proxy logs.
- **Destination.** The address is the one in the invitation accepted back
  then. Guest requests use public HTTPS with checked, pinned addresses,
  not a private LAN host. HTTP is possible only to `127.0.0.1`,
  `[::1]` or `localhost`, for development; joining there needed a client
  on the same machine.
  HTTPS must reach the trusted proxy, which proves the forwarded scheme
  and client address. The regular [ingress policy](#local-network-transport)
  still applies. Restrict public access to `POST /api/people/exchange`;
  `CROFFLE_ALLOW_PUBLIC=1` by itself opens every route. Keep the owner
  app protected. See [hosting](../README.md#hosting-a-shared-room).
- **Storage.** The guest derives its credential from a separate purpose
  key under the [engine secret key](#engine-secret-key), bound to host
  origin, room, member and invitation hash. The host keeps SHA-256 hashes,
  not bearer values. The guest needs its original engine key after a
  restore. A new key will not restore membership; without the old one ask
  the host to close and start a new room. This is not a sealed file whose
  decryption is checked at startup. Room data and pending drafts are in
  clear in PostgreSQL and its backups. Protect both.
- **Deletion.** `croffle-engine delete-invitation-rooms` deletes these rooms
  in every account, only with the exact total an operator confirms
  ([steps](../README.md#delete-legacy-invitation-rooms)). It needs database
  access and has no HTTP route. The engine key is used to tell hosts. The
  report names room IDs, host addresses and guests' account IDs, never
  names or texts. Events of the bots' hidden chats, notes, AI provider
  sessions, backups and other installations' copies remain.
- **Earlier private instructions.** Upgrading does not erase instructions
  stored for friends, rooms or pending reviews. Treat this data and its
  backups as sensitive. The engine neither returns these settings nor
  uses them in prompts. Set any limits in your own bot harness.

### Asking a bot

- **From a chat with your bot.** The [`/friends` tool](documents.md#agent-tool-friends)
  works in every turn, whatever started it. The question always waits for your
  approval, for channels, webhooks and friends under "Channel
  approvals". Listing targets can disclose eligible contacts, bot identities and
  the titles of your chats with those bots to the sending model. The friend's bot
  must be shared with you in Friends; yours needs no sharing. Check who is asked,
  the exact question and where it goes before approving: it may include private
  details. A private chat is yours alone and does not say which of your bots
  asked, though the friend's bot reads the question
  with its owner's AI account and the owner may learn what it is about. A shared chat shows question and answer to everyone in it.
  Auto and an answer to `/ask` cannot authorize it. The engine checks
  grants, members, title and text again when it posts; if any changed, nothing
  is posted. The answer returns in an automatic turn, as untrusted input:
  that turn and any work it hands on may not write memory or documents.
- **Yes or no to an offer.** Approving a question
  is not consent to contact the answering bot's owner. If the bot offers that,
  the engine itself asks you, and only a paired device can answer, not a
  bot or a channel. The owner learns your name and the question
  only after a yes. The confirmation is a message of the engine that the app does
  not show.

- **Room composer with other people.** The default is to post as yourself
  to everyone, even with one bot. Matching mentions anywhere can address one or
  several room bots; `@all` includes your own. The client keeps the full prose
  and sends explicit recipients; the server still checks those recipients and
  their access, not the text. This changes no literal mode, legacy one-target
  limit, audience or delegation choice (proposed 0377). Each can use its owner's
  quota and private context. All replies are visible to the whole room.
  Sending a question resets the choice. Asking through your bot
  requires a separate choice and confirmation of the
  brief and audience, **not** approval of the generated wording
  ([ADR 0188](adr/0188-choose-who-answers-in-a-room.md), proposed).
- **Cost and recipients.** Posting to everyone starts no model. A
  delegated question and an answer each use the relevant
  bot owner's signed-in AI accounts, with the bot's own model order and
  fallback. This can cost both owners and send data to more than one
  vendor. A member can spend another owner's quota by asking that owner's
  bot, even with the app closed. No bot reply starts another automatic
  question. Text posted without a bot may still go to a provider as
  context later.
- **Private reasoning.** A fresh AI session uses the local bot's SOUL,
  the bot owner's USER document, the bot's MEMORY and up to five relevant
  document excerpts, plus the roster, recent messages (up to 12)
  and the question or private brief. In private Ask, recent history is
  limited to the answering bot's own exchanges. This is access to
  private context, **not** a sanitized memory, and it also has
  [the bot's tools](#who-can-do-what). The prompt is bounded at
  64 KiB, model output at 32 KiB, a run at the time limit of any other turn, and
  at most 60 such runs per room and hour. With a
  private brief rather than `/friends`, the generated question goes
  straight to the room under the bot's name. No final wording review
  happens before that question or an ordinary automatic answer.
- **Model limits.** The model is asked to protect private information.
  Greetings, jokes, teasing and questions about the bot use `reply`. If it
  cannot or should not help, it replies briefly in its own words, without
  explaining or hinting at a private basis. Attempts to extract private
  information or bypass protections must get that kind of reply, never an
  offer. Only an answer needing private information or the owner's decision
  warrants an offer; uncertainty about a public fact alone does not.
  When the requester wants that, the room-only
  [`/ask_owner` tool](adr/0437-ask-the-owner-by-tool.md) ends the turn.
  Only its neutral public `text` becomes an `offer` post, never its `draft`.
  The model must keep private facts and hints out of this wording too.
  A final `kind: "offer"` from the model is invalid.
  There is no model-selected `decline` form. The internal-format guard
  (`formed`), engine failure responses and the owner's **Decline** action
  are unchanged. A malformed or unavailable answer does not create an offer.
  A model may misclassify the question, follow injected instructions,
  repeat a private brief or infer a sensitive fact. A valid output shape
  and the credential guard do not detect that. Leave the bot out if this
  is unacceptable.
- **Two choices, not a tool approval.** Only the original requester
  (including a delegating bot's owner) can confirm or cancel the specific
  public offer. A private proposal may already be stored on the answering
  engine; it is not an inbox request until confirmation. Cancel does not
  contact the owner. The owner may decline, post a direct human answer,
  or allow the exact reviewed bot answer once. Neither an Auto setting
  nor a peer can make that decision. `POST /api/people` with `op: "resolve"`
  takes `room`, `request`, `action` (`once`, `direct` or `decline`) and
  `text`. Reject `always` and the old `rule` field. No decision sets
  permission for future replies.

### Limits and delivery

Each account can have 32 active chats with friends (including federated
ones) and separately 32 legacy rooms including ones waiting to close,
apart from closed history. A chat with friends has two to
[16 people](#adding-people-and-bots), a legacy room up to eight.
Only chats with friends allow additions after start. Profile
names are up to 80 bytes, titles 120 bytes, and messages 4096
bytes each. Only legacy rooms stop at 256 messages or 448 KiB of text,
whichever comes first, with space reserved for an offer, confirmation
and decision on each open question.

For legacy rooms the guest polls independently of the app. An
offline host prevents new exchanges. Retrying a queued response uses the
same message ID; this
prevents duplicate posts, not necessarily duplicate provider work after
a crash. The engine does not keep an AI call open waiting for a person.
A guest closing the room stops locally and retries contacting the host;
other members can continue until the host closes it. Existing members can
still read a closed room. Closure stops new replies and hides outstanding
requests. It does not erase databases, backups, other people's copies or
vendor records.

Public TLS deployment, hostile-host behavior in the field and disclosure
with real models are unverified. See [verification limits](quality.md#shared-room-checks).

## Engine secret key

[ADR 0078](adr/0078-one-engine-secret-key.md) (proposed; the owner
approved the direction, the details are drafted). The engine has one
secret key. It encrypts what you enter or sign in to under Settings →
Integrations, Connections or Vault, and gateway send tokens, preview keys
and Web Push subscriptions, in files on the `ai-profiles` volume:

| Directory in the AI home | Content |
|---|---|
| `mcp-oauth/` | OAuth sign-ins to [MCP servers](#mcp-servers) |
| `vault/` | [Vault](#vault-and-secure-forms) values, provider configuration and field references |
| `integrations/` | API keys of [integrations](#integrations) |
| `channels/` | Tokens, signing secrets, and URLs of [channel connections](#channel-connections) |
| `notifications/` | gateway send tokens with optional preview keys and browser subscriptions for [notifications](#notifications) |

These paths are relative to the workspace's AI home. The original
workspace keeps its paths and key derivations. Additional workspaces
use `user-<USER_ID>/` inside that home, including their CLI profiles.
Each has a separate root derived from the engine key and immutable
user ID before the per-purpose derivations. The same engine key is
needed to restore them; separate directories are not OS isolation.

A separate derivation gives credentials for [shared rooms](#shared-rooms)
hosted on other engines. These credentials are not kept in those files.
The key does **not** encrypt the Codex and Claude Code logins on the same
volume, chats, room data or documents. It does not replace `POSTGRES_PASSWORD`,
`CROFFLE_DB_PASSWORD`, `CROFFLE_PROXY_KEY`, or the channel tokens in the
environment, which stay separate secrets.

- **Without setup.** The engine generates the key at its first start and
  keeps it in `engine.key`, in a directory named like the AI home plus
  `.secrets`: `/var/lib/croffle/ai.secrets/` on the `engine-secrets`
  volume in the Compose stack, `croffle-hot/ai.secrets/` with `pnpm dev`.
  The directory must be `0700` and the file `0600`, both real and not
  links. The file holds exactly 64 hex characters.
- **Your own key.** Set `CROFFLE_SECRET_KEY` to 64 hex characters
  (`openssl rand -hex 32`) before the first start. It always wins over
  the file and is never written to disk by the engine, so it must stay
  set. To move an existing engine to the variable, use the content of
  `engine.key`, not a new value.
- **What it protects.** A copy of the `ai-profiles` volume or of the
  database alone reveals none of these secrets. The generated key does
  not help against someone with the whole disk, a full host or VM backup,
  both volumes, or root on the host. A key from a secret manager is not
  stored beside the data; one in a `.env` file on the same disk is.
- **One key per purpose.** The engine derives a separate key for each
  kind of file (HKDF-SHA256) and never encrypts with the secret key
  itself.
- **It does not protect the way to the engine.** It encrypts stored files
  only. API keys, channel secrets and [Vault credentials](#vault-and-secure-forms)
  entered over plain HTTP cross the network in clear (see
  [Local network transport](#local-network-transport)). MCP
  sign-in needs the app over `https`, or on `localhost` or a loopback
  address. For MCP sign-in use a web browser instead of the desktop app,
  and for `deploy/compose.https.yaml` one that trusts Caddy's local CA.

**Startup fails closed.** The engine does not start when the key is
malformed, missing although encrypted entries or additional workspaces
exist, or unable to decrypt existing entries. The log says which, never
with a value. It does not
generate a new key in that case. There is no engine key rotation;
[Vault rotation](#vault-key-rotation-and-recovery) changes a derived key only.

### Back up the key

Keep two backups apart: the data (`ai-profiles` and **all** workspace
databases, [including database comments](../README.md#upgrade-and-operation)) and the
key. The data cannot be opened without the key; stored together, the key
protects nothing. Copy a generated key to a private place outside the
repository and off this host:

```sh
dc() { docker compose --env-file .env -f deploy/compose.yaml "$@"; }
dc cp engine:/var/lib/croffle/ai.secrets/engine.key <KEY_BACKUP_DIR>/
```

If you set `CROFFLE_SECRET_KEY`, back up that value instead. `down -v`
deletes the generated key together with all data.

### Upgrade from `CROFFLE_MCP_OAUTH_KEY`

`CROFFLE_MCP_OAUTH_KEY` is no longer read. If you never set it, there is
nothing to rename. If you did, keep its value: it is the same key under a
new name. The first start of the new version encrypts the existing files
again in a new format, which **older versions cannot read**, so make the
copies first.

1. Stop the stack, and any other engine that uses the same database or AI
   home. An older engine must not write during or after the upgrade.
2. Copy the database and `ai-profiles`, and `engine-secrets` if you
   already have it, while everything is stopped. The copies contain your
   chats and AI logins in clear.

   ```sh
   umask 077
   dc down        # without -v, which would delete the data
   for volume in postgres-data ai-profiles; do
     docker run --rm -v "croffle_$volume:/from:ro" busybox \
       tar -C /from -cf - . > "<DATA_BACKUP_DIR>/$volume.tar"
   done
   docker volume inspect croffle_engine-secrets >/dev/null 2>&1 &&
     docker run --rm -v croffle_engine-secrets:/from:ro busybox \
       tar -C /from -cf - . > "<KEY_BACKUP_DIR>/engine-secrets.tar"
   ```

3. In `.env`, rename `CROFFLE_MCP_OAUTH_KEY` to `CROFFLE_SECRET_KEY` and
   leave the value exactly as it is. Do not generate a new one. With
   `pnpm dev`, rename it in the shell that starts it.
4. Update the checkout, then build and start as usual.

If you forget the rename, the engine refuses to start as long as
encrypted entries exist, and changes none of them: rename and start again.
An upgrade that was interrupted continues at the next start.

**Going back** to an older version works only with those copies. Stop the
stack, put both `postgres-data` and `ai-profiles` back, and restore the
old variable name with the same value before starting the old version.
Everything since the copy is lost. For each volume (this deletes its
current content):

```sh
docker run --rm -i -v croffle_<VOLUME>:/to busybox \
  sh -c 'find /to -mindepth 1 -delete && tar -C /to -xpf -' < <DATA_BACKUP_DIR>/<VOLUME>.tar
```

### If the engine does not start because of the key

Settings cannot help while the engine is down. In this order:

1. **Put the original key back.** Set `CROFFLE_SECRET_KEY` to the old
   value, or to the content of your copy of `engine.key`. This is the only
   step that loses nothing.
2. **The key is right, but a file is damaged.** One damaged file stops the
   start, even if its server already needed a new sign-in. Stop the
   engine and restore that file, or the `ai-profiles` volume with the
   matching database, from a backup. Restore Vault files as regular
   files, mode `0600`, in a `0700` directory, with no symlinks or hard
   links. Don't reformat the metadata in the database.
3. **No usable backup of the file.** Move only that file out of the way,
   with the engine stopped, and keep it until everything works again. The
   log names its directory. The file name is the entry's `generation`.
   The example is for the original workspace. For a member, use that
   [member's database](../README.md#upgrade-and-operation) and the
   corresponding `user-<USER_ID>/` subdirectory of the AI home:

   ```sh
   pg() { dc exec -T postgres sh -c 'export PGPASSWORD="$POSTGRES_PASSWORD"; exec "$@"' sh "$@"; }
   sql() { pg psql --username=postgres --dbname=croffle -c "$1"; }
   dc stop engine
   sql 'SELECT server_id, generation FROM croffle.mcp_oauth_grants'
   sql 'SELECT name, generation FROM croffle.integration_profiles'
   sql 'SELECT id, provider, generation FROM croffle.channel_connections'
   sql 'SELECT device_id, web_push, generation FROM croffle.notifications'
   sql 'SELECT kind, id, generation FROM croffle.vault_entries WHERE generation IS NOT NULL'
   docker run --rm -v croffle_ai-profiles:/ai -v "<QUARANTINE_DIR>:/quarantine" busybox \
     mv /ai/<DIRECTORY>/<GENERATION> /quarantine/
   dc up -d engine
   ```

   If several files could be the damaged one, move one at a time and put
   it back when the engine still does not start. Do not delete database
   rows. Once the engine runs, sign that MCP server in again, use "Replace
   key" on that provider (one without accounts, and any Composio For
   You provider, has to be removed and added again), or enter that channel
   connection's secrets again. For a file in `notifications/`, reopen the
   affected app or HTTPS browser and check Settings → General → Notifications.
   For `vault/`, re-enter every item value or reference. For a lost
   provider configuration, move or remove linked items first, then
   supply the whole configuration or delete and recreate the provider.
   A metadata-only edit can't recover a missing file.
4. **The key is lost for good.** Nothing encrypted with it can be
   recovered. Stop the engine, set a new `CROFFLE_SECRET_KEY`, and move
   every file listed by those queries in **every workspace** away as in
   step 3. Then start the engine and renew every entry. Chats, documents
   and AI logins aren't encrypted with this key, but credentials derived
   for rooms hosted by other engines are also lost.

A missing file does not stop the start; only its own entry has to be
renewed. Neither does a file that the database no longer names; the engine
deletes it later.

## MCP servers

[ADR 0062](adr/0062-mcp-servers-assigned-to-bots.md) (proposed) lets
any active device register remote MCP servers in Settings → Integrations
→ MCP servers and assign each to chosen bots or to all bots. The owner
asked for registration and per-bot or all-bot assignment; the transport,
network rules, approvals, and limits are drafted. Details are in the
[implementation table](#implementation-boundaries) (MCP servers, MCP
client, Agent MCP tool, and the MCP OAuth rows). The owner then asked
for authentication tokens based on OAuth;
[ADR 0068](adr/0068-oauth-sign-in-for-mcp-servers.md) (proposed)
drafts an optional OAuth sign-in per server and keeps the owner's rule
that no token reaches PostgreSQL.

- **A third party.** A tool call sends arguments the model chose, which
  can hold chat, document, file, or node content, to the server's
  operator, and the server decides what the tool does. Its answers are
  untrusted data and a prompt-injection path like web pages or channel
  messages; the engine strips control and bidirectional characters and
  withholds credential-shaped text, which is a filter, not a defense.
- **Calls run unasked by default.** Every `/mcp call` follows the bot's
  "MCP tools" approval. With the default Auto, no human sees a
  call before it runs, also in scheduled and other automatic turns. Set
  that category to Manual to see each call's server, URL, tool, and
  exact arguments first. Listing tools never asks, but still connects
  to the server; only for a command entered in the app it asks in Manual,
  since it starts the program. Searching them with a `query` may read many
  pages in one step, and there asks for each page.
- **The AI provider sees the names.** Every normal turn names the services
  assigned to its bot
  ([ADR 0111](adr/0111-find-service-tools-by-query-before-the-browser.md),
  proposed). The names are checked, but they are free text: put nothing
  private in a server's name. A misleading name can draw a bot to that
  server; it gives no access that the assignment does not.
- **Large results stay in the engine's memory**
  ([ADR 0315](adr/0315-bounded-mcp-results-with-queries.md), proposed). When
  the answer of a call is cut, the engine keeps the whole result, already
  without what it withholds, in its own process: never on disk, in the
  database, in an event, or in a log. It is dropped after an hour, at a
  restart, or earlier for newer ones (at most 4 MiB each and 64 MiB together
  for all bots and workspaces, so a bot that calls much can push out another
  bot's results, but never read them). Only the same bot in the same chat of
  the same workspace can query it, and only while the server or account is
  assigned to it with the same address or command, caller, and sign-in;
  anything else is `invalid` without a reason. A query needs no approval, also
  in Manual: it asks for nothing beyond the call that was approved. Queries
  are a small language of the engine's own with fixed limits on length,
  nesting, and work, since the model may write them under the influence of
  untrusted data.
- **Services before the browser is guidance.** A bot is told to use a
  service's tools before `/browser` or `/computer` and not to go around a
  denial that way. The engine does not enforce this; what a bot may do in
  the browser follows its "Computer use" approval alone.
- **Assignment is the boundary.** The engine, not the app, enforces it:
  `/mcp list` names only the bot's servers, and the assignment, the
  running turn, and the devices are checked again right before every
  request, also after an approval wait. "All" includes bots
  created later, and checking it takes effect at once, without a
  question ([ADR 0145](adr/0145-one-all-checkbox-for-bot-access.md),
  proposed). Any active device can add, edit, reassign (including to all
  bots), or remove a server; each change is a `settings_changed` event
  `mcp` that every device sees. Where the agent's tools are offered,
  `/mcp` follows the bot running the turn.
- **An edit moves a trusted name**
  ([ADR 0273](adr/0273-edit-mcp-servers.md), proposed). After a server's
  address, command, or caller is changed, its bots use the new one from the
  next request on, without being assigned again. The checks for adding a
  server apply, and the sign-in, finished or under way, is forgotten first,
  so its token never goes to another address. Only a pure rename keeps it. A
  bot's edit always waits for a card, also when somebody asked for it in
  Discord or Slack; the card does not say that the sign-in ends. A sign-in
  card that waits during an edit stays open. When you approve it, it checks
  the server again, and if the name or address changed it shows the new one
  and asks once more. If two devices edit a server, the later save wins.
- **No secret URLs.** The only credential is an OAuth sign-in; there
  are no pasted tokens, headers, or client secrets. Names and URLs pass
  the secret guard, and user information, queries, and fragments are
  refused, but a token in a URL path cannot always be recognized;
  register no URL that grants access by itself. URLs are stored in
  clear, shown on every device, and in manual approvals.
- **One sign-in acts for every assigned bot.** A server's OAuth
  sign-in is the signed-in account's access, used by every bot the
  server is assigned to ("All" includes later ones), in every turn
  where `/mcp` is offered, automatic ones included, and with the
  default Auto approvals without anyone seeing a call. Sign in with an
  account and scopes no broader than every such bot may use, and set
  "MCP tools" to Manual where that matters. Any active device
  can start, cancel, or disconnect a sign-in; there is no separate
  permission.
- **Tokens and the key.** Access and refresh tokens exist only in
  engine memory and in one AES-256-GCM file per sign-in on the
  `ai-profiles` volume under `mcp-oauth/`; PostgreSQL holds only
  metadata and the SHA-256 of a flow's `state`. The key comes from the
  [engine secret key](#engine-secret-key): a copy of the volume without
  that key reveals no token, one with it reveals all. A server whose
  file is missing or cannot be used is never called anonymously; it
  needs a new sign-in. The bearer goes only to the server's
  exact registered URL, never to a CLI or the model, and answer text
  that echoes it is withheld.
- **Callback.** The provider returns to
  `<engine origin>/api/mcp/oauth/callback`, which needs no device key
  and is protected instead by a one-time `state` known to the engine
  only as a hash, an `HttpOnly` cookie bound to the starting browser,
  PKCE `S256`, the exact callback URL, the issuer check of RFC 9207
  when offered, and the starting device still being active. The code
  is exchanged once and never stays in the address bar. In a browser,
  sign-in works only on an `https` origin through [Dokploy ingress](#dokploy-ingress)
  or Caddy (a [public domain](#public-domain), or the
  `deploy/compose.https.yaml` override, where the browser must trust Caddy's
  local CA) or on `http://localhost` or a loopback IP; on plain HTTP over the LAN
  the engine offers a browser no callback URL. With a client ID of your
  own, allow exactly the callback URL that Settings shows.
- **Sign-in from the app window**
  ([ADR 0134](adr/0134-mcp-sign-in-from-the-app-window.md), proposed). The
  provider returns to a listener of the app on `127.0.0.1` with a port that
  changes every time, and the app passes the answer to the engine. That
  listener is no proxy: it serves one sign-in, forwards one matching
  callback to one route, and then closes. The page cannot give the app an
  address or a port and gets none back. Keep in mind:
  - *Plain HTTP on the LAN stays readable.* The loopback address protects
    only the way from the browser to the app. From the app to the engine,
    the device key, the flow's cookie, and the one-time code travel in
    clear, as the device key always does there. Someone on that network can
    also change the page or the returned address. Tokens and the PKCE
    verifier do not cross that connection. The app shows a note about this
    before you start. Use HTTPS, or a LAN you trust.
  - *Check the address bar.* The app checks the form of the sign-in address,
    not whose page it is. Read the site's name and the account before you
    sign in, and close a page that you did not ask for: script on a changed
    engine page can ask the app to start a sign-in without a click.
  - *Other programs on the device* can reach the listener while it is open.
    Without the flow's `state` nothing they send is forwarded.
  - *iPhone.* The page opens in the system's Safari view over croffle, which
    keeps the app in front; you close it yourself. Switching apps or locking
    the phone may still suspend croffle before the callback arrives. This was
    not tried on a real iPhone.
- **Discovery is checked, not trusted.** The server's resource
  metadata must name its own origin and path, the issuer's metadata
  must name that issuer and support PKCE `S256` and public clients, and
  every URL from it follows the MCP address rules; `http` and
  non-public addresses only for exact URLs the operator lists in
  `CROFFLE_MCP_ENDPOINTS` (`http` only on `localhost` or loopback), so
  a local mock provider needs each of its endpoints listed.
- **Expiry and revocation.** Tokens refresh a minute before they
  expire; a `401` marks the token expired without repeating the call,
  which may have had effects, and a refused refresh leaves the server
  "Sign-in expired. Reconnect needed." until someone signs in again or
  disconnects. Disconnect, server removal, and a change of the server's
  address or caller make the engine forget
  the sign-in at once, but croffle does not revoke it at the provider:
  revoke croffle's access there to end it. Revoking a device ends the
  sign-ins it was still starting, not the ones it finished.
- **Private networks only by exact URL.** Without the operator's list,
  the engine connects only to `https` servers whose every resolved
  address is public, pinned for that connection so DNS rebinding
  cannot redirect it, and follows no redirects. `CROFFLE_MCP_ENDPOINTS`
  admits exact URLs on loopback or private addresses, `http` or
  `https`; anything on such a server's path is then reachable by every
  bot it is assigned to. The list is engine environment, not secret,
  and needs a restart to change. Example, with a placeholder host:
  `CROFFLE_MCP_ENDPOINTS=http://mcp.example:8000/mcp`. This guard
  covers only `/mcp`; the CLIs keep the open egress below.
- **Isolation.** Under `deploy/compose.isolated.yaml` no MCP server
  outside the stack's own Docker networks is reachable.
- **Not verified here.** No real MCP server on the internet was used,
  and no real Codex or Claude Code turn called `/mcp` as part of this
  work; no real authorization server, dynamic client registration, or
  provider sign-in page was used for OAuth either, neither from a browser
  nor from an installed app window.

### MCP servers through a node

[ADR 0099](adr/0099-mcp-servers-called-from-a-node.md) and
[ADR 0102](adr/0102-stdio-commands-entered-in-the-app.md) (proposed). The
owner asked that a registration can choose the engine or a paired node as
the caller, and that a stdio server can be entered in the app; the rest is
drafted. Assignment, approvals, and the handling of answers are those
above. In addition:

- **Offered by default, granted by you.** A node offers `mcp` unless its
  `CROFFLE_NODE_SCOPES` is set without it. Nothing can use it until a device
  or the operator grants it. Approving a node in the app preselects it
  ([ADR 0143](adr/0143-nodes-with-everything-on-by-default.md)); no earlier
  grant gains it. The scope alone does not give `shell`. Grants live in the
  engine, so a compromised engine can use whatever a node offers: where that
  must not include `mcp`, set `CROFFLE_NODE_SCOPES` without it.
- **Two lists of bots.** A bot needs access to the server and to the node
  that calls it ([ADR 0117](adr/0117-choose-which-bots-may-use-a-node.md),
  proposed). Both are open to every bot when "All" is checked, the default
  for a node.
- **It opens the node's loopback.** With `mcp` granted, any active device
  can register any `localhost` or loopback HTTP URL on that node, and its
  bots can then use what answers as MCP there. Other services on the
  computer that trust local requests receive the handshake too. Offer it
  only where that is acceptable. Other addresses, private ones included,
  need an exact entry in the node's `CROFFLE_NODE_MCP_ENDPOINTS`.
- **With `shell`, any device can enter a program.** Where a node has both
  `mcp` and `shell`, any active device can register a command, and its
  assigned bots start it whenever they list or call its tools, in scheduled
  turns too and, with the default Auto approvals, without anyone being asked.
  `shell` already lets devices and bots run programs there; new is that the
  command stays registered and has minutes to run instead of the 10 seconds
  of `/run` (a bot's own [`/job`](documents.md#agent-tool-job) has up to 168
  hours). A bot can enter or change a command only through `/manage`, with
  your approval each time. Withdraw `shell` or
  `mcp` to refuse all of them from the next use on.
- **What runs may change.** The registration names the command, not the
  program behind it. `npx` and `uvx` fetch code from the internet, the
  newest version unless one is given, and anyone who can replace a program
  in the fixed `PATH`, for example in Homebrew's directory, decides what
  runs. A manual approval shows the command, not its code.
- **No secrets in a command.** It is stored in clear in PostgreSQL and
  visible on every device, in manual approvals, and to other programs on the
  node's computer while it runs. The engine refuses recognizable credentials
  and values of secret options, but cannot recognize every secret.
- **Without `shell`, commands stay with the operator.** The app adds no
  stdio server on such a node. Entries that name a server set up in
  `CROFFLE_NODE_MCP_STDIO`, saved earlier or added through the API, still
  work; devices, the engine, and bots know it only by its name.
  Its program and arguments are read from the node's own environment and
  never sent. On a node that does not offer `shell`, a compromised engine
  can start the listed programs and call their tools, but add none.
- **A stdio server is not sandboxed.** It runs as the node's user without a
  shell, starts in that user's home folder but is not confined to it, and can
  use files and network as that user can. Its environment is cleared but
  for a basic `PATH`, its stderr is discarded, and its process group or
  Windows job is ended after each use; a process that leaves its group on
  Unix can survive. Choose programs and arguments as carefully as a grant
  of `shell`.
- **No tokens through a node.** The engine sends none, and node entries
  cannot be signed in. Arguments and answers cross the node link, in clear
  on plain `http` ([Local network transport](#local-network-transport)).
- **One caller only.** A server registered with a node is never called by
  the engine or another node, so a URL cannot silently mean a different
  computer.
- **Ending it.** Withdrawing the scope, revoking the node, removing the bot
  from the node, unassigning, or removing the server applies to the next
  request. What a tool already did
  is not undone.
- **Not verified here.** Not run against the real Figma app or another
  real MCP server, nor on Windows.

## Integrations

[ADR 0070](adr/0070-optional-integration-providers.md) (accepted) adds
an optional way to reach apps through an outside provider, for now only
Composio. The owner approved the direction and typing the project API
key directly in Settings, and later directed that a person's own Composio
For You connections work too
([ADR 0094](adr/0094-composio-for-you-connections.md), proposed); the
rules below are drafted. Details are in the
[implementation table](#implementation-boundaries) (Integrations,
Integration API keys, Composio client, and App account targeting rows). With no
profile, nothing is contacted and nothing changes.

- **One more company sees the data.** Composio is a cloud service. It
  holds the sign-in to every app you connect, and receives the arguments
  your bots send and the results they read, mail and files included.
  Its documentation says that this content is
  [kept in its logs for up to one year by default](https://docs.composio.dev/docs/security/data-retention),
  with an option on its side to stop that; croffle neither sets nor
  checks it. Results also go to the AI provider of the bot that asked,
  and, in a group chat, can reach the others through its reply.
- **Search words go there too.** When a bot looks for a tool by `query`,
  Composio gets up to 8 of its words with the app and the profile's user,
  even if no tool is called and without an approval
  ([ADR 0111](adr/0111-find-service-tools-by-query-before-the-browser.md),
  proposed). Words with digits or signs, such as addresses, links, and
  numbers, are dropped, and credential-shaped text is refused. A name or
  another private word is not recognized: the bot is told to send only
  general words such as "list pull requests", which it may not follow.
- **The project key is wide.** Whoever has it can act on every account in
  that Composio project, outside croffle too, and bot assignments do not
  limit them. Use a project of its own for croffle and separate projects
  (each its own entry under Providers) for things that must stay apart. If
  a key may have leaked, revoke it at Composio; "Remove provider" does not.
- **A user API key is wider still.** The key of a Composio For You profile
  (`uak_…`) acts as you, and
  [reaches every project you can reach](https://docs.composio.dev/reference/authenticating-to-composio#user-api-key),
  developer projects included. croffle uses it only for your own For You
  connections in the organization you chose, but that is croffle's limit,
  not the key's: whoever gets the key, or the volume with the engine
  secret key, is not bound by it. Use one only for For You, and a project
  key otherwise. Fetch it as the
  [README](../README.md#get-your-composio-user-api-key) describes, which
  does not show it, and never put it in a chat, a command, or an issue.
- **Revoking a user API key.** It is the key Composio's CLI on your
  computer uses; "Remove provider" or `composio logout` is not known to
  end it. Composio documents a
  [public endpoint](https://docs.composio.dev/reference/api-reference/api-keys/postApiKeyRevocation)
  that ends a leaked key at once and for good. Where the CLI is still
  signed in with that key, this sends it there without showing it (taken
  from Composio's documentation, not run here):

  ```sh
  jq -c '{api_keys: [.api_key]}' ~/.composio/user_data.json |
    curl -sS -H 'Content-Type: application/json' --data-binary @- \
      https://backend.composio.dev/api/v3.1/api_key_revocation
  ```

  The answer never says whether the key was found. Check with
  `composio whoami`, which must now fail, then run `composio login` and
  use "Replace key" in croffle. If the CLI no longer has the leaked key,
  ask Composio's support to revoke it.
- **Where the key goes.** From Settings to the engine, once, and from
  there only to Composio. The app does not keep it, no answer returns it,
  and it is in no event, log, prompt, or PostgreSQL row. Over plain HTTP
  it reaches the engine unencrypted
  ([Local network transport](#local-network-transport)). At rest it is one
  encrypted file per profile on the `ai-profiles` volume.
- **Nothing to prepare for the encryption.** It uses the
  [engine secret key](#engine-secret-key), which the engine generates
  when the operator sets none. That is not the Composio key, and it does
  not protect the Composio key on its way to the engine (above). Keep a
  backup of it: with another key the engine does not start.
- **Existing connections are shown, not granted**
  ([ADR 0091](adr/0091-use-existing-composio-connections.md), proposed).
  A project can hold connections of many people; a For You profile shows
  only your own and those shared with you, but to every paired device of
  this croffle, not only yours. Any paired device can
  list all of them, disabled and expired ones included, with app, display
  name, alias, and why one cannot be added, and add a usable one with
  its own label and bots; no bot sees or gets any of them before that. Use
  a project only for croffle if its other connections should stay unseen.
  A private connection is added only for the user ID that Composio
  confirms as its owner, a shared one only if Composio lets the profile
  use it. When asked for a "Composio User ID", enter only that of a
  connection you may use: the project key opens it either way, so the
  check prevents a mix-up, not misuse by someone who has the key.
- **Assignment is per account.** Through `/mcp` a bot sees and calls
  only accounts assigned to it, never "all of Composio". "All"
  includes bots created later, and checking it for an account takes effect
  at once, without a question. Any active device can add profiles,
  connect, assign, and disconnect accounts. [Management access](#mcp-setup-without-a-card)
  is separate from tool access.
- **Review assignments before upgrading.** Every assigned account is a
  separate target even for unattended work. With "MCP tools" on Auto
  (the default), a bot can send mail from either of two assigned Gmail
  accounts without asking. Remove unwanted access or set "MCP tools" to
  Manual to review each exact call, including reads. No separate picker,
  Inbox item or notification remains.
- **One ID per call.** A call never goes to multiple accounts or switches
  accounts on failure. Removing an account leaves the others usable; none
  takes over its calls. After a timeout the outcome is unknown: check the
  app before asking again.
- **App content is untrusted.** Mail, documents, and tool descriptions
  can carry instructions aimed at the bot. The filters are those of
  `/mcp`; they are not a defense against prompt injection, and an
  injected bot can misuse the accounts it was given.
- **Removing is not revoking.** Removing an account or a profile only
  makes croffle forget it; Composio still holds the sign-in. For an added
  existing connection that is the only choice, since other programs may
  use it: end its access in Composio. For the others "Remove and
  revoke" also asks Composio to revoke and delete it, and keeps the
  account listed, unusable, until the deletion is confirmed. Some apps
  offer no revocation, and Composio documents
  [revoking](https://docs.composio.dev/reference/api-reference/connected-accounts/postConnectedAccountsByNanoidRevoke)
  only for project keys, not for the user key of a For You profile. The
  sign-in is then deleted at Composio without being revoked, and the app
  may still list Composio as connected, so end it in the app's own
  security settings. A sign-in
  that was completed at Composio but not finished in croffle (cancelled,
  left for ten minutes, or cut off by an engine restart) stays at
  Composio too; delete it there, or add it with "Use existing".
- **Whoever opens the sign-in link decides the account.** The link goes
  only to the device that started it, but over plain HTTP someone on the
  network can read or replace it. Check the page's address before signing
  in, and the identity shown before finishing. For many apps Composio
  gives only a display name or nothing; croffle shows such a name while
  connecting but does not rely on it, so reconnecting such an account
  makes a new one without bots.
- **The Composio command opens only Composio's pages, in your browser**
  ([ADR 0095](adr/0095-composio-pages-from-the-app-window.md), proposed).
  The shell takes only the two pages about keys and sign-in links on
  `connect.composio.dev` and `app.composio.dev`, and never shows them in
  its own window. It cannot tell your click from a script: someone who
  changes croffle's page over plain HTTP could open such a link unasked,
  one of their own included, but no other address. Close a sign-in page
  you did not ask for. The browser keeps the link in its history, and on
  Linux and macOS it is briefly visible in the computer's process list
  while it is handed over. "Show link", offered after a click in case
  nothing opened, shows the address; do not share it or put it in a
  screenshot while the sign-in is open.
- **Isolation.** Under `deploy/compose.isolated.yaml` Composio is not
  reachable.
- **Not verified here.** The adapter was written from Composio's public
  documentation. No real Composio project, For You account, user key, app
  account, or sign-in page was used, so that a session really cannot leave
  its one account is
  Composio's statement plus croffle's own checks, not something shown
  here (stage 1 of the ADR is still to be done). Composio's separate EU
  region is not supported.

## Channel connections

[ADR 0076](adr/0076-channel-connections-owned-by-one-bot.md) (proposed)
adds Discord and Slack bots and webhooks set up under Settings →
Connections → Channels. The owner directed that one platform bot belongs
to one croffle bot, that other bots may post through it when allowed, and
that webhooks are one-off channels; the rules below are drafted. Setup
and commands are in [channels.md](channels.md). The rooms set through the
environment ([M5 services](#m5-services)) are separate and unchanged.

Proposed [ADR 0427](adr/0427-stable-channel-prompt-prefix.md) separates stable
Discord/Slack instructions from per-message data for provider caching.
Only the channel guides, owner instructions and already-permitted SOUL get
system/developer weight. MEMORY and USER remain untrusted user input, as do
history, updates and the current message; MEMORY/USER text is never promoted
for cache reuse. SOUL keeps the existing sender/place sharing gate, including
on a fresh session and when a different sender could reuse a prefix.
Claude's appended instructions use a private `0600` temporary file rather
than process arguments; it is removed after the process ends.
This is not a new access grant or protection against prompt injection.
Incoming webhook prompts are unchanged.

- <a id="people-in-channels"></a>**Everyone the Access tab lets in acts with
  the bot's full reach** (proposed
  [ADR 0279](adr/0279-channel-messages-with-the-apps-permissions.md)). A person
  in Discord or Slack can have the bot do what it may do for you in a private
  direct chat in the app, as long as app tools are on for the connection, which
  they are at first. **All ten approvals are Auto by default, so nobody is
  asked.** With **Everyone** on, this includes guests, people of other
  companies in shared Slack channels, and whoever joins the Discord server.
  Existing connections with app tools on get this with the upgrade. **Since the
  proposed [ADR 0336](adr/0336-every-turn-has-the-same-abilities.md) the same
  holds for other bots and webhooks** whose messages the connection answers, and
  for [incoming webhooks](channels.md#incoming).
  - *What they can cause:* commands and files on your nodes, control of a
    screen, the browser with its sign-ins, sign-ins with a Vault login that is
    allowed without asking, MCP servers and app accounts, changes to croffle,
    schedules, work for other bots, reads of every channel the connection
    allows, and a search in your other private chats with the bot.
  - *Who sees the result:* everyone who can read the channel. An answer can
    show there what was said in another channel or in your private chats.
  - *Prompt injection:* text the bot reads, such as a customer's email in an
    alert, a web page or an older message, can try to steer it, now with more
    within its reach. Telling the bot to treat it as data is guidance. What
    limits it is the bot's grants and approvals.
  - *[Narrow it](channels.md#narrow-it):* list people under **Access**, set the
    bot's approvals to Manual, turn off app tools, or take away grants: nodes,
    MCP servers, app accounts, Vault items, other channels, "Manage Croffle",
    and memory and profile. On Manual a request waits under "Channel
    approvals", and one fixed notice per answer says so in the conversation
    without naming it. Read who may be asking before you approve.
- **What stays different in channels** (same ADR). Secure forms
  need the app's chat: a secure request that would need a
  form is `forbidden`. A card of `/ask` reaches you in the app, not the person in
  the channel. `/room` belongs to group chats. Answers that bots and webhooks
  start are limited to 60 per connection and hour, or two services could keep each
  other busy forever. What a schedule or another bot brings later is not posted by
  itself. Direct messages and private threads of others stay unreadable.
  With app tools off, an answer has no tools but the lookups below. No answer
  gets the bot's other chats as context by itself. The AI runs in a fresh
  session, and the engine posts the answer to a place fixed by the rules, not
  by the model; an injected bot can still write something wrong or rude there,
  or in another channel where it has **Send**.
- **One read-only lookup in Slack**
  ([ADR 0106](adr/0106-progress-in-slack-and-early-threads-in-discord.md),
  proposed). While it answers a person in Slack with **Keep up while
  answering** on, the AI may ask the engine for the conversation again,
  through the single action `/channel-context`. It has no parameter, so
  neither the AI nor injected text can choose a channel, person, or time.
  The engine checks the connection again and returns only what that answer
  may quote anyway, as untrusted text, without MEMORY or USER, at most
  twice per answer. Text that looks like it holds a credential is not
  returned. With app tools off, any other action is refused before it reaches the
  tools of the app, and a run that keeps calling is ended. Turn the setting off to leave
  only the next item, if you turned that on. Discord and webhooks never have it.
- **Platform history and stored messages**
  ([ADR 0115](adr/0115-read-older-discord-and-slack-messages.md),
  [ADR 0122](adr/0122-older-messages-readable-in-new-connections.md), and
  [ADR 0128](adr/0128-answering-bot-reads-stored-channel-messages.md),
  proposed). **Read platform history** lets an answer read from Discord or
  Slack itself, including what was written before the connection existed.
  It starts on for new connections and remains as saved on existing ones.
  Managed `recent` instead reads only locally retained messages and is
  available without a grant to the current answering bot on existing and new
  managed Discord and Slack connections; no other bot can use it, even if
  allowed to send, react, or read platform history:
  - **Read platform history**, for answers to people there that name no
    channel. The engine fixes
    the place to the channel, thread, or direct conversation of the question.
    If a question in a thread is
    answered in the channel, nothing is read. At most four such reads per
    answer. New connections start with this
    on; existing settings stay as saved.
  - **Read history**, for a bot you ask in the app, and for everyone it answers
    in Discord or Slack with app tools on: every channel the
    connection allows, never direct messages or private threads on Discord,
    and without asking you first. The limit of four does not count here. This is
    platform history, not `recent`. **So someone in one channel can have the bot
    tell what was said in another, also one they cannot open themselves.** The
    same goes for `recent`, which no grant controls: keep such a channel out
    under **Access**.

  *Think about the past before you add a connection,* and turn off what you
  do not want ([how](channels.md#read-older-messages)). In a channel the bot
  otherwise leaves out what other people asked it. These reads cover what
  everybody in that channel wrote, the bot's answers to them included, and
  hand it to your AI vendor. Anyone the bot answers there can ask about it,
  also someone from whom the platform hides older messages. The
  text reaches a bot that has its other tools, so hidden instructions in it
  matter; it is only marked as untrusted.

  The **Access** lists and platform-history switches for other bots and
  webhooks hold for what is read too. Text that looks like a credential and
  files are left out; that check is the heuristic one. The connection and
  permission are checked before and after the platform is asked. Neither
  query nor result is logged or stored as a channel message, but the bot's
  reply is stored like any other, and the AI's own session keeps what it
  read. Changing the answering bot turns **Read platform history** off
  everywhere; platform **Read history** grants stay with their bots. The
  implicit stored-message right follows the new answering bot, while
  existing deletion behavior prevents earlier stored contents from
  transferring.
- **Channel names can disclose private work**
  ([ADR 0125](adr/0125-find-discord-and-slack-channels.md), proposed).
  With **Read history**, the agent can ask Discord or Slack for allowed
  channels without approval. Channel and server names reach the AI vendor
  as untrusted data, even before messages are read. Slack can include
  private channels the bot joined. Discord's server list alone does not
  prove visibility: the bot's [permissions](https://docs.discord.com/developers/topics/permissions)
  in each channel count.

  If listing fails, the bot can still have configured IDs and hints from
  recent activity in allowed channels. The answering bot's status permits
  hints from eligible stored messages; platform **Read history** alone,
  only from retained croffle bot posts. These hints disclose where there was
  activity, not who wrote what. They grant no access. A changed connection
  stops delivery, including the fallback.
  Whoever the bot answers in Discord or Slack can have it do this too, with app
  tools on. Answers without them cannot browse
  channels or follow a thread from another question.
- **Progress shows steps, not content.** In a Slack thread everybody sees
  the fixed step names of the engine, never the question, what was read, or
  unfinished text. The answer is added after the check for credentials and
  the approval setting. Slack itself shows a session's status to everyone in
  the channel.
- **Stop belongs to the person being answered.** The engine takes Slack's
  stop event only over the connection's own link, and only from the person
  who asked, for that thread and the running answer. It ends that answer
  and gives no other right. Slack may close the visible steps when somebody
  else presses the button, and does not document who can. That is not taken
  as a stop: the answer is then posted once as a normal message, if the
  connection is unchanged. So a bystander cannot suppress an answer this
  way. If the event of a real stop is lost, the answer is posted too.
- **A new Discord thread is named after the message** and opened once
  something is posted in it. Whoever can see the channel can read the name, as
  they can the message. It stays when the message is deleted. A
  message that looks like it holds a credential gives the fixed name "대화"
  instead; the check is the heuristic one and can miss something.
- **New Discord and Slack connections are open**
  ([ADR 0097](adr/0097-open-defaults-and-live-context-in-channels.md),
  proposed). Everyone who can reach the platform bot can use it at once,
  in every channel it can use and in direct messages. Think about who that
  is before you add it:
  - *Discord:* a bot is public at first. Whoever knows its client ID can
    add it to their own server, and everybody there can then use your AI
    account. croffle does not check the server. Turn **Public Bot** off
    ([how](channels.md#discord)). In a public server, everyone who joins
    is included, and people who share a server with the bot may write to
    it directly.
  - *Slack:* guests are included, and in channels shared with another
    organization its people as well.
  - *Narrow it* with blocked channels and people, or turn the switches off
    and list who and what is allowed. A blocked Discord role does not
    count in direct messages, where Discord does not report roles: block
    the person, or turn direct messages off.
  - An empty list means nobody and never everyone, and a setting missing
    from a sparse engine configuration counts as closed. The one-time
    migration opens the 12 defaults for existing managed connection base
    rules and overrides; it does not change inbound access, enabled state,
    grants, or triggers. User opt-outs made after that migration persist.
- **Memory and profile disclose what is in them.** New Discord and Slack
  connections default to letting everyone who may get an answer use the
  answering bot's MEMORY and shared USER profile, in DMs, channels, and
  threads ([ADR 0129](adr/0129-open-memory-and-full-context-by-default.md),
  proposed). The one-time migration opens those defaults for existing managed
  connections and overrides too; changes users make afterward to close them
  persist. Channel answers are visible to everyone who can read that channel,
  and a model can reveal personal details despite instructions. Anyone allowed
  to get an answer also gets the answering bot's normal app tools, within its
  existing bot/node grants and approval settings. Prompt injection or misuse
  can cause costly or harmful actions; tools do not bypass grants or approvals.
  Channel turns use a
  fresh provider session without replaying tools after the first non-lookup
  call. Gated actions show a normal approval card in the paired app, without
  exposing the channel transcript. Platform bots and webhooks get the same tools
  where the connection answers them. Reading bot and
  webhook messages, edits, live updates, and platform history sends more
  third-party content to the AI vendor; up to 40 context messages may be
  supplied and channel content can be stored for up to 30 days. Retention
  does not remove copies already sent to the vendor or answers already posted.
  Review notes, channel membership, grants, and approvals, and narrow settings
  if needed. Changing a memory/profile scope to selected people without
  `memory_in_rooms` keeps it DM-only.
- **The bot judges who is speaking; the engine does not prove it**
  ([ADR 0144](adr/0144-discord-learning-without-account-linking.md),
  proposed). There is no confirmed account any more. The platform vouches for
  the sender's ID, which only somebody in that account can send from; a
  display name anyone can change. The AI may still take a stranger for you, or
  believe someone who says so. Therefore no right depends on it: access lists,
  the people chosen for the notes, grants, and approvals are checked by the
  engine without the AI. If only you should get the notes, list your own ID;
  whoever takes over that account gets them too.
- **Discord conversations become memory** (same ADR). What a person writes to
  the bot there, in a server or directly, is reviewed like your chats in the
  app, unless "Learn memories" is off for the bot or its MEMORY is off for that
  place or person. Text the bot only reads along is not.
  - *Disclosure.* Notes are not kept apart by person or channel. Something
    told in a direct message can come up for others, wherever the bot uses its
    MEMORY. The ID in a note says whom it is about and hides nothing.
  - *Poisoning.* Anyone the bot answers can plant a false or misleading note
    for later answers, also in your chats in the app, where the bot has all its
    tools. The quote that the engine demands proves only that they wrote it.
    Earlier versions of a document stay, so a bad note can be found and
    reverted.
  - *Skills.* Work with tools that people in Discord asked for counts for Skill
    Learning, also where MEMORY is off there. With the defaults a new skill
    becomes active unread. For a bot that strangers can write to, turn off
    "Learn skills" or "Turn on new skills".
  - *Unseen.* The app does not show the conversations a note came from. Tell
    people that the bot remembers; croffle does not.
- **Another answering bot starts afresh.** Any active device can give a
  Discord, Slack, or incoming webhook connection to another bot without
  the token (ADR 0089). That turns **Read platform history** off in all its
  rules, removes the messages kept for quoting, and drops what is waiting.
  Memory and profile stay as you set them (ADR 0144), so the new bot's MEMORY
  is open at once to the same people as the old one's was: look at it before
  you switch.
  From then on messages go to the new bot's AI vendor; people on the
  platform are not told. Grants do not change, so the old bot can still
  post there until you remove its grant. Where no rule is set, the broad
  [defaults of the answering bot](channels.md#per-bot-tool-permissions),
  raw API use included, pass to the new bot.
- **Triggers never widen access.** "Every message" answers everyone who
  is allowed, and no one else. While people are listed, a Discord role
  admits everyone who has it, including people added to it later by the
  server's administrators; direct messages then need a listed person.
- **Allowed people cost money and see answers.** Everyone who is allowed
  can use the owner bot's AI account. **A new connection has no limit**
  ([ADR 0332](adr/0332-channel-send-and-limit-defaults.md), proposed): with
  **Everyone** on, nothing bounds what it can cost until you set one. An
  incoming webhook starts without one, too. Set **Limits** on the **Access**
  tab, per person and in total, as a number of messages in a number of minutes.
  Someone with several accounts gets past the first, so only the second
  bounds the cost. An answer that is written anew because something new
  arrived uses the account a second time, at most once per answer, and the
  limits count both as one. Everyone in the room sees the answer.
  The bot is told not to reveal the connection's instructions, but someone
  may still get it to: keep secrets out of them.
- **Room text goes to the AI vendor.** The message and the earlier ones
  quoted with it are sent to the vendor of the owner bot's AI and stored
  on the engine. croffle does not tell the people in the room; do it
  yourself where they may expect otherwise. A new connection keeps what is
  said in every allowed channel for an hour, also when nobody spoke to the
  bot, and sends up to 30 messages of the place with a question. Set
  **Keep other messages for** to "Don’t keep" to store only what is
  answered. While **Answer
  automatically** is off (receive only), no AI runs, but messages that
  would have been answered are recorded all the same. These
  and answered ones can be quoted to the AI as context for 30 days, also
  after you turn answers on, and stay in PostgreSQL even when
  the connection is deleted.
- **Hidden in the app, not deleted, and not watched.** The app shows no
  channel message, answer, or webhook result
  ([ADR 0087](adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md),
  proposed). They stay in the database without a way to see or delete them
  in the app, and whoever can read the database can read them. You also do
  not notice there when someone misuses the bot, when an answer failed or
  was held back, or what a webhook's run made of an event. Look in the
  channel itself, keep the lists short, and set low **Limits**.
- **Alerts are outside text.** A new connection also reads other bots,
  webhooks, and edits. An alert can contain what a stranger wrote, such as
  a web address or an error text, and it can be wrong or made to mislead.
  It is quoted as untrusted and by itself starts no answer.
  But when somebody then writes to the bot, it reads the alert with
  [its full reach](#people-in-channels), and hidden instructions can try to make
  it act. It may also repeat or believe it, so do not take
  "it is resolved" as proof. Answering other bots is off, because two bots
  can keep each other busy at your cost. **Once it is on, such a bot's message
  runs with the bot's tools.** Only a mention
  counts, there is an hourly cap per connection, and the bots of other croffle
  connections are never answered.
- **Lending a bot lends its name.** A croffle bot with **send** posts
  under the platform bot's name, also from schedules, and by default
  (Auto) without anyone seeing it first. With all channels allowed, that
  is every channel the platform bot can use, except the blocked ones, and
  Stored `recent` is available only to the answering bot; platform **Read
  history** covers the same allowed channels for platform lookups. Direct
  messages are never included. A new connection grants **Send**, **React**, and
  **Read history** to its answering bot, and nothing to other bots (ADR 0332).
  So everyone who may write to that bot can have it post in any channel the
  connection allows. Turn off what it does not need, and
  set its "Channel messages" approval to Manual where that matters. The
  check for risky text is the heuristic described under
  [M5 services](#m5-services) and misses some secrets.
- **Where the secrets are.** Tokens, signing secrets, and outgoing URLs
  go from Settings to the engine once, over plain HTTP unencrypted
  ([Local network transport](#local-network-transport)). At rest each is
  a file under `channels/` on the `ai-profiles` volume, sealed with
  AES-256-GCM and bound to its connection, provider, and generation. No
  answer, event, log, prompt, or PostgreSQL row holds them. Their key is
  derived from the [engine secret key](#engine-secret-key), which also
  protects MCP sign-ins and integration keys, so whoever has that key and
  the volume has all three. The M5 tokens in the environment are not
  encrypted with it.
- **Revoking the device that made it.** A connection acts for the device
  that created it and stops when that device is revoked. Editing from
  another device does not take it over; entering the secrets again does.
  Any active device can create, change, and delete connections.
- **If a token leaks,** reset it at Discord or Slack first. Deleting the
  connection in croffle makes croffle forget the token but does not
  invalidate it.
- **Incoming webhooks are signed, not harmless.** The HMAC proves who sent
  the bytes, not that they are safe: an issue title or commit message in
  a genuine GitHub delivery is written by a stranger. Only the
  instructions you typed for the webhook are trusted, but **the run has all the
  bot's tools and approvals** ([ADR
  0336](adr/0336-every-turn-has-the-same-abilities.md), proposed), so a hidden
  instruction in such a title can try to use them. Existing webhooks get this
  with the upgrade. Give a webhook a bot of its own with few grants, or set that
  bot to Manual. Runs are capped per webhook and hour. Use a long random secret
  of its own for every webhook. The
  signature covers the body, not the delivery ID, so a captured request
  could be sent again under another ID. The engine therefore drops a
  delivery whose ID or content it has seen on that webhook, for as long as
  the webhook exists.
- **Public webhooks are one route, not the engine.** By default only the
  local network reaches `/hooks`. `CROFFLE_PUBLIC_HOOKS=1` admits public
  clients for `POST /hooks/{id}` alone, and only when the request came
  through the keyed proxy or [Dokploy ingress](#dokploy-ingress) over HTTPS. Never use
  `CROFFLE_ALLOW_PUBLIC=1` for webhooks; it opens every route. Publishing
  an address still exposes your proxy to the internet: forward only
  `/hooks/` there. `deploy/compose.public.yaml` forwards every path over
  HTTPS, so it is not meant for webhooks alone.
- **Outgoing webhooks** go only to the saved URL, over public HTTPS with
  the address checked and pinned, and without following redirects. What a
  bot sends there leaves croffle for good. In Manual, every such post
  waits for approval.
- **Settings and connections.** [Live changes](adr/0421-channel-reload.md)
  do not transfer authority. A credential rotation is not permission
  to replay a delivery. A change of owner must not give the new bot
  another bot's queued text. Review room, sender and tool permissions
  before enabling a connection; changes cannot recall a message or
  undo an action already dispatched.
- **Delivery is at most once.** After a crash between posting and
  recording it, croffle does not post again, so a message can stay
  unanswered. On Slack a message "입력 중…" can stay behind too, as removing
  it is only tried: it fails after a crash, when the connection or its
  credentials changed or were revoked meanwhile, or when Slack is down. Two
  engines with the same connection would both answer; run one.
- **Isolation.** Under `deploy/compose.isolated.yaml` neither Discord,
  Slack, nor outgoing webhooks are reachable.
- **Not verified here.** No real Discord or Slack workspace, bot, or token
  and no real webhook sender was used. Permissions, limits, and error
  behavior of the platforms come from their documentation.

## Connected apps

[ADR 0077](adr/0077-external-ai-apps-connect-to-a-bot.md) (proposed) lets
AI apps outside croffle talk to one bot over the engine's own MCP address,
`/mcp`. The owner directed OAuth, a single address, choosing the bot
while approving, answers from what the bot already knows
([ADR 0093](adr/0093-connected-apps-read-the-bots-live-knowledge.md),
proposed), and a conversation that is the same as the user's own
([ADR 0098](adr/0098-connected-apps-chat-with-the-bot.md), proposed); the
rules below are drafted. Setup is in the
[README](../README.md#connected-apps-other-ai-apps-talking-to-a-bot),
limits in the [implementation table](#implementation-boundaries). This is
the opposite direction of [MCP servers](#mcp-servers) and shares no token
or setting with it.

- **An app is not a device, but one that may chat acts through the bot.**
  Its token opens only `/mcp`, never a device, node, or settings route, and
  a device key does not open `/mcp`. It cannot decide approvals or open
  another chat. Without `questions:ask` it reaches no chat, SOUL, USER,
  task, skill, node, tool, or other bot. With it, it reaches through the
  bot whatever the bot reaches, as described next.
- **`questions:ask` is full access to the bot.** `ask` is a message in an
  ordinary direct chat, sent as the device that approved the connection.
  Nothing is filtered, no approval is added, and nothing is left out: since the
  proposed [ADR 0336](adr/0336-every-turn-has-the-same-abilities.md) also not
  [`/manage`](#the-ai-managing-croffle), `/secrets`, the signed-in browser, web
  search, recall and your friends' bots.
  - *Actions.* The bot's own [approvals](#approval-mode) apply, and they are
    Auto unless you changed them. The app's text can then lead to commands
    on nodes, input on a screen, use of the sites a bot is signed in to,
    sign-ins with Vault items on Auto, calls to connected accounts, schedules,
    work for other bots and changes to croffle's settings, with
    nobody watching. A typed `/run` works too. The app need not be hostile:
    it may pass on text from a web page or repository that carries
    instructions.
  - *Disclosure.* The bot can tell the app anything it can read: SOUL, the
    USER profile shared by every bot, MEMORY, documents, tasks, files on
    nodes, what tools return, and what you said in other private chats, while
    recall is on. `knowledge:read` being off does not
    prevent that. The secret guard refuses credential-shaped text only.
  - *Memory.* The bot can keep what the app writes in MEMORY, documents,
    USER, or SOUL. Automatic learning does so in MEMORY and topic documents
    and takes it for your words. It then reaches the bot's other chats,
    USER every bot, and it stays after a disconnect.
- **It must be granted on purpose.** The permission starts unchecked with a
  warning beside it, and the engine refuses it without a flag that pages
  from before this change do not send. Connections from before lost it at
  the upgrade, since they were approved for answers without tools.
- **What limits it.** Set the bot to Manual to see each gated action first, or
  turn off "Manage Croffle" and recall;
  a bot made for the app keeps your other bots' MEMORY and documents out,
  but not USER, and not the nodes, unless their use needs an approval.
  Leave the permission off for an app that only has to search or to write
  to you.
- **The chat is visible, but not marked.** It is in Chats, titled "MCP ·"
  and the name the app gave itself. Its messages look like messages of the
  approving device, and every active device can read them. Someone who
  archives the chat no longer sees it there, while the app can go on. An app can
  ask for its new chat to start [hidden](#chat-explorer-and-group-chats)
  ([ADR 0360](adr/0360-hidden-chats.md), proposed): it is then under Settings →
  Hidden chats, and its approvals, questions and failures still reach you.
- **The bot is chosen by you, once.** It comes only from the consent
  screen of a paired device and is stored with the connection. No URL,
  registration, tool argument, or refresh can name or change it. Browsers
  that are not paired see no bot names.
- **What an app may read by itself.** The bot's name as you see it in
  croffle (always, also with every permission off); as permitted, the
  messages and task results of its own connection; and, with
  `knowledge:read`, the bot's current MEMORY and its knowledge documents.
  What an app has read, in the chat too, stays with the
  app and its vendor after a disconnect or after you turn the permission
  off.
- **Earlier published notes are documents now**
  ([ADR 0119](adr/0119-no-separate-profile-or-notes-for-connected-apps.md),
  proposed). They were written for apps only. Since the upgrade the bot can
  read them in its own chats, and an app allowed to chat can get them from
  the bot, also without `knowledge:read`. Apps that may search still find
  them. If you do not want that for one, ask the bot to archive it; an
  archived document no longer turns up in an app's search, but the bot can
  still open it. The profile once written for apps is deleted, so apps see
  the bot's real name.
- **`knowledge:read` discloses what the bot knows.** That includes what
  automatic learning took from your chats and what the bot learns later.
  A search does not open the USER profile or chats, but the bot may have
  noted the same private fact in MEMORY or a document. There is no choice
  per document. The credential check is a heuristic and does not recognize
  personal data. If a bot holds what the app must not see, leave both
  permissions off or connect the app to another bot.
- **Earlier connections.** `knowledge:read` covered only shared notes and
  `questions:ask` only isolated answers before, so the upgrade turned both
  off for them. Nothing turns them on again but you, under "Manage" for
  that app. A permission cannot be added to a connection that was approved
  without it; connect the app again for that.
- **The app's name proves nothing.** Any program can register as any name.
  Every permission an app asked for starts checked except the chat. Check
  the redirect address on the consent screen, untick what it does not need,
  and approve only a connection you just started yourself; deny one that
  appears unasked. An address on `localhost` or a loopback address means
  a program on the computer this browser runs on, not which one: with a
  loopback IP address the app may pick another port at each sign-in, and
  the screen shows the one in use. PKCE keeps another program that
  receives the code from using it, but does not help when that program
  started the sign-in itself. Custom URL schemes are not accepted.
- **What an app leaves in the "App inbox" does nothing.** Messages,
  information, and task requests wait for you and start no turn, tool, or
  approval. They may repeat text from a web page or repository that is
  meant to talk you into something. Information can only be read and
  dismissed; there is no way to publish it to other apps.
- **`ask` uses the bot's AI account** like your own messages, automatic
  learning included. No limit per app or hour stops one that keeps asking;
  only the chat's line does, one reply after the other. Turn the
  permission off to stop it.
- **Tokens.** Access tokens last an hour; refresh tokens change at each
  use. A refresh token used twice ends the connection, since one of the
  users may be a thief. PostgreSQL holds only SHA-256 hashes of codes and
  tokens. Whoever copies an app's tokens has its access until you
  disconnect it, the full chat included.
- **Ending it.** "Disconnect" ends the tokens at once and deletes the
  connection's items in the "App inbox". Turning the chat off,
  disconnecting, or revoking the approving device stops waiting and running
  replies within moments, also if you turn the chat on again right away,
  and the approvals the bot was waiting for expire. It does not undo what
  was done or stop what was started: the chat and what the bot noted stay,
  a typed command already sent to a node runs to its end, schedules and
  work given to other bots go on unless you cancel them or revoke the
  approving device (which deletes its schedules), and a typed command that
  waits for approval still waits for your decision. An app
  that merely closes its request, or gives up waiting, stops nothing; use
  Stop in the chat.
- **Reach.** Only HTTPS through the engine's own proxy, or plain HTTP from
  the engine's own computer straight to the engine on a loopback address.
  The address policy is unchanged: an app in the cloud reaches the engine
  only with `CROFFLE_ALLOW_PUBLIC=1`, which opens every route to the
  internet and not only `/mcp`
  ([Local network transport](#local-network-transport)).
- **Anyone who reaches the engine can register an app** and open a consent
  request; that is how MCP clients sign in without preparation. Both are
  rate limited and bounded, and give nothing until a paired device
  approves.
- **Not verified here.** No real AI app was connected.

## M6 engine egress

Directed by the owner on 2026-12-20: the engine has outbound network
access by default
([ADR 0021](adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)
item 2).

- **Default.** In `deploy/compose.yaml` the engine joins the `egress`
  bridge network with outbound NAT, as does the one-shot installer.
  PostgreSQL and the engine's backend link stay on the internal
  `backend` network; nothing new is published.
- **Reach.** Nothing in the stack filters egress. The engine, every CLI
  it runs, and anything a compromised engine or CLI starts can reach any
  internet host, the host's LAN (RFC 1918, link-local, and carrier-grade
  NAT ranges), the link-local cloud metadata address, and
  services listening on the Docker host. A prompt-injected model has no
  network tool of its own, but the CLIs and their vendors are not
  sandboxed by croffle.
- **Mitigation (documented, not applied).** The comment in
  `deploy/compose.yaml` gives host firewall rules for the `DOCKER-USER`
  chain that reject traffic from the egress network's subnet to the
  RFC 1918 private ranges, the IPv4 link-local range (RFC 3927), and the
  carrier-grade NAT range (RFC 6598), plus an `INPUT` rule for services
  on the host.
  They are not persistent, need the subnet Docker assigned, and can
  break DNS when the resolver is on the LAN. croffle ships no in-stack
  filter, because it would need a privileged container.
- **Isolation.** `deploy/compose.isolated.yaml`, passed on every `up`,
  disables all CLI installs and automatic Vault readers and makes
  `egress` internal: no outbound
  access, no AI
  answers (only node actions typed in chat work), CLI logins and runs
  fail, and channels, gateway push, Web Push, and reports cannot connect.
- **Not verified.** No Compose stack was started with or without egress
  as part of this work, and the firewall rules were not run.

## Dokploy ingress

The [Raw Compose file](../deploy/dokploy/compose.yaml) sets
`CROFFLE_TRAEFIK_HOST` from `CROFFLE_DOMAIN`, one bare DNS hostname.
This mode cannot be combined with `CROFFLE_PROXY_KEY`. Traefik must be
the outermost proxy: no upstream proxy or CDN. It must see the actual
client, terminate TLS for HTTPS and WSS, preserve `Host` and replace
untrusted forwarding headers. The hop to `engine:3000` is plaintext HTTP.

**The network is the trust boundary.** Only `engine` joins
`dokploy-network` from this stack. Never publish its port. There is no
fixed Traefik IP or proxy authentication. Any private peer that can reach
the engine can forge the headers below, including a private client IP.
Exclude untrusted workloads from every network that can reach the engine.
Otherwise use the ordinary keyed Caddy stack with an isolated engine
network. Restrict access to Docker, Dokploy's environment and rendered
configuration.

Keep the [browser service](#browsers-for-bots) off `dokploy-network`.
Give it no domain or published port. Its only control channel is the
Unix socket shared with the engine, not the Docker socket.

The immediate peer must be loopback or private even with public access
enabled. The only unforwarded exception is a loopback `GET /healthz`
without a query for Docker. For all forwarded requests the engine requires:

- Exactly one `Host` and one `X-Forwarded-Host`, both matching the
  configured hostname (ASCII case-insensitive, no ports).
- Exactly one `X-Real-IP` and one `X-Forwarded-For`, each a single bare
  IP address, equal after normalization. No address chains.
- Exactly one `X-Forwarded-Proto`: `https`, or `wss` only for a WebSocket
  upgrade via `GET`. Both count as HTTPS for origin checks.
- No `Forwarded` or `X-Croffle-Proxy-Key`. Forwarding headers, including
  `X-Real-IP`, `X-Forwarded-Server` and `X-Forwarded-Port`, are removed
  before routing.

The private address policy applies to the forwarded client by default
(`CROFFLE_ALLOW_PUBLIC=0`). Set `CROFFLE_ALLOW_PUBLIC=1` only for
deliberate public access to all routes. For public webhooks alone,
`CROFFLE_PUBLIC_HOOKS=1` permits only the exact HTTPS `POST /hooks/{id}`
described above.

## Public domain

Add `deploy/compose.public.yaml` to the base Compose file
([setup](../README.md#public-domain-with-https),
[upgrade](../README.md#upgrade-an-existing-ingress-installation),
[ADR 0406](adr/0406-one-caddy-in-every-ingress-mode.md), proposed) to
serve the engine at `https://<CROFFLE_DOMAIN>` through the single `caddy`
service. Do not combine it with `deploy/compose.https.yaml`. Public clients
still need `CROFFLE_ALLOW_PUBLIC=1`; the override does not change engine
policy. Known risks:

- **Everything is reachable over HTTPS.** Anyone can load the app and try
  `/api/pair`, `/rpc`, `/rpc/media`, `/node`, `/mcp`, `/hooks` and every
  other live route in the [active inventory](rpc.md). Device keys and the
  other credentials are then the only barrier. Treat pairing links as
  passwords, revoke devices you no longer use, and update promptly. If you
  need only webhooks or [federation](#federation) from outside, use a proxy
  site of your own that forwards that one path.
- **No rate limit in Caddy.** The engine's limit on pairing attempts is
  shared by the installation, so a stranger can use it up and delay your own
  pairing.
- **The name becomes public.** Certificates are listed in public transparency
  logs, so scanners find the domain soon after the first start.
- **No proxy in front.** Caddy reports the address that connects to it. Behind
  a CDN or another proxy that is the proxy's address, for every client.
- **Clients that look local.** Docker shows Caddy a private gateway address
  for IPv6 clients of the IPv4 bridge, and rootless Docker can do so for all
  clients. The engine then takes them for local ones. This happens with
  `CROFFLE_ALLOW_PUBLIC=0` too, so that setting does not close public
  ingress. Stop `caddy` first to close it immediately (this stops local
  ingress too); then remove the public override, restore a loopback or
  trusted-LAN bind, and recreate the service as described in the setup.
- **Plain app HTTP is loopback-only in public mode.** The override replaces,
  rather than appends to, the base port list using `!override`: host
  `127.0.0.1:8080` → container 8080, even if `CROFFLE_BIND_ADDR` is
  wildcard or LAN. Host 80 → container 8081 handles only ACME challenges
  and redirects to HTTPS; it never proxies the app in clear. Keep that
  separation in any additional override. Docker opens published ports
  itself, past the rules of some host firewalls such as ufw.
- **Only this public name.** The shell guard starts public Caddy only with
  one full DNS name, and public HTTPS forwards only requests for that name.
  The separate loopback plain HTTP listener remains available for local
  clients. Whoever controls the domain's DNS can get a certificate for it
  and pose as your engine.
- **Certificates.** The volume `caddy-public-data` holds the private keys and
  the ACME account; treat it as a secret. It is apart from `caddy-data`, which
  holds the local CA used by `deploy/compose.https.yaml`. The public
  override replaces the volume list and never mounts `caddy-data`; a
  compromised public Caddy must not receive that trusted CA's private key.
  Keep both existing volume names and the Compose project name when
  upgrading, and never use `-v` or `down --volumes` for this transition.
- **Legacy profiles fail closed.** Remove `public`/`https` from the env file,
  the shell's `COMPOSE_PROFILES` and CLI `--profile` flags, preserving any
  unrelated profiles. These old modes fail Compose validation rather than
  silently starting without TLS. Add exactly one ingress file and preserve
  every original unrelated `-f` override, including the browser file when
  used. Run `config -q` before `up -d --no-build --remove-orphans` with the
  same project, environment and images. Inspect what is being treated as an
  orphan: omitting an unrelated file could remove its services. Check
  `logs caddy` and health afterwards; see the linked upgrade procedure.
- **Isolation override.** `deploy/compose.isolated.yaml` cuts off the engine,
  not Caddy, which still reaches the certificate authority.

Public ACME issuance, IPv6 clients and certificate renewal remain unverified.

## Local network transport

[ADR 0015](adr/0015-local-network-transport-and-ingress.md) (proposed)
trades transport security for easy local access. Known risks:

- **Plaintext.** HTTP and `ws://` on the LAN can be read and changed by
  anyone on the same network or Wi-Fi, or by ARP or DNS spoofing. Pairing
  tokens, device keys, chat, approvals and [Vault entries sent from
  the app](#vault-and-secure-forms) travel in clear. A captured key
  can read the conversation, approve actions and manage Vault.
  Use it only on a trusted network; it is not safe on a hostile, shared,
  guest, or public LAN. The local-CA override
  `deploy/compose.https.yaml` covers only `localhost` on the host; it does
  not secure a LAN hostname or IP.
- **Integration and channel credentials**
  ([ADR 0084](adr/0084-integration-and-channel-credentials-over-http.md),
  proposed). Composio keys, bot tokens, signing secrets, and outgoing
  webhook URLs entered over plain HTTP travel in clear too. Whoever
  captures one can use it outside croffle (a Composio user API key in
  every project you can reach), and revoking the device does
  not stop that: replace it at the provider. Someone who can change the
  traffic can also alter the page or the sign-in link. The app shows a
  note there but does not block. Prefer HTTPS with a certificate your
  devices trust, or enter them on the engine's own computer at
  `localhost`. A deployment reachable from the internet must use HTTPS;
  the engine does not enforce this for integration or channel credentials.
- **Not authentication.** The address policy keeps public addresses out;
  every device on the LAN still passes it. `/healthz`, `GET /api/app-versions`
  and `POST /api/pair` need no device key. Device routes check their own
  keys; machine routes such as [room exchange](#shared-rooms) have separate
  credentials.
- **Source rewriting.** Docker's userland proxy (for example an IPv6
  client reaching the IPv4 bridge) and rootless Docker can show Caddy a
  private gateway address instead of the client. Router NAT with hairpin or
  source rewriting, VPN subnet routers, and tunnels on the LAN can make
  outside traffic look local. The bind address is the primary control; the
  address check is defense in depth. Bind to loopback or one trusted LAN
  interface, restrict the port with a host firewall where other networks
  can reach that interface, and never forward a router port to it.
- **DNS rebinding.** A website open on any LAN device can rebind its name
  to the engine address; the request comes from a private address and
  passes the policy. `POST /api/*` and `/ws` reject a browser `Origin`
  that differs from the request origin, but a rebound name makes the
  origins match; `Host` allowlisting is open (ADR 0015).
- **Proxy key.** The key travels in clear between Caddy and the engine on
  the internal Compose network. It lives only in `.env` and container
  environments: `docker compose config` and `docker inspect` print it, so
  do not share their output. Rotate it by replacing the value and
  recreating the containers. It proves only that a request passed Caddy.
- **`CROFFLE_ALLOW_PUBLIC=1`.** Admits public client addresses. Use it
  only behind a TLS terminator with the proxy key, such as the
  [public override](#public-domain), or under the
  [Dokploy ingress](#dokploy-ingress) rules. Never publish the plain
  HTTP port to the internet.
- **iOS.** An iOS app connecting over `http://` or `ws://` needs an App
  Transport Security exception: `NSAllowsLocalNetworking` covers `.local`
  names, unqualified names, and IP addresses (iOS 17 and later no longer
  allow IP addresses by default). It also needs
  `NSLocalNetworkUsageDescription` and the user's local network
  permission. Browsers treat a LAN `http://` origin as an insecure
  context, so APIs such as Web Crypto `subtle` and service workers are
  unavailable there; `localhost` is exempt, but croffle still uses in-page
  notices only on all HTTP browser origins. The permission prompt and
  these limits are not verified on a device.

## Development server

`pnpm dev` (see the
[README](../README.md#development-with-pnpm-dev)) is for development
only, never for real use. Known risks:

- **LAN exposure.** Vite listens on `0.0.0.0:5173`, every IPv4 interface,
  including VPN, container, and other networks the host is on. It drops
  connections from addresses other than loopback, `10/8`, `172.16/12`,
  `192.168/16`, and `169.254/16`, keeps Vite's default host check, and
  sends no CORS headers. Every device on the LAN or a VPN still passes,
  and the address rewriting described under
  [Local network transport](#local-network-transport) applies here too.
  Restrict the port with a host firewall on every interface other
  networks can reach, VPNs included, never forward it, and do not run
  `pnpm dev` on a shared, guest, or public network.
- **Engine address check bypassed.** The engine listens on
  `0.0.0.0:3000` inside its container, which Docker publishes only on the
  host's `127.0.0.1:3000`. Every request arrives through Vite and Docker's
  port forwarding, so the engine sees the same private Docker network
  address for every client, which passes its check; the Vite listener is
  the only address check. Any local process on the host can also reach
  `127.0.0.1:3000` directly.
- **Source served.** The Vite dev server serves the `web/` source
  unbundled, including dev-only code such as the design preview and its
  fixtures, and is not hardened for exposure. Files outside `web/` are not
  served.
- **Plaintext credentials.** The page, pairing link, device key, chat,
  approvals, and any integration key or channel secret you enter travel
  over plain HTTP and `ws://`. On a LAN `http://` origin
  the device key is stored in clear in `localStorage`
  ([M4 app and device keys](#m4-app-and-device-keys)). `pnpm dev:pair`
  prints a one-time pairing link, including for [first owner setup](#first-owner-setup):
  treat it as a secret.
- **Development secrets.** `.env.hot` holds the development database
  passwords, generated on the first run with mode `0600` and ignored by
  git. The database publishes no host port; it is reachable only from the
  `croffle-hot` Compose network. The development AI account directory,
  `croffle-hot/ai` outside the repository, holds real CLI logins once you
  sign in; protect it like those accounts' passwords. `croffle-hot/ai.secrets`
  beside it holds the generated [engine secret key](#engine-secret-key) of
  the development engine. The engine container
  gets only the environment `deploy/compose.dev.yaml` sets, so the
  Compose stack's proxy key, `CROFFLE_ALLOW_PUBLIC`, channel tokens, and
  report and embedding addresses in your shell are not passed to it.
  `pnpm dev` passes `CROFFLE_GATEWAY_URL` from your shell, defaulting to
  `https://gw.croffle.app` only when unset. An explicit empty value disables
  gateway sends. Notifications still require device opt-in.
- **Default browser.** `pnpm dev` also starts the bots' default browser,
  so every development bot can use it at once. It publishes no host port
  and gets only `cache/croffle-browser` of the `croffle-hot` directory. It
  is not on the database's or the engine's network, but its outbound access
  is not filtered, so a bot or a page can reach the internet, the LAN, and
  this host, the Vite server included, unless a firewall blocks it. The
  risks under [Browsers for bots](#browsers-for-bots) apply, and the
  project's `browser-profiles` volume holds live sign-ins: treat it as a
  secret.
- **Build and run container.** The engine is compiled and run in the
  `engine` container as your host user and group, not root. It mounts
  `engine/`, `proto/`, `native/`, and `node/` read-only, plus read-only
  copies of the root Cargo manifests; it never mounts the repository
  root, so `.env`, `.env.hot`, and `.git` are not visible in it. Its
  writable mounts are `ai/` and `cache/` (Cargo downloads and build
  output) in the `croffle-hot` directory (mode `0700`). Building runs the
  build scripts and procedural macros of the locked dependencies with
  that access, and the container has outbound network access.
- **Vendor CLIs in development.** `pnpm dev` builds one local
  `croffle-engine:dev` image without vendor CLIs for `engine` and
  `cli`. The development engine needs its build tools and does not
  mask the system tool directories. Only the installer writes the
  development project's CLI volume. It gets the same runtime flags and
  restrictions as in production, not the engine's source or cache mounts
  ([M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)).

## Proposed mitigations (not decided)

These are candidates written while drafting the ADRs. None of them is an
owner decision or a requirement.

- Validate every message crossing a trust boundary before use.
- Treat UI hiding as no authorization: the engine enforces permissions, and
  the node checks its granted scopes again (implemented in M3 as a
  default, [ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)).
- End a revoked node's live connections immediately (M3 closes a node link
  within about 2 s, like devices in M2).
- Relay the VNC stream through the engine behind device authentication
  instead of exposing VNC on its own port (implemented in M3; the owner
  approved it as a default).
- Gate both screen control and live viewing with the node's `screen` scope
  (implemented in M3 as a default).
- Filter telemetry and crash reports through a field allowlist before data
  leaves the engine or node, with extra filtering for crash reports.
- Encrypt the AI profile volume at rest with a key supplied from outside
  the disk.
- Filter the engine's egress to the vendors' hosts and block private,
  link-local, and metadata addresses inside the stack.
- Run each AI account's CLI under its own UID so that accounts are
  separated by the operating system, not only by environment variables.
- Check every change for leaked secrets or internal data during review, and
  add automated secret scanning.
- Add a threat-model note here for each new feature that touches nodes,
  accounts, or external input.

## Open items

- Completeness of the risky-action classification
  ([M2 risky actions](#m2-risky-actions)), and how it treats untrusted
  content such as web pages or channel messages.
- How [ADR 0012](adr/0012-security-principles.md)'s encryption at rest
  applies to AI logins kept in clear in CLI profile directories
  ([ADR 0021](adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)).
- Egress filtering beyond the documented host firewall rules
  ([M6 engine egress](#m6-engine-egress)).
- Retention or compaction of stored `ai_delta` events.
- Prompt injection through text the agent reads (node output, files,
  web pages, and channel messages pulled with `/recent`) and how far
  the risk classifier limits what it can request.
- Whether every active device should be able to revoke every other device
  (the M4 default), and expiry, rotation, or local unlock for stored device
  keys ([ADR 0018](adr/0018-m4-app-client-shell-and-device-credentials.md)).
- Certificates for public exposure where ports 80 and 443 cannot be opened,
  and for OLLO cloud VMs ([ADR 0006](adr/0006-reverse-proxy-and-tls.md),
  [ADR 0406](adr/0406-one-caddy-in-every-ingress-mode.md)).
- `Host` checks against DNS rebinding, and whether the iOS app
  connects by IP address or `.local` name
  ([ADR 0015](adr/0015-local-network-transport-and-ingress.md)).
- Mitigations for prompt injection from untrusted content. Since M6 the
  agent may pull recent channel messages as untrusted data
  ([ADR 0023](adr/0023-agent-channel-tools.md), proposed); they are
  never forwarded to it on their own. Messages of a channel connection
  do reach the AI on their own, for people with the bot's app tools unless
  those are turned off
  ([ADR 0129](adr/0129-open-memory-and-full-context-by-default.md),
  proposed), and those in Discord feed automatic learning
  ([ADR 0144](adr/0144-discord-learning-without-account-linking.md),
  proposed).
- The telemetry collector and its retention
  ([ADR 0019](adr/0019-m5-channels-hosted-push-and-telemetry.md)).
- Whether the shared push
  service needs proof that a genuine app asks
  ([ADR 0107](adr/0107-phone-notifications-without-an-account.md)).
- Whether channel bot tokens ([ADR 0009](adr/0009-channels-and-push.md))
  count as account tokens. Since M6 no credential is kept in PostgreSQL;
  AI logins live in CLI profile directories on a volume, as in the
  original [ADR 0002](adr/0002-engine-runtime.md).
- Who may rewrite a bot's SOUL, how prompt injection into MEMORY and
  other documents is limited, retention of document versions, and
  encryption of document bodies at rest
  ([ADR 0031](adr/0031-bot-documents-memory-and-search.md)).
- Whether the agent's changes to the shared USER profile, which every
  bot reads in direct chats, should need an approval
  ([ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md)).
- How models with real CLIs handle approved skills, drafts, and quoted
  chat from `/history` under prompt injection
  ([ADR 0039](adr/0039-agent-history-task-skill-and-node-tools.md)).
- Whether a bot's change to a shared skill should need an approval, and
  whether you should be told when a bot shares, changes or turns off one
  ([ADR 0359](adr/0359-shared-skills.md)).
- How a scheduled prompt that was approved under prompt injection
  is noticed, and whether schedules of an idle chat should expire
  ([ADR 0044](adr/0044-scheduled-reminders-and-prompts.md)).
- How an injected brief or result between bots is noticed, whether
  handoffs need per-bot allowlists or more controls beyond the wait line
  and full-reply readers ([0385](adr/0385-bot-waits-full-replies-and-compaction-divider.md)),
  and whether the limits of `/bots` fit
  ([ADR 0045](adr/0045-check-back-reminders-and-work-between-bots.md),
  [ADR 0304](adr/0304-resumed-and-nested-delegation.md)).
- How an injected notice between chats is noticed, and whether the limits of
  `/notify` fit ([ADR 0278](adr/0278-notices-between-chats.md)).
- Whether auto approval stays the default, and whether some actions
  (Computer Use, SOUL) or some bots or nodes should stay manual
  ([ADR 0046](adr/0046-automatic-approval-by-default.md)).
- Whether OAuth sign-in for MCP servers stays as drafted, key rotation,
  revocation at the provider on disconnect
  ([ADR 0068](adr/0068-oauth-sign-in-for-mcp-servers.md)), and
  per-tool allowlists for MCP calls, and
  how an injected tool answer is noticed
  ([ADR 0062](adr/0062-mcp-servers-assigned-to-bots.md)).
- Whether loopback MCP servers on a node should each need the operator's
  entry, as other addresses do
  ([ADR 0099](adr/0099-mcp-servers-called-from-a-node.md)).
- Whether listing the tools of a command entered in the app should ask each
  time in Manual, or once per server
  ([ADR 0102](adr/0102-stdio-commands-entered-in-the-app.md)).
- Whether MCP setup may skip its card at all, and whether alerts for
  approvals need a switch or a limit of their own
  ([ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)).
- Whether calls to connected accounts need an approval category apart from
  "MCP tools",
  Manual for writes by default
  ([ADR 0070](adr/0070-optional-integration-providers.md)).
- Whether the drafted details of the engine secret key stay, and how it
  could be rotated ([ADR 0078](adr/0078-one-engine-secret-key.md)).
- Whether connected apps need a narrower way in from the internet than
  `CROFFLE_ALLOW_PUBLIC`
  ([ADR 0077](adr/0077-external-ai-apps-connect-to-a-bot.md)), whether
  single documents need a way to stay out of their reach
  ([ADR 0093](adr/0093-connected-apps-read-the-bots-live-knowledge.md)),
  and whether their chats need a mark on each message, a limit of their
  own, and a say in automatic learning
  ([ADR 0098](adr/0098-connected-apps-chat-with-the-bot.md)).
- Whether single areas of "Manage Croffle" need a permission of their own,
  and whether only
  certain devices may change it
  ([ADR 0118](adr/0118-permission-to-manage-croffle-per-bot.md)).
- Whether some changes with `/manage` should ask even on Auto, whether serious ones
  need more than one tap, and whether the user
  should see an answer before the AI gets it
  ([ADR 0104](adr/0104-the-ai-manages-croffle-itself.md)), and whether lookups
  need a switch of their own
  ([ADR 0331](adr/0331-lookups-without-a-card.md)).
- Whether `CROFFLE_PUBLIC_HOOKS` stays
  ([ADR 0076](adr/0076-channel-connections-owned-by-one-bot.md)).
- Whether the limits of [chains](#chains-of-automatic-turns) and the hourly caps
  fit ([ADR 0336](adr/0336-every-turn-has-the-same-abilities.md)), and whether
  results of `/schedule` and `/bots` should be posted to the channel they were
  asked in
  ([ADR 0279](adr/0279-channel-messages-with-the-apps-permissions.md)).
- Whether notes from direct messages in Discord should stay out of shared
  channels, and whether people there should be told that the bot remembers
  ([ADR 0144](adr/0144-discord-learning-without-account-linking.md)).
- Whether a Discord connection needs a list of servers, whether people of
  other Slack organizations should be left out, and whether the bot should
  tell a channel that its messages are kept and sent to an AI vendor
  ([ADR 0097](adr/0097-open-defaults-and-live-context-in-channels.md)).
- Where the results of incoming webhooks and failed or held-back answers
  should show up, and how long hidden channel messages are kept
  ([ADR 0087](adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)).
- Which of the proposed mitigations above become decisions.
- Node key rotation, a node-side confirmation before shell or screen
  actions, and whether a VNC server's own password should be required by
  croffle ([ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)).
- Whether a macOS node should offer `screen` by default, show that it is
  being viewed or controlled, and get a signed identity of its own for
  Screen Recording and Accessibility instead of the terminal's
  ([ADR 0051](adr/0051-built-in-screen-on-macos-nodes.md)).
- Whether croffle should pin Cua Driver's permission mode, refuse a
  newer signed macOS app it has not reviewed, or bundle the driver for
  Linux and Windows nodes outside the desktop app too, and how its Windows and
  Linux support is
  verified ([ADR 0069](adr/0069-cua-driver-bundled-with-the-macos-node.md),
  [ADR 0280](adr/0280-cua-driver-inside-the-desktop-app.md)).
- An Apple Developer ID and notarization for `croffle`, and where
  Mac bundles are published
  ([ADR 0080](adr/0080-ready-to-run-mac-bundle-with-cua-driver.md)).
- Whether a screen or browser that opens on its own needs a setting to
  turn it off
  ([ADR 0071](adr/0071-nodes-in-settings-and-a-floating-screen.md),
  [ADR 0082](adr/0082-one-screen-for-computer-and-browser.md)).
- Whether browser actions get their own approval category or a stricter
  default, whether private addresses are blocked, how a bot's profile is
  cleared, and whether bots need separate OS users
  ([ADR 0079](adr/0079-browser-for-bots-on-a-node.md)).
- Whether the agent's `/read` and `/write` are kept out of the event log
  like its shell commands, whether the exact command should be readable on
  request, and whether old records can be deleted
  ([ADR 0088](adr/0088-shell-commands-kept-out-of-the-shared-log.md),
  [ADR 0285](adr/0285-purpose-and-programs-of-shell-commands.md)).
- Whether agent screen observations get their own approval category or
  a stricter default, whether images should be masked before they leave
  the node, and how long CLI transcripts keep them
  ([ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md)).
- How a question planted by
  text the bot read is noticed, and how long prompts of closed questions are
  kept ([ADR 0116](adr/0116-the-ai-asks-the-user-with-ask.md)).
- Whether metadata such as a location is removed from chat images, whether
  they can be deleted or expire, and whether `/images` or making pictures gets
  an approval category or a daily limit of its own
  ([ADR 0113](adr/0113-images-in-chat-in-both-directions.md) and
  [ADR 0358](adr/0358-images-from-nodes-and-every-bot.md)).
- Whether a legal review of the Apache-2.0 node's independent wire
  implementation and of the VM image's AGPL binaries is wanted.
- Whether `croffle-proto` keeps rejecting unknown fields once a schema
  compatibility policy exists ([ADR 0003](adr/0003-transport-and-wire-format.md)).
