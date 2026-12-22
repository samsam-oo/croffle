# Security notes and threat model

- Status: living skeleton
- Date: 2026-12-20

Only the M1 skeleton, the M2 engine core, the M3 self-hosted node, the M4
app, the M5 services, and the M6 AI rework described under
[Implementation boundaries](#implementation-boundaries) exist; rules and
mitigations not listed there are not implemented. This document records the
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

## Assets

| Asset | Why it matters |
|---|---|
| AI account logins (Claude Code, Codex) | Grant access to paid accounts; written by each CLI into its account's profile directory on the AI volume, never into the database. |
| AI sign-in URLs and codes | Let whoever completes them attach a vendor account to the engine; shown only to the device that started the login, never stored. |
| AI account metadata | Provider, labels, status, and an optional account label that may be an e-mail address. |
| Pairing tokens | Allow a new device or node to join the engine. |
| Device keys | Long-lived credentials of paired devices and nodes. |
| Node access | Shell, file, and screen control of real computers. |
| Bot sessions and screens | May show private data, logged-in websites, and personal files. |
| Browser profiles | Cookies and sign-ins of every site a bot's browser is signed in to, in the browser node's profile directory. |
| Event log and chat history | Contain conversations, memory, and tool output. |
| Bot documents | Each bot's SOUL (identity), MEMORY, and knowledge documents with their versions, and the one USER profile shared by every bot ([ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md), proposed); stored in clear in PostgreSQL and given to the bot's AI vendor as context; MEMORY and USER also to its answers in Discord and Slack where turned on ([ADR 0089](adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md), proposed); in a group chat, a bounded excerpt of each other member's SOUL also goes to the vendor of the bot that alone answers a message ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md), proposed). |
| Channel credentials | Bot tokens for Slack, Discord, and Telegram, webhook signing secrets, and outgoing webhook URLs, which alone let their holder post. |

## Trust boundaries and key threats

| Boundary | Key threats |
|---|---|
| Local network ↔ Caddy ↔ engine | Plaintext HTTP and `ws://` read or changed by anyone on the LAN; forged `X-Forwarded-For`; requests that reach the engine around Caddy; outside traffic that looks local through NAT, VPNs, or tunnels; DNS rebinding from a website open on a LAN device. See [Local network transport](#local-network-transport). |
| App / browser ↔ engine | Stolen or brute-forced pairing tokens; replay of a used token; stolen device key; session hijacking; unauthenticated access to the exposed engine port; malicious input reaching the engine. |
| Node → engine (outbound connection) | Rogue node pairing with an engine; impersonation of an approved node; a node exceeding its approved scopes; a compromised engine abusing node access. |
| Engine ↔ embedding service | Document and query text read by a compromised or swapped embedding container or model; other containers on the internal network querying it; a tampered model or pgvector source at build time. See [Bot documents](#bot-documents). |
| Engine ↔ AI CLIs | Leakage of CLI login files from the volume, a backup, or a copy of it; credentials or sign-in links in CLI output reaching events, the database, or logs; one account's CLI reading another account's profile; prompt injection from anything the model reads leading to tool calls that act on nodes; a compromised or updated CLI acting with the engine's network access. |
| Engine → network (default egress) | The engine and the CLIs reach the host's LAN, cloud metadata addresses, and any internet host; a compromised engine or CLI has the same reach. See [M6 engine egress](#m6-engine-egress). |
| Engine ↔ MCP servers and their authorization servers | A server's operator receiving tool arguments; a malicious server or authorization server steering discovery to private addresses, to another issuer, or to another resource; a sign-in code or `state` leaked or replayed through the callback; OAuth tokens read from the `ai-profiles` volume together with the [engine secret key](#engine-secret-key); a token echoed into model context, events, or logs. See [MCP servers](#mcp-servers). |
| Engine ↔ channels | Spoofed incoming events; leaked channel bot tokens; untrusted message content treated as instructions; an outsider making a bot act, spend its AI account, or reveal private memory; a bot posting where it was not allowed to. See [Channel connections](#channel-connections). |
| Webhook senders → engine | Forged, replayed, oversized, or flooding deliveries; instructions hidden in a genuine payload; one route opened to the internet being used to reach others. See [Channel connections](#channel-connections). |
| Connected AI apps → engine | An app posing as another in its name; a consent request the user did not start; a stolen or replayed code or token; an app reaching another bot, private context, or more permissions than approved; untrusted text acted on as a command; endless registrations or questions. See [Connected apps](#connected-apps). |
| Engine ↔ OLLO push server | Sending message content or secrets in push payloads; misuse of the optional OLLO account link. |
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
  proposed), integration API keys, and the secrets of channel connections
  are encrypted at rest under that key and kept out of PostgreSQL: each
  is one AES-256-GCM file on the `ai-profiles` volume (in `mcp-oauth/`,
  `integrations/`, or `channels/` of the AI home, directories `0700`,
  files `0600`). PostgreSQL holds only non-secret metadata and the
  SHA-256 of a sign-in's `state`.
- AI login goes through the vendor CLI itself; credentials are never
  imported (owner direction, 2026-12-20). The sign-in URL or code may be
  shown to the user but is never persisted.

### Pairing and devices

- Pairing tokens have at least 128 bits of randomness, are single-use, have a
  short TTL, are stored only as hashes, and pairing attempts are rate limited.
- A pairing request names the kind it expects; a token of the other kind is
  refused like an invalid one and is not spent
  ([ADR 0020](adr/0020-pairing-request-expected-kind.md), proposed).
- After pairing, each device receives its own key. Devices can be revoked from
  the app.
- Device keys survive a browser or app restart (owner clarification,
  2026-12-19): on the web encrypted under a non-extractable Web Crypto key
  in IndexedDB when available, otherwise in `localStorage`; in the native
  app only in the OS keychain, failing closed. Besides the non-secret
  theme choice (`croffle.theme`,
  [ADR 0033](adr/0033-remember-theme-on-this-device.md), proposed) and
  chat list's width (`croffle.pane-widths`,
  [ADR 0043](adr/0043-resizable-workspace-panes.md), proposed),
  nothing else, and no chat, is persisted. This gives no protection
  against same-origin script or a
  plain-HTTP attacker
  ([ADR 0007](adr/0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys)).
- Nodes pair the same way and must be approved in the app with explicit
  per-node scopes (shell, files, screen, browser).
- Permissions are open by default inside a paired engine; risky actions
  require approval. The owner directed on 2026-12-19 that approval follows
  a risk classification, not every shell command or write, and that any
  active device may decide; the classification itself is a proposed
  default ([M2 risky actions](#m2-risky-actions)). On 2026-12-20 the
  owner directed that the approval system stays but everything is
  allowed by default; risky actions then required approval only with
  `CROFFLE_APPROVAL_MODE=manual` (proposed
  [ADR 0046](adr/0046-automatic-approval-by-default.md)). The same day
  the owner directed that this be configurable per bot: now only where
  the bot's own approval for that category is Manual, the variable
  being the fallback for bots without approval settings
  ([Approval mode](#approval-mode), proposed
  [ADR 0053](adr/0053-approval-settings-per-bot.md)).
- One engine holds one shared roster and event log: every active device
  sees every bot, session, and event, and each bot's conversation is the
  same on every device (owner direction, 2026-12-19).

### Telemetry

- Telemetry and crash reports are on by default, and the user is asked at
  first start with an explicit opt-out.
- Reports never contain secrets, tokens, keys, or user content (chat
  messages, screen contents, files, command output).

## Implementation boundaries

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
browsers under [Browser node](#browser-node), app and device key
risks under [M4 app and device keys](#m4-app-and-device-keys),
channel, OLLO, and telemetry risks under [M5 services](#m5-services),
AI risks under [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts),
document and memory risks under [Bot documents](#bot-documents), chat
and group chat risks under
[Chat explorer and group chats](#chat-explorer-and-group-chats), MCP
server risks under [MCP servers](#mcp-servers), risks of AI apps that
connect to a bot under [Connected apps](#connected-apps), and
network risks under [M6 engine egress](#m6-engine-egress).

| Surface | Behavior |
|---|---|
| Engine ingress | Before routing, the client address must be loopback, private IPv4 (the three RFC 1918 ranges), link-local (IPv4 RFC 3927, IPv6 `fe80::/10`), or IPv6 ULA (`fc00::/7`); IPv4-mapped IPv6 is checked as IPv4. Unspecified, multicast, and broadcast addresses are always rejected. With `CROFFLE_PROXY_KEY`, non-loopback peers must send exactly one matching `X-Croffle-Proxy-Key` (constant-time compare) and exactly one `X-Forwarded-For` holding one bare IP; peer and client both pass the policy. Without a key, any `X-Croffle-Proxy-Key` or `X-Forwarded-For` is rejected. `Forwarded` and `X-Real-IP` are always rejected. A loopback request without proof or `X-Forwarded-For` is allowed (health check). Every rejection is the same `403` `{"error":"forbidden"}`. Proxy headers are stripped after admission. |
| Engine HTTP | `GET`/`HEAD /healthz`: `200` when a database check succeeds within 2 s, otherwise `503` without error details. `POST /api/pair`, `GET`/`POST /api/bots`, `GET /ws`, `GET /api/nodes`, `POST /api/nodes/pair`, `POST /api/nodes/{id}/scopes`, `POST /api/nodes/{id}/name`, `GET /api/nodes/{id}/screen`, `GET /api/nodes/{id}/browser/{bot}`, `GET /api/devices`, `POST /api/devices/{id}/revoke`, `GET`/`POST /api/telemetry`, `POST /api/telemetry/report`, `GET /api/hosted`, `POST /api/hosted/login`, `POST /api/hosted/logout`, `GET /api/ai`, `POST /api/ai/accounts`, `POST /api/ai/settings`, `GET`/`POST /api/ai/helper`, `POST /api/ai/models`, `POST /api/ai/login`, `POST /api/ai/rename`, `POST /api/ai/remove`, `POST /api/ai/cancel`, `POST /api/documents`, `GET`/`POST /api/chat/tree`, `GET`/`POST /api/mcp` and `GET`/`POST /api/mcp/oauth` (see MCP servers and MCP OAuth sign-in), `GET /api/mcp/oauth/callback` and the fixed pages `GET /mcp/oauth/connected` and `/mcp/oauth/failed` (no device key; see MCP OAuth sign-in), the node link `GET /node`, and, when the web UI is loaded, `GET`/`HEAD` of `/`, the app's page paths, and `/assets/{name}` (see Engine web UI) are described below. Only the `POST` routes accept a body: `application/json` (else `415`), at most 1 KiB (else `413`; `POST /api/ai/settings` up to 128 KiB, see AI settings, and `POST /api/chat/tree` up to 4 KiB, see Chat tree), unknown fields rejected. On `POST /api/*`, `GET /ws`, `GET /api/nodes/{id}/screen`, and `GET /api/nodes/{id}/browser/{bot}`, an `Origin`, when present, must equal the request origin (scheme `http`, or `https` when Caddy with a valid proxy key sends `X-Forwarded-Proto: https`; `Host` authority, default ports normalized), else `403`; an absent `Origin` (non-browser client) is allowed. API errors are `{"error":"<code>"}` with `400`, `401`, `403`, `409`, `429`, or `503`. Everything else gets a fixed JSON error (`400` query string, `404`, `405`, `413` body, `414` URI over 2 KiB, `431` over 64 headers or 16 KiB head, `503` after 10 s, 90 s for `POST /api/chat/tree`). HTTP/1.1 only, 10 s header-read timeout, at most 512 connections. No CORS headers; `nosniff` and `no-referrer` on every response, and `no-store` plus a `default-src 'none'; frame-ancestors 'none'` CSP on every response except where the web UI sets its own (see Engine web UI). No debug endpoints. |
| Engine web UI | `CROFFLE_WEB_ROOT` (at most 4096 bytes) names the built UI; unset means `web/dist` relative to the working directory, and the engine runs without UI when that directory does not exist, while a configured root that cannot be loaded stops startup. At startup the engine reads `index.html` and the regular files directly inside `assets/` into memory: names of ASCII letters, digits, `_`, `-`, and `.` (not leading, no `..`, at most 128 bytes) with a known media type (JavaScript, CSS, WOFF/WOFF2, SVG, PNG, JPEG, WebP, AVIF, GIF, ICO); directories, symbolic links, hidden and other files are skipped; at most 16 MiB per file, 64 MiB in total, and 1024 assets. Requests never touch the file system: `GET`/`HEAD` serves the same document at `/` and at the app's page paths only (`/chats`, `/chats/new`, `/chats/<id>`, `/chats/<id>/messages/<cursor>`, `/settings`, `/settings/<page>`, `/settings/bot-settings/<id>`; IDs and cursors are positive decimals without leading zeros, IDs up to 9007199254740991 and cursors up to 9223372036854775807, a page name is lowercase ASCII words joined by single hyphens, at most 32 bytes), and `/assets/{name}` an exact loaded name, all without a query string (else `400`); every other path, including other shapes such as `/chats/0` or a trailing slash and unknown `/api/` routes, stays a JSON `404`, with no general fallback document. Only the shape is checked: the answer never tells whether a chat, message, bot, or page exists. The document has the CSP `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self' ipc: http://ipc.localhost; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'` (no inline script or style, no third-party origin; `ipc:` and `http://ipc.localhost` are the Tauri IPC endpoints), `no-store`, and `Cross-Origin-Opener-Policy: same-origin`; assets get `Cache-Control: public, max-age=31536000, immutable`; both get `Cross-Origin-Resource-Policy: same-origin`. Load errors name neither paths nor contents. The app declares the visible viewport's height and offset as CSS lengths in one style sheet it constructs (`document.adoptedStyleSheets`; proposed [ADR 0059](adr/0059-phone-chat-in-the-visible-screen.md)), not as inline style, and the CSP is unchanged; that every browser engine allows this under `style-src 'self'` is not verified, and without adoptable sheets the layout falls back to `100dvh`. |
| Pairing and device keys | `croffle-engine pair <device\|node> <base-url>` prints `<origin>/#pair=<token>` on stdout only. The base URL must be `http(s)://host[:port]` without credentials, path, query, or fragment; plain `http` only for `localhost` or loopback, private, link-local, or ULA IP literals. Tokens: 32 random bytes (64 lowercase hex), single-use, 5-minute TTL by the database clock, bound to their kind, stored only as SHA-256. `POST /api/pair` takes exactly `{"token","kind":"device"\|"node"}`, with `kind` mandatory and no other value accepted (proposed [ADR 0020](adr/0020-pairing-request-expected-kind.md)), and returns `{"id","key","kind"}`; the key (32 random bytes, hex) is shown once and stored only as SHA-256. The token is redeemed only when its kind equals the requested one, in the same statement that deletes it and creates the credential; a token of the other kind gets the same `401` `unauthorized` as an unknown, used, or expired one, stays unused, and creates nothing. Every redemption attempt, including malformed and wrong-kind tokens, counts against fixed 60 s windows in PostgreSQL: 10 per source (IPv4 address or IPv6 /64) and 100 in total, then `limited` without touching the token. Keys are checked against the database on every use: unknown or revoked → `unauthorized`, wrong kind → `forbidden`. A node starts pending, with no scopes, until it is granted some (see Node grants). `POST /api/nodes/pair` with exactly `{}` from an active device (node keys `403`) returns `{"token"}` (no-store), a node-kind token with the same format, lifetime, and hashing; at most 5 unexpired node tokens may exist when the app asks (tokens from the CLI count but are not limited), else `429` `limited`; the token is neither logged nor put into an event ([ADR 0022](adr/0022-node-onboarding.md), proposed). |
| Operator CLI | `croffle-engine devices` prints `id kind active` per active device or node, oldest first, no keys; revoked ones no longer exist and are never listed. `croffle-engine revoke <id>` deletes that device or node (idempotent: a number already removed succeeds again; a number never issued fails) ([ADR 0042](adr/0042-device-list-details.md), proposed); `croffle-engine grant <id> <shell,files,screen,browser\|none>` sets the scopes of an active node (distinct lowercase names, comma-separated; `none` withdraws all; any other ID fails with `invalid`). There is no credential import (removed in M6); AI accounts log in through the app. Every command needs `DATABASE_URL`, applies migrations first, and exits `0`, `1` (failure), or `2` (usage). The CLI talks to the database directly and is trusted. Devices list and revoke through the app routes below (Device management). |
| Device management | `GET /api/devices` returns the active devices and nodes only, oldest first, as `[{"id","kind":"device"\|"node","paired_at","last_ip","client","last_connected_at","name","hostname"}]`, never with key material ([ADR 0042](adr/0042-device-list-details.md), proposed; `name` and `hostname` are a node's names, `null` for devices, see Node names): times are Unix epoch milliseconds (`paired_at` always set, `last_connected_at` `null` until a connection is recorded), `last_ip` a full address string or `null`, `client` a fixed label or `null`. Active means the key is accepted, not that the device or node is connected now. A successful pairing stores the ingress-admitted client address (the forwarded one in trusted-proxy mode, IPv4-mapped IPv6 as IPv4, not the rate limit's `/64`) and, for a device, the label; a successful authenticated `/ws` device connection or `/node` node connection replaces both and sets `last_connected_at`. Refused or failed authentication, the screen relay, other API calls, and socket messages write nothing; rows from before migration `0022` stay `null` until their next such connection. The label comes from the `User-Agent` header through a fixed allowlist, "<Browser> on <OS>" (Edge, Opera, Samsung Internet, Firefox, Chrome, Safari; iPhone, iPad, Android, ChromeOS, Windows, macOS, Linux), or one of the two alone; otherwise, and for nodes, `null`. The raw header is never stored, logged, or returned. Each value is overwritten in place and deleted with the row; there is no history, event, or log line for it. `POST /api/devices/{id}/revoke` with exactly the body `{}` deletes that device or node (the caller itself included) from `croffle.devices`, with its key hash, details, and a node's grant, and answers `200` `{"id"}`; repeating it, or revoking a number removed earlier, gives the same answer, and a malformed ID or a number never issued is `invalid`. History keeps the removed number in `croffle.actors` (see Engine database); nothing else about the device, nor when or by whom it was revoked, is kept. Both need `Authorization: Bearer <key>` of an active device (a node key gets `403`) and follow the JSON and `Origin` rules above. Live connections of a revoked key close at their next check (about 2 s), and the key is then refused like any unknown key. Any active device may revoke any device or node, the same trust as approvals and grants. |
| Shared conversation | One bot and session roster and one event log per engine; every active device sees all of it except channel messages (see Channel messages). Since migration `0026` a bot may have many chats (sessions) and a group chat is one session shared by its members ([ADR 0047](adr/0047-chat-explorer-and-group-chats.md), proposed; see Chat tree and Group chats); `GET /api/bots` still lists one `session_id` per bot, its primary chat, and channel intake uses the default bot's primary chat. `GET /api/bots` returns `[{"id","name","session_id"}]` (creating the default bot and session once) and `POST /api/bots` `{"name"}` returns `201` `{"session_id"}`; both need `Authorization: Bearer <key>` of a device (a node key gets `403`). Bot names are 1 to 64 characters without control characters; at most 64 bots (else `limited`). One AI turn at a time per session, held by a 65-minute database lease; turns of different bots and sessions run concurrently. A `SendChat` for a busy session is queued in the engine's memory, first in, first out, at most 8 socket messages per session with the running one, across all devices (else `limited`, nothing stored), and runs as a later turn; plain chat stores its `user` event at once, after the earlier message's `user` and `ai_started`, and a node action is stored only when reached, through the same risk and approval checks. Queued messages are dropped on an engine restart, and one whose device is revoked before its turn runs nothing more (its sender, if connected, gets `unauthorized`); either way its stored `user` stays unanswered. Other senders (no socket) still get `conflict` while a turn runs, as does a queued message that reaches a lease held outside the queue ([ADR 0037](adr/0037-send-during-a-reply-and-paged-history.md)). A turn appends `ai_started` (empty text, or for a queued message or a group message whose answering bots were selected the decimal cursor of its stored `user` event, same session, bot, and actor, except that a selected group member's names that event under its own bot, and a group member asked by another member names the user's event under its own bot (see Group chats); its cursor is the turn and is stored on the session), `ai_tool` events for CLI tool calls (each run of reply text before one preceded by `ai_boundary`, see Event log), `ai_fallback` before each further account, coalesced `ai_delta` events of at most 16 KiB, and then either `assistant_part` events plus one `assistant` event whose texts together are the full reply, or `ai_cancelled` (empty) or `ai_failed` (a fault code: `unavailable`, `interrupted` for a turn an earlier engine process left open, `unauthorized`, `limited`, `invalid` for credential-shaped CLI text, rarely `conflict` or `forbidden`). Output beyond 4 MiB fails the turn with `limited`, without truncation; a turn lasts at most 61 minutes. `POST /api/ai/cancel` `{"session_id","turn"}` → `{"ok":true}` from any active device marks the running turn cancelled (`409` when `turn` is not the session's running turn); the turn checks for cancellation and for revocation of its device every 250 ms, kills the CLI, and ends with `ai_cancelled` or `ai_failed` `unauthorized` (no reply stored); a cancellation recorded before the end wins over a finished reply. At startup every open turn fails with `interrupted` (`unavailable` before [ADR 0048](adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md), proposed; no tool call runs again), its pending CLI approvals are denied as `expired`, and its lease is freed; a turn left open by a dropped run is closed the same way, but with `unavailable`, when its session's next message arrives. Every stored event carries `actor_id`, set by the engine from the authenticated device. |
| Chat tree | `GET /api/chat/tree` and `POST /api/chat/tree` ([ADR 0047](adr/0047-chat-explorer-and-group-chats.md), proposed) need `Authorization: Bearer <key>` of an active device (none, unknown, or revoked → `401` `unauthorized`; node key → `403` `forbidden`). `GET` returns `{"folders":[{"id","title","archived"}],"chats":[{"id","bot_id","members","title","folder_id","pinned","archived","activity"}],"order":[{"kind":"chat"\|"folder","id"}]}` (since [ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md), proposed: folders belong to no bot, and `order` holds every chat and folder once, those placed by hand after newer ones) with IDs and `activity` (the cursor of the chat's newest event other than its creation and channel messages, or 0) as JSON numbers, and no primary flag; `members` is empty for a direct chat and lists every bot of a group chat, the lead included, and nothing else marks or links group chats; a chat whose title is still "New chat" is listed under the start of its first user message. `POST` takes one of `{"op":"chat","bot_id","members","title","folder_id"}` (a new, independent chat each time, also with the same members as another), `{"op":"folder","title"}`, `{"op":"rename","kind","id","title"}` (`kind` `chat` or `folder`), `{"op":"move","kind":"chat","id","folder_id"}`, `{"op":"reorder","kind","id","target_kind","target_id","after"}`, `{"op":"pin","id","pinned"}`, `{"op":"archive","kind","id","archived"}` (`kind` `chat` or `folder`), `{"op":"organize"}`, or `{"op":"undo_organize","id"}` (see Chat titles and Organize), JSON of at most 4 KiB, and answers `{"id"}`; it may take up to 90 s, because `organize` waits for the helper model. Titles are 1 to 80 characters after trimming, without control characters, and pass the secret guard; folders never nest and hold chats of any bots; members are empty or 2 to 64 distinct existing bots including the lead (`bot_id`) and never change. A bad title, member list, or field, an unknown ID, or an item placed next to itself is `400` `invalid`; more than 4096 listed chats or 1024 folders is `429` `limited`. Chats made only for a channel are not part of the tree (see Channel messages). Each change appends a `chat_tree` event with bot, session, and approval `0`, empty text, and the device as actor; titles never enter the event log or logs. Archiving is a flag that hides an item (and, in the app, what is below an archived folder); it deletes nothing, and archived chats stay readable and writable. Any active device may read and change the whole tree. A chat created with the title "New chat" (after trimming) is named once by the helper model; any `rename` of a chat by a device ends that, whatever the new title. A folder groups chats for display only: it changes no chat's bots, context, or history. |
| Chat titles and Organize | [ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md) (proposed). No agent action names or files chats: the former `/chat` ([ADR 0055](adr/0055-new-chats-open-at-once-and-the-ai-names-them.md)) is removed. **Titles:** when the first `user` message of a chat created as "New chat", direct or group, is stored, a helper run (Helper model row) gets that message once, without a group's leading mentions, at most 4000 bytes, quoted as JSON data; a node action is never sent. The answer must be one line that follows the rename rules (1 to 80 characters after trimming, no control characters, the secret guard) and is not "New chat" in any ASCII letter case. It is stored only while the chat's `auto_title` is still set and the sending device is active, so a model never overwrites a title a device chose; a failure is not retried. **Organize:** `{"op":"organize"}` considers at most 150 chats in no folder that are not pinned, archived, or ever moved by hand, not titled "General" (in any letter case), and not an unused primary chat: first those with a saved title, then those still titled "New chat" under the excerpt of the first message that the chat list shows, each by newest activity. Empty "New chat"s, excerpts that start with `/` or `@`, and text the secret guard refuses are left out. The helper gets fixed instructions and only the numbered saved titles, never an excerpt, message, chat ID, bot name, or folder; with fewer than two saved titles it does not run and needs no account. An answer with an unknown or repeated number, a bad title, or anything but the JSON is refused whole (`503` `unavailable`); without a signed-in helper account it is `409` `conflict`; either way nothing is filed. After a valid answer, also an empty one, or when the helper did not run, the engine groups chats not yet assigned that share a telling word, excerpts included, without sending anything anywhere; such a folder is named only from text the chat list already shows. When nothing is filed the answer is ID 0. Chats changed meanwhile stay where they are; the device is checked again before the change commits. `{"op":"undo_organize","id"}` undoes only the last one, once, within one hour, whole or not at all, else `409` `conflict`. Success appends one `chat_tree` event (the device as actor, empty text); no title enters events or logs. |
| Helper model | [ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md) (proposed). `GET /api/ai/helper` → `{"account_id":number\|null,"model"}`; `POST /api/ai/helper` with exactly that body stores and answers it (active device key; a node key `403`). `null` with `""` is Automatic; `""` with an account is its CLI's default model. An unknown account, a model without an account, or a malformed model is `400` `invalid`; an account that is not signed in `409` `conflict`. Automatic tries the first signed-in Codex account whose CLI reports a Luna model, then every signed-in account in ID order with its CLI's default, moving on only while nothing was produced. A chosen account runs alone and is never replaced, also after it signed out or was removed; helper runs then fail until another choice is saved. Runs are one-shot like Capture: no tool, no channel helper, no SOUL, MEMORY, or USER, and no stored provider session, at most 3 at a time and 80 s each, waiting included; a credential-shaped answer is refused. |
| Group chats | A group chat ([ADR 0047](adr/0047-chat-explorer-and-group-chats.md), proposed) is answered by its lead unless the message, after leading whitespace, starts with `@Name` (case-sensitive, longest member name) or `@#<id>`, followed by whitespace or the end, naming one member, or with several such mentions or `@all` (exactly lowercase: every member, lead first; a member named `all` only by ID), deduplicated in order ([ADR 0064](adr/0064-several-group-members-answering-at-once.md), proposed); an unknown, ambiguous, or non-member mention anywhere in that prefix is `invalid` and stores nothing, and a later `@` addresses nobody by itself. The app only offers members for a leading `@` and holds back a message whose mention names none; that is a convenience, and the engine check stays the boundary. The text is stored and sent as typed, once. Its `user` event carries the (first) addressed bot's `bot_id`, and every reply event its own bot's. If the finished `assistant` reply of a turn answering that message starts, after whitespace, with such a mention of exactly one other member followed by whitespace and non-blank text ([ADR 0054](adr/0054-one-visible-question-between-group-members.md), proposed), that member gets exactly one more turn in the same group for the same device, with the user's message as typed as its prompt and the question as the newest transcript entry; its `ai_started` text is the decimal cursor of the user's `user` event, also when the first turn answered at once, while its events carry its own `bot_id`; the engine decides that follow-up while running the first turn, never from stored events (since ADR 0064 a differing `bot_id` also marks the members of a batch). No new event, `user` event, or wire field is written. The asked member's reply never starts another turn; a mention of the replying bot itself, a non-member, an ambiguous name, or with nothing after it, a mention later in the reply, and failed or cancelled turns start nothing and are not errors. Since ADR 0064 such a reply may name several members or `@all` (the replying bot skipped), who all answer, but only the reply to a message that one bot alone answers (the lead or one mentioned member) is checked, and no reply of a batch asks further. **Room call** ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md), proposed; reference in [documents.md](documents.md#agent-tool-room)): the turn of that same bot, and no other, may name members with the agent's `/room call <id> …` or `/room call all`, without text and without an approval; the engine checks each at once (a member of this group, not the caller) or refuses the whole call. The called members, joined with those a leading mention asks and each once, start as that one follow-up batch only after the caller's non-empty reply is stored, for the same device while it is active, and can neither call nor ask. The calls are kept in the engine's memory for the running turn and never read from text or stored events. They are logged as `ai_tool` `/room call <id> …` and `result` `ok`, or, refused, as `ai_tool` `/room call` and `error` `invalid` or `forbidden`. One reply at a time per group through the usual lease and queue of at most 8, where several addressed or asked members answer concurrently as one batch: one `ai_started` per member in one transaction, all naming the same `user` event, at most one live turn per bot, the others beside `ai_turn` in `sessions.parallel_turns` (migration `0031`), each with its own time limit and ending; Stop sets the session's one cancellation flag and stops the whole batch, and queued messages wait for all of it. Paged history as in a direct chat. Since [ADR 0063](adr/0063-group-chat-bots-with-direct-chat-tools.md) (proposed) a group message is parsed as in a direct chat after removing only a leading mention: typed `/run`, `/read`, `/write`, and `/computer` are node actions of the addressed bot (the lead, or the mentioned member) under that bot's approval policy, the stored text keeps the mention, and a `ChatModel` choice is checked against the addressed bot's steps as in a direct chat. With more than one addressed member, a typed node command or a `ChatModel` choice is `invalid` (ADR 0064), never run once per bot, and each member answers on its own saved steps. Each turn runs in a fresh CLI session (never stored or resumed) on the answering bot's own steps with fallback, given a `<croffle-group>` block: that bot's name and SOUL, the members' numbers and names, for a turn that may call others (ADR 0085) also a bounded excerpt of each other member's SOUL, and up to the 40 newest user messages and finished replies before the current message (no deltas, tool output, approvals, channel text, failed, cancelled, or later queued messages), each clipped to 2000 bytes, at most 24 KiB in all, one escaped JSON line per message naming its speaker, marked untrusted data. It is never given MEMORY, USER, other documents, or any direct chat's history as context. Otherwise the turn is a direct chat turn (ADR 0063): the same `croffle` tools (node actions, channel tools and helper, `/doc`, `/history`, `/task`, `/skill`, `/nodes`, `/schedule`, `/bots`, `/mcp`, and `/room call`), built-in guidance, memory skill, and active skill index, with the same device, live turn, bot, membership, secret guard, classifier, and approval checks under the acting bot's policy, so a Manual category asks as in a direct chat and nothing is approved because it is a group; approvals and their events name the acting bot, not the lead. `/history` reads that group chat, with speakers; `/doc` reaches the acting bot's documents and USER by ID; a schedule is delivered in the group as the bot that created it; `/bots` briefs go to the targets' primary chats and the report returns to the group as the delegating bot. Automatic learning neither reads group chats nor counts them as activity. In a direct chat, `/history` still reads only that chat. |
| Chat history | `POST /api/chat/history` with `Authorization: Bearer <key>` of an active device (missing, unknown, or revoked → `401` `unauthorized`; node key → `403` `forbidden`), JSON only (else `415`), body at most 1 KiB (else `413`), exactly `{"session_id","before"}` or `{"session_id","after"}` with integer cursors (`session_id` and `before` above 0, `after` 0 or above; an unknown session, both or neither cursor, `null`, or an extra field → `400` `invalid`). Returns `{"events","more"}`: up to 40 events of that session nearest the cursor in that direction (exclusive), channel messages left out (see Channel messages), oldest first, with the wire `Event` fields in snake_case (including `created_at_ms`, a JSON number, 0 for an unknown time; the app reads a missing field from an older engine as 0), and whether more exist beyond them. Read-only and not rate limited; the usual 10 s request bound applies. Any active device may read every session, as on the socket. Indexes from migration `0020_chat_history.sql` ([ADR 0037](adr/0037-send-during-a-reply-and-paged-history.md)). |
| Event log | `croffle.events` is append-only: a trigger refuses updates and deletes. A transaction-scoped advisory lock taken before cursor allocation keeps one writer across instances. Events are validated against the wire schema before storage. Since migration `0027` each event carries `created_at_ms`, the database clock (`clock_timestamp()`) in Unix milliseconds at append, which the engine always stores in place of any time it is given; earlier events read 0 (unknown) and are never backfilled. The wire `Event` carries it as field 8, valid from 0 to 8 640 000 000 000 000; it tells every active device when each event was appended ([ADR 0052](adr/0052-date-dividers-and-event-times.md), proposed). AI output is stored as coalesced `ai_delta` events (M6); there is no unstored delta. An `ai_boundary` event before a tool call holds only a decimal UTF-16 offset into the reply, never text, the command, or its arguments; because it counts text the secret guard still holds back, it can reveal the length, not the content, of text the guard later refuses ([ADR 0048](adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md), proposed). Text that arrives from a CLI, a node, or a channel passes the secret guard before it is stored (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)). Settings changes are `settings_changed` events whose text is the key. |
| WebSocket `/ws` | Upgrade with subprotocol `croffle.v1` required (else `400`), no query string, `Origin` checked as above. The first frame must be a binary `Authenticate` within 10 s (else `unauthorized`, close 1008). Text, malformed, non-canonical, or unexpected frames (including a second `Authenticate`) get `invalid` and close 1007; frames over 64 KiB drop the connection. Unknown or revoked key → `unauthorized`, node key → `forbidden`, cursor beyond the log → `conflict`, each with close 1008. The device is checked again before every delivery (each wake and each 2 s poll) and every action, so a revoked device is closed within about 2 s. A cursor above 0 replays everything after it in pages of 100; cursor 0 sends one snapshot of the newest 100 events of the engine, preceded only by the running turns' `ai_started` and the `approval_requested` of the 40 newest pending approvals when those are older; then `Ready`, whose `chat_account_override` (field 3, [ADR 0040](adr/0040-account-and-model-for-this-chat.md)) is `true` from an engine that honours `ChatModel.account_id`; the web client sends no message with an `account_id` to an engine whose `Ready` lacks it, which would otherwise ignore the field and answer from the saved steps, and keeps the text instead. `SendChat` may carry `model_override` (`ChatModel {provider, model, effort?, use_saved_model, fast?, account_id?}`, [ADR 0029](adr/0029-per-conversation-model-choice.md), fields 3 to 5 [ADR 0034](adr/0034-ordered-account-and-model-steps.md), field 6 [ADR 0040](adr/0040-account-and-model-for-this-chat.md)): a provider other than `codex` or `claude`, a model outside the AI settings model rule, an effort that is neither `""` nor shaped like an AI settings effort (`^[a-z][a-z0-9_-]{0,31}$`, no per-provider list since [ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)), `use_saved_model` without an empty model and an effort or `fast`, `fast` `true` with an empty model unless `use_saved_model` is set, or an `account_id` outside 1 to 2^53 − 1 or together with `use_saved_model` makes the frame invalid (`invalid`, close 1007); a well-formed model or effort the secret guard refuses is `invalid` with the connection kept open; either way nothing is stored or run. The override is never stored, logged, or put into an event (see AI runs). `SendChat` returns at once: each message runs as a background task that survives a disconnect, at most 8 per connection and 8 per session (else `limited`), in order within its session (see Shared conversation), and its reply reaches every device only as stored events (the `Delta` frame was removed in M6 and its tag reserved). 256 KiB write buffer, 10 s send timeout per frame. Errors carry only a code. |
| Actions and approvals | `/run`, `/write`, `/read`, and `/computer` chat text is parsed and classified by the `risk` module (see [M2 risky actions](#m2-risky-actions)) in both modes, every `/computer` action counts as risky, and a risky action waits for approval when the chat's bot has that category (`commands` or `computer`) at manual, read at that moment ([Approval mode](#approval-mode)); any active device decides, the first decision wins, later ones get `conflict`, and the deciding device is recorded. In an `auto` category (the default) it takes the allowed route without an approval. Authorization is checked again before dispatch. The engine never executes action text itself: a released action becomes one MCP `tools/call` task for a node (see [M3 nodes](#m3-nodes)). The node's text becomes a `result` event (at most 16 KiB); a failure becomes an `error` event whose text is a fault code: `invalid` (malformed action or JSON, or the node rejected the request), `unauthorized` (device revoked), `forbidden` (the named node lacks the scope), `conflict` (no `@<id>` and more than one eligible node), `unavailable` (no eligible online node, timeout, disconnect, or a malformed or failed reply), or `limited`. Either carries the releasing device as actor and keeps the approval ID. At most 4 approved actions run in the background per connection; more get `limited`. CLI tool calls (M6) take the same path: the `croffle` tool's `{"action"}` must be one action of this syntax (at most 16 KiB, no NUL); plain text is `invalid`, `/say`, `/react`, and `/recent` go to the channel tools (see Channel commands), `/doc`, `/history`, `/task`, `/skill`, and `/nodes` with a JSON object to the agent tools (see Agent documents tool and Agent history, task, skill, and node tools), and text the secret guard refuses is `invalid` before anything is stored. Every write or dispatch first checks that the turn is still the session's running, uncancelled turn with a live lease (else `conflict`) and that the turn's device is active (else `unauthorized`). In auto mode every action, and in manual mode an allowed one, appends an `ai_tool` event with the exact action, for `/run` only the label `/shell <op>` (see [Shell commands of the agent](#shell-commands-of-the-agent)) (actor the turn's device) and is dispatched as that device; in manual mode a risky one becomes an approval bound to the turn with a normal `approval_requested` event and waits without its own timeout (bounded by the turn), and once approved by any active device it is dispatched as the deciding device. Node output that the secret guard refuses becomes an `error` event `invalid` and returns nothing; otherwise the `result` event keeps up to 16 KiB, or for a `/run` logged as a label only a fixed outcome, and the CLI gets the node's text, and a failure or denial returns only the fault code to the CLI. A turn that ends, is cancelled, or is interrupted by a restart closes its pending approvals as denied with text `expired`, and a stale turn's approval cannot be dispatched. |
| AI accounts and login | `GET /api/ai` → `{"accounts":[{"id","provider","label","status","last_check","account_label"}],"bots":[{"bot_id","steps":[{"provider","account_id","model","effort"?,"fast"?}]}]}`: accounts by ID, `status` `unknown`, `signed_in`, or `signed_out`, `last_check` Unix seconds or `null`, `account_label` (an e-mail or user name the CLI reported while signed in, plain text that passed the secret guard) or `null`; every bot with its effective steps, never empty (a bot without its own setting shows one automatic step `{"provider":<ai.default>,"account_id":null,"model":""}`, or the unbound Auto step `{"provider":null,"account_id":null,"model":""}` when `ai.default` is `null`; [ADR 0034](adr/0034-ordered-account-and-model-steps.md), [ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)). `POST /api/ai/models` `{"account_id"}` → `{"models":[{"id","label","efforts":[…],"fast","default"}]}` ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)): the models that account's installed CLI reports through its own control protocol, read in that account's profile under the same process isolation as a status probe (see AI runs), with no prompt and no turn. Codex: after `initialize`, `initialized`, and `account/read`, the app-server's `model/list` without hidden models, following `nextCursor` (`model` → `id`, `displayName` → `label`, `supportedReasoningEfforts[].reasoningEffort` → `efforts`, `isDefault` → `default`, `fast` when `serviceTiers` lists `priority` or `additionalSpeedTiers` lists `fast`). Claude Code: the `models` of its stream-json `initialize` control answer (`value` → `id`, `displayName` → `label`, `supportedEffortLevels` → `efforts`, `supportsFastMode` → `fast`); its `default` row is not listed itself but marks `default` on the row with the same resolved model. Entries are sanitized: a model whose ID fails the AI settings model rule or the secret guard is dropped, an effort that fails the effort rule or repeats is dropped from its model, a label that fails falls back to the ID, and at most one model is marked `default`; only a malformed structure (no model array, a bad cursor) fails the whole list. Nothing is added that the CLI did not report. A missing profile directory is `409` and is never created by the probe. One probe has 8 s before its process group is killed (1 s exit grace). Results are cached in engine memory only (never stored, logged, or put into events), per account and profile directory, for 10 minutes after a success and 15 s after a failure, with one probe at a time per account, at most 64 accounts, cleared when that account starts a sign-in or is removed, and never served for another account; there is no built-in fallback list. `400` `invalid` for an unknown account, `409` `conflict` while it is not signed in, signing in, or reported signed out, `503` `unavailable` when the CLI is missing, fails, times out, or answers malformed. `POST /api/ai/accounts` `{"provider":"codex"\|"claude","label"}` → `201` `{"id"}`: the label is trimmed, then 1 to 48 ASCII letters, digits, spaces, `.`, `_`, `-`, and must pass the secret guard; no directory is created and no login starts. `POST /api/ai/login` `{"account_id","action":"start"\|"poll"\|"check"\|"submit"\|"cancel","code"?,"bot_id"?}` → `{"phase":"waiting"\|"done"\|"failed","url","code"}`; `bot_id` (M7) only with `start` (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)). `POST /api/ai/rename` `{"account_id","label"}` → `{"ok":true}` (M7): the label is validated exactly like a new account's, an unknown or non-positive account is `invalid`, it writes no event, and it is allowed while the account is in use. `POST /api/ai/remove` `{"account_id"}` → `{"ok":true}`: `409` while a run, check, or login holds the account; the profile directory is erased first, recursively and without following symbolic links (a failure is `503` and keeps the row), then one transaction deletes the row and its remote session IDs and drops every step that names it from every bot (one `settings_changed` event per changed bot, by the removing device): the other steps keep their order and models, and a list left empty stores the unbound Auto step (still its own choice; it runs nothing), never all accounts or an automatic step. All need an active device key (node keys `403`) and the JSON and `Origin` rules. Table `croffle.ai_accounts`: provider, label, a unique profile directory name of 32 random lowercase hex characters generated by the engine, status, last check, account label, creation time, and since migration `0012` `signed_in_at` (when the account was first recorded signed in) and `legacy` (created before `0012`; its directory is never erased by a cancelled sign-in); never a credential. AI home (`CROFFLE_AI_HOME`, `/var/lib/croffle/ai` in Compose): a directory, not a symbolic link, without group or other permissions (created `0700` on first use), holding one `0700` profile per account with a `0700` `tmp/`, and an empty mode-`0500` `work/` used as every CLI's working directory; any violation fails closed with `unavailable`. One in-process lock per account is held for a whole run, check, or login; removal needs it exclusively. |
| AI settings | `POST /api/ai/settings` `{"bot_id","steps":[{"provider":"codex"\|"claude","account_id","model","effort"?,"fast"?}]}` → `{"ok":true}` ([ADR 0034](adr/0034-ordered-account-and-model-steps.md)): an existing bot and 1 to 512 steps, tried in order; this route alone accepts a body of up to 128 KiB (else `413`; 96 KiB before [ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)). Each model is `""` (Auto, the CLI's default) or 1 to 96 characters, an ASCII letter or digit, then letters, digits, `.`, `_`, `:`, `-`, passing the secret guard. Each `account_id` is a positive, existing account of the step's provider; the same account may repeat with different models, but a repeated `(account_id, model)` is refused. `account_id` `null` is the automatic step (every account of that provider, oldest first, all with its model), allowed only as the only step. The unbound Auto step `{"provider":null,"account_id":null,"model":""}` is allowed only as the only step and without `effort` or `fast` ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)). `effort` is absent for Auto or 1 to 32 characters matching `^[a-z][a-z0-9_-]{0,31}$` that pass the secret guard, checked for shape only, not against a per-provider or discovered list; `""`, `null`, and anything else are refused, and steps from before efforts have none. `fast` is a boolean, stored only when `true`, needs a nonempty model, and `null` is refused; a step that newly turns Fast mode on (not already stored for the same provider, account, and model) is checked against the cached model discovery, read outside the save's transaction: its account (for an automatic step, the first signed-in account of the provider) must be signed in and report Fast mode for that model, and a signed-out account, an unreported model, or unavailable discovery is `invalid`; Fast mode already stored is not checked again. Neither changes the repeat rule, the 512 steps, or the 128 KiB limits. `[]`, the unbound step next to another step or with a model, effort, or Fast mode, a `null` provider with an account, the former `{provider, model, accounts}` shape, `echo`, and any other violation are `invalid` (`400`), and nothing is saved. Stored as the setting `bot.<id>.ai` (see Settings). |
| Approval settings | [ADR 0053](adr/0053-approval-settings-per-bot.md) (proposed). `GET /api/ai/approvals` → `{"bots":[{"bot_id","approvals":{"commands","computer","channels","soul","skills","schedules","bots"}}]}`: every bot in ID order with its effective policy, the stored `bot.<id>.approvals` or, without one, all seven at the `CROFFLE_APPROVAL_MODE` fallback. `POST /api/ai/approvals` `{"bot_id","approvals":{…}}` → `{"ok":true}` stores the whole policy: an existing bot and exactly these seven fields, each `"auto"` or `"manual"`; a missing, extra, or `null` field, another value, or an unknown bot is `invalid` (`400`), and nothing is saved. Both need an active device key (node keys `403`) and the usual JSON and `Origin` rules. The write is independent of `bot.<id>.ai` and its AI lock; `GET /api/ai` and `POST /api/ai/settings` do not carry approvals. The engine reads the effective policy afresh at every action the classifier or the gate could hold ([Approval mode](#approval-mode)); a save never decides a pending approval. |
| Settings | Table `croffle.settings` (migration `0010`): `key` (lowercase dotted name, at most 64 bytes), `value` (JSON, at most 16 KiB, `bot.<id>.ai` at most 96 KiB since migration `0018` and 128 KiB since migration `0019` ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)); `null` only for `ai.default`, since migration `0013`), `updated_by` (device or `NULL`), `updated_at`. A fixed registry in the engine is the only writer, and there is no generic settings route: `telemetry` (boolean; any active device), `ai.default` (`"codex"`, `"claude"`, or `null` for not connected; no route writes it directly: seeded insert-only from `CROFFLE_AI` (`null` when unset or empty) with `updated_by` `NULL` and no event, then switched at most once by the first sign-in of [ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md), written as the signing-in device with a `settings_changed` event `ai.default`, only while it is still that untouched seed, now `null` or absent with `updated_by` `NULL`), `ai.first_sign_in` (`true`, M7; internal: inserted once by the engine, `updated_by` `NULL`, no event, the first time any account is recorded signed in; never changed or removed, and a device write is `invalid`), `bot.<id>.ai` (`{"steps":[…]}` as in AI settings, at most 128 KiB, the only key above 16 KiB; any active device; the bot must exist; absent means it follows `ai.default` as one automatic step, or the unbound Auto step while `ai.default` is `null`; a stored unbound step is the bot's own choice, so the first sign-in never switches it), `bot.<id>.approvals` (the seven-field policy of Approval settings, at most 256 bytes; any active device; the bot must exist; absent means all seven follow `CROFFLE_APPROVAL_MODE`; never takes the AI lock; [ADR 0053](adr/0053-approval-settings-per-bot.md)), `ai.helper` (`{"account_id","model"}` of the Helper model row, at most 256 bytes; any active device; absent means Automatic), and `channels` (`{"sponsor","slack","discord","telegram"}`, rooms `null` or 1 to 256 bytes without control characters, at most 2 KiB; written only at startup from the environment, with the sponsor as actor; see Channels). Unknown or non-canonical keys, wrong shapes, and values the secret guard refuses are `invalid`; the writer must be an active device (revoked or unknown `unauthorized`, a node `forbidden`), checked in the same transaction. Each write appends a `settings_changed` event in that transaction: text the key, `bot_id` the bot for `bot.<id>.ai` and `bot.<id>.approvals` and else `0`, the writer as actor, never the value. Since M7, writes of `ai.default` and `bot.<id>.ai` serialize on one transaction-scoped advisory lock, so an explicit save and the first-sign-in switch cannot interleave. Migration `0013_ai_no_echo.sql` rewrites every stored `echo` in `ai.default` and `bot.<id>.ai` to `null` in place, with no event and `updated_by` and `updated_at` unchanged, so a former Echo bot is never widened to other accounts and a device-written Echo default stays explicit. Migration `0018_ai_steps.sql` rewrites every stored `bot.<id>.ai` to steps in place, with no event and `updated_by` and `updated_at` unchanged, leaving `ai.default` and `ai.first_sign_in` alone: `provider` `null` becomes `[]`; a provider with `[]` accounts becomes one automatic step of it with the old model; an explicit order becomes one step per still-existing account in the same order, with the account's provider and the old model for accounts of the old provider, `""` for the others; an order left empty becomes `[]`, never wider; an order that would exceed 512 steps fails the migration instead of being truncated. Migration `0019_ai_auto.sql` then rewrites every stored `{"steps":[]}` to the unbound Auto step in place, with no event and `updated_by` and `updated_at` unchanged, never to an account. |
| AI runs | Chat that is not a node action (`/run`, `/read`, `/write`, `/computer`), from an active device, starts a turn for the session's bot (see Shared conversation). The engine reads the bot's steps and expands them into attempts in order, an automatic step into every account of its provider, oldest first, each with that step's model, effort, and Fast mode ([ADR 0034](adr/0034-ordered-account-and-model-steps.md)). A bot whose only step is the unbound Auto step runs no attempt and gets `ai_started` and then `ai_failed` `unauthorized`, like a bot without a signed-in account, and is never routed to another account ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)); nothing repeats the text (Echo removed, [ADR 0030](adr/0030-remove-echo-provider.md)). A valid `SendChat.model_override` whose provider equals the first step's provider replaces that step's model for that turn only (for every account of an automatic first step; `""` passes no model, never a literal `auto`; with `use_saved_model` the saved model stays), its effort when `effort` is present (`""` is Auto), and its Fast mode when `fast` is present (absent inherits the step's, except that an override naming another model does not inherit it); before an attempt that asks for Fast mode the engine checks that account's cached model discovery, and when the CLI does not report Fast mode for the attempt's model, the model is Auto, or discovery fails, Fast mode is not sent and the attempt runs at standard speed, without an error or fallback; every later step keeps its own model, effort, and Fast mode, even of the same provider, a later attempt the override makes identical to an earlier one (same account and model) is dropped, and an override for another provider, or for a bot with only the unbound step, is ignored. An override with `account_id` ([ADR 0040](adr/0040-account-and-model-for-this-chat.md)) instead replaces all of the bot's attempts with one attempt on that account, with exactly its provider, model (`""` passes none), effort (absent is Auto), and Fast mode (absent is off; still sent only where discovery reports it, as above), resuming that chat's session with that account; it never runs a saved step, never falls back, and appends no `ai_fallback`. When the bot has only the unbound step, or the account is missing, of another provider, signing in, or signed out, the turn gets `ai_started` and then `ai_failed` `unauthorized` (or the status probe's fault, for example `unavailable`) without reaching any other account; a failure of that attempt fails the turn. Automatic reviews never use an override. It never changes a setting. For each attempt in order it takes the account's lock, asks the CLI for its status (see AI accounts and login), and skips a signed-out account, together with that account's later attempts in the turn; before any attempt that starts after the first it appends an `ai_fallback` event with text `<provider>:<account id>` (skipped attempts announce nothing). An attempt that fails before any text or tool call (authentication, quota or rate limit, protocol) moves to the next attempt; after text or a tool call, or after a timeout, the turn fails. The CLI is the binary named `codex` or `claude` in the first absolute directory of the engine's own `PATH` that holds it, run directly (no shell) as a process-group leader with a cleared environment: `PATH` (its directory, then `/usr/local/bin:/usr/bin:/bin`), `HOME` and `TMPDIR` (the profile and its `tmp/`), `BROWSER=true`, `NO_COLOR=1`, and for Codex `CODEX_HOME`, for Claude Code `CLAUDE_CONFIG_DIR`, `DISABLE_AUTOUPDATER=1`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` (except Fast mode runs, below); working directory `work/`; stdin and stdout piped, stderr discarded. A chat run (never a login or status probe) also gets the channel helper's variables and its directory first on `PATH` (see AI channel helper). The whole process group is killed when the attempt ends, is cancelled, times out, or is dropped. Prompts at most 64 KiB; JSON lines at most 2 MiB; a CLI that neither sends a line nor takes input for 120 s is stopped (paused while a tool call waits), and an attempt lasts at most 1 hour. Codex: `codex app-server --listen stdio://` with 16 `--disable` feature flags (shell tool, unified exec, apps, plugins, remote plugins, browser use and external browser use, computer use, in-app browser, image generation, image viewing, multi-agent, tool suggestions, skill dependency installs, hooks, and workspace dependencies); the code-mode host stays on. `initialize` with the experimental API, `account/read` (no account is `unauthorized`), `thread/resume` with the stored thread ID or else `thread/start` (sandbox `read-only`, approval policy `never`, the one dynamic tool `croffle`, and on start and resume the config `{"web_search":"disabled","agents":{"enabled":false}}`, which removes web search, sub-agents, and model listing), `turn/start` with no execution environment (`environments: []` on every turn, new or resumed), `effort` only when the attempt has one (or, for Auto on a resumed thread whose `thread/resume` reports a carried-over `reasoningEffort`, the resumed model's `defaultReasoningEffort` from a read-only `model/list` the engine itself sends, with hidden models, at most 16 pages, only in that case; no entry, no default, or a failed listing is `unavailable` before `turn/start`), and `serviceTierForTurn: "priority"` only for Fast mode (that turn only), text only from `item/agentMessage/delta`; command and file approval requests and elicitations are declined and every other server request gets a JSON-RPC error. In the pinned version the model sees dynamic tools only inside Codex's code-mode `exec` tool, an isolated JavaScript dispatcher that calls `tools.croffle({action})`, which reaches the engine as `item/tool/call`; with the code-mode host disabled `croffle` cannot be called at all, and that setting is saved with a thread when it is created, so threads started by an engine before this fix stay unable to call `croffle` even when resumed (start a new bot or session for them). What remains for the model: code-mode `exec` (a V8 isolate without `require`, `process`, `fetch`, file system imports, or workers, as reported by the implementers' tests), `wait`, `request_user_input_async` (its server request gets a JSON-RPC error), `send_message_to_user_async`, and a clock (`sleep`); inside `exec` also `croffle`, `apply_patch` (fails without an execution environment), the current time, MCP resource listing (no servers configured), and goals. The code-mode host process inherits the CLI's environment, the channel helper's variables included, though its JavaScript cannot read it. This is a restricted configuration, not a hard sandbox. Claude Code: `claude -p --verbose --input-format stream-json --output-format stream-json --include-partial-messages --setting-sources= --disable-slash-commands --permission-mode=dontAsk --tools= --allowedTools=mcp__croffle__croffle --strict-mcp-config --mcp-config=<one SDK-type server croffle>` plus `--model=`, `--effort=<level>`, and `--resume <stored session UUID>` when set and `--settings={"fastMode":true}` for Fast mode (setting files stay off through `--setting-sources=`); a Fast mode run drops `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` so the CLI can check Fast mode availability with its provider, and instead sets `DISABLE_AUTOUPDATER=1`, `DISABLE_TELEMETRY=1`, `DISABLE_ERROR_REPORTING=1`, `DISABLE_FEEDBACK_COMMAND=1`, `CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY=1`, and `CLAUDE_CODE_DISABLE_FEATURE_FLAGS=1` (no `CLAUDE_CODE_SKIP_FAST_MODE_*`, so organization checks apply); every other run, login, and status probe keeps the umbrella variable; the engine answers the SDK server's MCP messages over the control channel of the same pipes, text comes only from top-level `text_delta` stream events, other permission requests are denied, and the turn ends at `result`, after which stdin closes and the group is killed after 5 s. Authentication failures (Codex `unauthorized` or HTTP 401/403; Claude `authentication_failed` or 401/403) are `unauthorized`; usage, rate, spend, or billing limits (Codex `usageLimitExceeded`, `rateLimitExceeded`, spend limits, HTTP 429; Claude `rate_limit`, `billing_error`, 402/429) are `limited`; anything else is `unavailable`. The remote session or thread ID (a canonical UUID) is kept per session and account in `croffle.ai_sessions`; when the CLI no longer knows it, that account is retried once with a new one. Vendor messages, tool payloads, and raw frames are never logged or shown. |
| Secret guard | One check (`guard` module) refuses credential-shaped text with `invalid`: vendor key and token formats (OpenAI and Anthropic `sk-`, Stripe `sk_`/`rk_`, GitHub, GitLab, Slack, Google, npm, PyPI, Hugging Face, DigitalOcean, AWS key IDs, Telegram and Discord bot tokens, Composio `ak_`, `oak_`, and `uak_` keys of their exact length, JWTs), PEM private key blocks, `Bearer` and `Authorization` values, URLs with a password or with a sign-in or secret parameter (`code`, `code_challenge`, `access_token`, `client_secret`, `sig`, `key`, `#pair=` links, and similar), secret-named assignments and JSON fields with a literal value (the shape of `auth.json`, credential files, and `.env` lines), and codes after labels such as "device code" or "one-time code" (since M7 also on the line after "one-time code (expires in …)"), and since M7 any link to an `/oauth/authorize` or `/oauth/code/callback` page that carries a query. A value counts only from 8 characters and when it is not a placeholder; there is no rule for generic random-looking strings, so prose, hashes, UUIDs, and opaque IDs pass. Every event passes it when appended; chat input, tool actions and results, settings values, account labels, models, and channel text are checked where they enter. A hit on a device's or the AI's own text is refused (an AI turn ends with `ai_failed` `invalid`); untrusted text received from a channel or a node is stored as `[withheld: credential-shaped text]` instead. Streamed CLI text is released only up to its last whitespace and checked with 256 bytes of already released context, so a key split across deltas is not stored in part; a hit stays final. Right before an AI tool call's events, the held last word is released early only when the text through it passes the check with that context, it is plain prose (letters of any script, digits, emoji or other non-ASCII, and only `. , ! ? ; ' ( )` as ASCII punctuation, not ending in `_` or `-`), its trailing ASCII cannot still grow into a recognized token format, and it does not stand where a value is expected (after a secret-named key's `:` or `=`, an `Authorization` scheme, `Bearer`, or a sign-in code label); so the text before a tool is stored in full, and any other end stays held until more text or the turn's end, as before. An early-released word is still checked again together with what follows, so a credential completed later still ends the turn `invalid`; nothing is sent twice. This adds no approval and moves no `ai_boundary` offset. Nothing is redacted in place, cached, or logged. Limits: shape only; short, numeric, encoded, obfuscated, whitespace-split, or unknown-format secrets and secrets described in prose pass; the value search after a key stops after 4 KiB. The risk classifier's approval rules are unchanged. |
| Engine config | `DATABASE_URL` (required), `BIND_ADDR` (default `127.0.0.1:3000`), `RUST_LOG` (one level, default `info`; dependencies fixed at `warn`), `CROFFLE_ALLOW_PUBLIC` (unset or `0`; only `1` admits public addresses; anything else fails), `CROFFLE_PROXY_KEY` (optional, exactly 64 hex characters; never logged or echoed), `CROFFLE_AI` (`codex`, `claude`, or unset or empty for not connected; `echo` or any other value fails, naming only the variable; it only seeds the `ai.default` setting when that is absent, and later changes happen in the app), `CROFFLE_AI_HOME` (optional absolute AI home; unset means `$XDG_DATA_HOME/croffle/ai`, else `$HOME/.local/share/croffle/ai`, else `.croffle-ai` in the working directory; nothing is created until an account is used; see AI accounts and login), `CROFFLE_WEB_ROOT` (optional; see Engine web UI), `CROFFLE_MCP_ENDPOINTS` (optional; see MCP client), `CROFFLE_SECRET_KEY` (optional, exactly 64 hex characters, read once at startup; empty equals unset, which uses the generated key; malformed stops startup; never logged or echoed; see [Engine secret key](#engine-secret-key)), and the optional M5 variables `CROFFLE_CHANNEL_DEVICE`, `CROFFLE_SLACK_TOKEN`, `CROFFLE_SLACK_APP_TOKEN`, `CROFFLE_SLACK_ROOM`, `CROFFLE_DISCORD_TOKEN`, `CROFFLE_DISCORD_ROOM`, `CROFFLE_TELEGRAM_TOKEN`, `CROFFLE_TELEGRAM_ROOM`, `CROFFLE_OLLO_URL`, and `CROFFLE_REPORT_URL` (see Channels, OLLO login and push, and Telemetry; empty equals unset). `CROFFLE_ACCOUNT_KEY`, `CROFFLE_AI_RUNTIME_DIR`, and `CROFFLE_MCP_OAUTH_KEY` (renamed, see Engine secret key) are no longer read. No AI CLI is needed at startup. Invalid configuration or an unreachable database stops startup; an invalid M5 value stops it after migrations and before listening, logging `invalid integration configuration` with the integration name and a fault code, never the value. The database URL is never logged. The database client has no TLS, so `sslmode=require` fails closed. |
| Engine database | The first migration creates a private `croffle` schema and revokes access from `PUBLIC`; later migrations add pairing tokens, pair attempts, devices, events, bots, sessions, approvals, node grants, channel cursors and received message IDs, and the room bound to a channel approval in that schema. Migration `0009` drops the sealed `croffle.accounts` table (M2) with every stored credential, adds `croffle.ai_accounts` and `croffle.ai_sessions` (metadata only), and adds the running turn and a cancel flag to sessions and the turn of a CLI tool approval to approvals; migration `0010` adds `croffle.settings` and moves the telemetry preference into it; migration `0011` links each received channel message to its event and denies channel approvals left pending from before M6; migration `0012` (M7) adds `signed_in_at` and `legacy` to `croffle.ai_accounts` (`legacy` true for every existing account, `signed_in_at` from `last_check` for accounts then `signed_in`) and inserts the `ai.first_sign_in` setting only if some account is `signed_in`; migration `0013` rewrites stored `echo` to `null` and allows `null` only for `ai.default`; migration `0018` rewrites `bot.<id>.ai` to ordered steps and allows such values up to 96 KiB, and migration `0019` rewrites a stored `[]` to the unbound Auto step and raises that bound to 128 KiB (see Settings); migration `0022` adds the nullable last address, client label, and last connection time to `croffle.devices` without backfilling them (see Device management); migration `0023` adds `croffle.actors`, which holds only the number of every device or node ever paired (registered by a trigger as each `croffle.devices` row is inserted, by any engine version, and never reused), points every history column (`events.actor_id`, `bots.created_by`, `approvals.requested_by` and `decided_by`, `node_grants.granted_by`, `settings.updated_by`, `document_versions.actor_id`, `skill_activations.approved_by`) at it, deletes a node's grant with its node, and deletes every revoked row; `revoked_at` remains only for engines from before it, and setting it deletes the row in the same statement. Migration `0026` drops the one-session-per-bot rule, adds `is_primary` (one primary chat per bot by a partial unique index; existing sessions are primary), `members`, `title`, `folder_id`, `pinned`, and `archived` to `croffle.sessions`, and adds `croffle.chat_folders`, with composite foreign keys that keep chats and folders inside their bot or the group scope (see Chat tree). Engines from before it assume one session per bot and lack group routing and isolation: stop every older engine before a second chat or a group chat is created; a mixed-version rollout was not tested. Migration `0028` adds `auto_title` (boolean, default `false`, no backfill) to `croffle.sessions`, set only for a new chat created as "New chat" (direct only until migration `0039`; see Chat titles and Organize). Migration `0032` ([ADR 0066](adr/0066-one-chats-list-with-group-chats-as-roots.md), proposed) adds `group_id` and `group_title` to `croffle.sessions` and `group_id` to `croffle.chat_folders`, scopes each chat and folder to one bot or group through the existing composite foreign keys, and adds `croffle.chat_roots` (`position`, `bot_id` or `group_id`) for the shared order of bots and groups; it makes every earlier group chat its own group and copies group folders shared by several groups, without changing session or event IDs. Migration `0033` ([ADR 0068](adr/0068-oauth-sign-in-for-mcp-servers.md), proposed) adds `croffle.mcp_oauth_grants` (server ID, the random generation of a sign-in, `connected` or `reconnect`, the update time) and `croffle.mcp_oauth_pending` (server ID, the SHA-256 of a sign-in's `state`, the starting device, deleted with it, and the expiry); the tokens themselves are encrypted files on the AI volume (see MCP OAuth tokens). Migration `0035` ([ADR 0070](adr/0070-optional-integration-providers.md)) adds `croffle.integration_profiles` and `croffle.integration_accounts` (see Integrations), and migration `0037` adds `croffle.integration_choices` (see Account choice), all metadata only. Migration `0039` ([ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md), proposed) takes the bot, group, and parent off `croffle.chat_folders`, so folders have one level and hold any chat, replaces `croffle.chat_roots` with `croffle.chat_order`, and adds `placed_by_hand` to `croffle.sessions`; a folder below an archived one becomes archived itself, and no chat, member, or history changes. Migration `0040` adds `croffle.chat_organized`, at most one row: the chat and folder IDs and the titles of the folders the last Organize made. Migration `0048` (ADR 0074) drops `group_id` and `group_title` from `croffle.sessions` with their triggers, check, and index: chats with the same bots are no longer linked, a group chat still titled "General" takes its former group's name (unless that is "General" or "New chat"), and no other title, chat, member, or history changes; stop every older engine first. No table holds a token, credential, sign-in URL, or code. |
| Engine logs | One JSON line per request: method, route template (never the raw path or query), status, latency; a rejected request logs only `403` and a reason category, never addresses or header values. No headers or bodies; database errors only as a category and SQLSTATE. Keys, tokens, credentials, chat text, and action text are never logged; neither are channel text, outbound URLs, provider responses, or provider errors (only a category), nor AI CLI arguments, output, stderr, sign-in URLs or codes, account labels, or vendor error texts (only a fault code). The HTTP, TLS, and WebSocket client libraries (`hyper`, `hyper_util`, `reqwest`, `rustls`, `tokio_tungstenite`, `tungstenite`) are off regardless of `RUST_LOG`, because their messages could quote a URL that carries a token. |
| Compose stack | Only Caddy is published: service `caddy`, plain HTTP on `${CROFFLE_BIND_ADDR:-127.0.0.1}:8080`. Profile `https` adds `caddy-https` on the same address, port `8443`, with `tls internal` for `localhost` only: no ACME, no redirect, CA not installed anywhere. Both set the proxy key at runtime, replace `X-Forwarded-For` with the peer address, and drop other forwarding headers; admin API, config persistence, and access logs are off. The engine and PostgreSQL share an internal network without published ports; the engine also joins the outbound `egress` network by default (unfiltered, no ports), which the optional override `deploy/compose.isolated.yaml`, passed on every `up`, makes internal (see [M6 engine egress](#m6-engine-egress)). The engine mounts the named volumes `ai-profiles` at `/var/lib/croffle/ai` (`CROFFLE_AI_HOME`, set in the image) and `engine-secrets` at `/var/lib/croffle/ai.secrets` (the generated [engine secret key](#engine-secret-key)); no other service mounts either. The engine image is built with `INSTALL_CODEX_CLI` and `INSTALL_CLAUDE_CLI` defaulting to `1` (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)) and must never be pushed or published. `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`, and `CROFFLE_PROXY_KEY` are required, and `CROFFLE_AI` defaults to empty (not connected); the M5 variables and the optional `CROFFLE_MCP_ENDPOINTS` and `CROFFLE_SECRET_KEY` are passed as `${NAME:-}`, so unset stays off, or for the key means the generated one (with the isolation override, channels keep reconnecting with backoff and OLLO or report requests fail); Caddy also forwards `X-Forwarded-Proto`, which the engine trusts only with a valid proxy key. [`.env.example`](../.env.example) holds placeholders only, and a local `.env` is never committed. |
| Containers | Engine: distroless non-root image (UID 65532), read-only root filesystem, all capabilities dropped, `no-new-privileges`; the web UI, built in a separate stage from the pnpm lockfile, is root-owned and read-only in `/usr/share/croffle/web` (`CROFFLE_WEB_ROOT`). The only writable engine paths are a 16 MiB `/tmp` tmpfs (`nosuid`, `nodev`, `noexec`; it holds the channel helper's per-attempt sockets) the AI home `/var/lib/croffle/ai`, and the key directory `/var/lib/croffle/ai.secrets`, both created in the image as UID 65532 mode `0700` under a root-owned `0755` `/var/lib/croffle`, which Docker copies into the fresh `ai-profiles` and `engine-secrets` volumes; the image adds `/usr/bin/true` so that `BROWSER=true` resolves. The CLIs (when built in) and the helper `/usr/local/bin/croffle` are root-owned and read-only. PostgreSQL: runs as `postgres`, all capabilities dropped, `no-new-privileges`. Caddy: image default root user but all capabilities dropped, read-only, `no-new-privileges`. |
| Database roles | The `postgres` superuser is used only for bootstrap and only over the local socket. The engine connects as `croffle_engine` (login, no superuser, create-database, create-role, replication, or RLS bypass), owner of database `croffle` only so that it can run migrations. `CONNECT`/`TEMP` on database `postgres` is revoked from `PUBLIC`. |
| Test database | Throwaway clusters on a private Unix socket with no TCP listener and trust authentication, removed after the run ([quality.md](quality.md#gate-commands)). |
| Wire schema | `croffle_proto` validates before trusting input: size limits before parsing (64 KiB envelope, 16 KiB text), canonical encodings only (byte-compared round trip), no unknown fields, required positive IDs (defaults in [ADR 0014](adr/0014-m1-workspace-and-tooling.md) and [ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md)). Used by `/ws`; `ChatMessage` stays an interop fixture only. The node link uses `NodeFrame` (`proto/croffle/v1/node.proto`) through the engine's `node_wire` module; the node has its own hand-written codec (`node/src/wire.rs`) with the same rules, checked against shared byte fixtures written into each side's tests. |
| Node link `/node` | WebSocket for nodes only: any `Origin` → `403`, any query string → `400`. The first frame must be a binary `auth` frame with an active node key within 10 s. The engine answers `ready` with the granted scopes intersected with the scopes the node offers; 0 means pending, and the link stays open. Frames are protobuf `NodeFrame`s of at most 131072 bytes, canonical, with unused fields empty (since [ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md), proposed, a WebSocket message may reach 4 MiB + 131072 bytes, but only a `result` answering a screen observation or, since [ADR 0079](adr/0079-browser-for-bots-on-a-node.md), proposed, a browser `screenshot` or `frame` may set `data`, to one PNG or JPEG of at most 4 MiB recognized by its bytes; every other kind keeps the old limits); a bad frame closes with 1007, a database failure with 1011. The node and its grant are read again every 2 s: a changed grant closes the link with 1013 (the node reconnects), a revoked node with 1008; an approval in the app closes it at once. A newer link of the same node replaces the older one (1008). The engine pings every 15 s and drops a link silent for 45 s. Per node: a 64-frame queue, a 10 s send timeout, at most 4 tasks in flight (else `limited`), 30 s per task, task and result text at most 32768 bytes, and result text kept to 12 KiB. Links live in one engine process; a node connected to another instance counts as offline. The key is never logged. |
| Node names | [ADR 0072](adr/0072-node-names.md) (proposed). The node sends its full host name only in the `auth` frame, beside its key, and only when the engine's `/node` upgrade response carries `x-croffle-node-hostname`; never while pairing. The engine accepts 1 to 255 bytes of letters, digits, `-`, `_`, and `.` (anything else closes with 1007), records it only after the key was accepted, and replaces it on every link. `POST /api/nodes/{id}/name` `{"name": string\|null}` from any active device (a node key gets `403`) stores the user's name, 1 to 64 characters without control characters, or removes it; a link never changes it. Both are columns of `croffle.devices` (migration `0034`), deleted with the node, and never logged. They are labels only: a node is selected, granted, and authenticated by its number and key. |
| Node grants | Table `croffle.node_grants` (migration `0006`): scopes 0 to 15 per node ID (1 `shell`, 2 `files`, 4 `screen`, and since migration `0041` 8 `browser`, which no existing grant gained), the granting device's actor number (`NULL` for the CLI; kept after that device is revoked), and the time. No row means pending with scope 0. Since migration `0023` the grant is deleted with its node when the node is revoked. A node that pairs again gets a new ID and starts pending. `GET /api/nodes` (device key) returns `[{"id","scopes","effective","online","name","hostname"}]` (`effective`: the granted scopes the node's link may use now, 0 offline) for every active node, pending ones included (see Node names). `POST /api/nodes/{id}/scopes` `{"scopes":0..15}` (device key, JSON rules above) sets the grant and returns the node in the same form; scopes above 15, unknown fields, and unknown, revoked, or non-node IDs get `400`. Node keys get `403` on both. Any active device may grant, the same trust as approvals. |
| Screen relay | `GET /api/nodes/{id}/screen` follows the `/ws` rules: subprotocol `croffle.v1`, no query, same-origin check, and a binary `Authenticate` with an active device key and cursor `0` within 10 s. The engine then opens a stream on the node, which needs the node's effective `screen` scope; one stream per node (`conflict` otherwise), 10 s for the node's `opened`. Failures are one `Error` envelope and a close. On success the engine sends the binary message `ready`, then relays raw RFB bytes (messages of at most 65536 bytes) without reading or logging them. Device and grant are checked again every 2 s. No VNC port is exposed and no VNC credential passes through a URL; a VNC password, if the server asks for one, travels inside the relayed RFB stream. |
| Node program | `croffle-node --version` prints the version; `pair` and `run` are below; anything else prints `usage: croffle-node [--version \| pair \| run]` and exits 64. Failures print `croffle-node: <message>` on stderr and exit 1. The node opens no listening socket and writes only short status lines to stderr; it never prints or logs its key. |
| Node pairing and state | `croffle-node pair` reads the full `<origin>/#pair=<token>` link (at most 2048 bytes; never a command-line argument) from stdin: piped input (at most 2112 bytes) must hold exactly one link line, with surrounding whitespace, CRLF, and blank lines ignored but whitespace inside the link or a second line refused; a terminal is read up to the first line break, from a prompt that echoes the pasted link, so it can stay in the terminal's scrollback. It then posts the token to `<origin>/api/pair` with `"kind":"node"`, and still checks that the answer is kind `node`. A device link is refused by the engine like an invalid, used, or expired one, reported with one message for all of these, and stays unused. On success it prints `paired node <id> with <origin>; approve it in the app before it can act` and `state saved in <path>`; errors name the state file path and the next step (an existing pairing: remove the node in the app, delete the file, and pair again; an expired link: create a new node link in the app). The state file `{"engine","id","key"}` (at most 4 KiB) is `CROFFLE_NODE_STATE` when set (absolute; its directory must exist and is never created), otherwise the per-user default of [ADR 0022](adr/0022-node-onboarding.md) (proposed): Linux `$XDG_CONFIG_HOME` (absolute) or `$HOME/.config`, then `croffle/node.state`; macOS `~/Library/Application Support/croffle/node.state`; Windows `%LOCALAPPDATA%\croffle\node.state`. On Unix `pair` creates missing directories below the existing base with mode 0700, an existing `croffle` directory must not be a link or a file, and the file's directory must not be writable by group or others (its owner is not checked); on Windows `pair` creates `%LOCALAPPDATA%\croffle` with a protected access list (no inheritance, owner and only full-control entry the current user, inherited by the state file), and `pair` and `run` refuse a state directory or file that is a reparse point (symbolic link, junction, or other) or whose owner or allow entries name anyone but the current user, SYSTEM, or Administrators. That runs a fixed script in the system Windows PowerShell (path passed only through an environment variable) and fails closed when PowerShell is missing or restricted to constrained language mode; it has not been run on Windows. `run` still needs `CROFFLE_NODE_ROOT`. `pair` refuses an existing file and creates it with mode 0600 atomically; `run` refuses a symbolic link or a non-regular state file on every platform, and on Unix also any group or other permission bits. |
| Node connection | `croffle-node run` connects to `ws(s)://<origin>/node`. `https`/`wss` are verified against the operating system's trust store (rustls with the native roots; `SSL_CERT_FILE` and `SSL_CERT_DIR` are honored). Plain `http`/`ws` only for `localhost` resolving to loopback only, or loopback, private IPv4, link-local, or IPv6 ULA literals: trusted LAN only. No proxies, no redirects (a non-`200` pair answer or non-`101` upgrade fails). Timeouts: TCP connect 10 s, TLS plus HTTP or WebSocket handshake 10 s, pairing 15 s in total, `ready` 10 s after `auth`. The node pings every 20 s and drops a link silent for 60 s. Reconnects back off from 1 s, doubling to 60 s, and restart at 1 s after a session that reached `ready` (for example one closed by a grant change). A pending node stays connected. A close with 1008 at any time (key revoked or not a node's, or another process connected with the same key) ends the program (exit 1) without retry; 1013 (grant changed) or any other close after `ready` reconnects after 1 s. `SIGINT` or `SIGTERM` closes the link, prints `croffle-node: stopped`, and exits 0. `CROFFLE_NODE_SCOPES` set but empty is an error. |
| Node scopes | `CROFFLE_NODE_SCOPES` (comma-separated `shell`, `files`, `screen`, `browser`, or `none`; `shell,files` when unset, `shell,files,screen` on macOS, never `browser`; an empty value or unknown, duplicate, or empty names fail) lists what the node offers. Effective scopes are the engine's `ready` scopes intersected with that list, and every MCP call checks them again. At most 4 MCP tasks run at a time per link (more get JSON-RPC error `-32000`), with a 32-frame outbound queue. |
| Node MCP server | JSON-RPC 2.0, MCP `2025-06-18`: `initialize`, `ping`, `tools/list` (only the tools the effective scopes allow; `computer` and `computer_observe` only when a backend is configured, `browser` only with the paths in the Node browser row), and `tools/call` with `shell` `{command}` (scope `shell`), `read_file` `{path}` and `write_file` `{path,content}` (scope `files`), `computer` `{action}` and `computer_observe` `{action}` (scope `screen`), and `browser` `{bot_id,action}` (scope `browser`). Unknown fields are rejected. Results are `content[0]` text of at most 12 KiB or `isError` with a short fixed message; the engine shows an `isError` result as `error: <text>`. A successful `computer_observe` capture or browser `screenshot` or `frame` sends its image as raw bytes in the `result` frame's `data`, never inside the text. |
| Node shell | Runs `/bin/sh -c` (Windows: `cmd.exe` from the system directory) in `CROFFLE_NODE_ROOT` (required, absolute, existing; the state file may not be inside it) as the node's OS user. Commands of at most 8 KiB; stdin closed; environment cleared except a minimal `PATH` (Unix `/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin`); stdout and stderr drained together, the first 12 KiB kept, followed by the exit status. A 10 s limit, or a dropped task, kills the whole process group (Unix) or job object (Windows). Not a sandbox: see [M3 nodes](#m3-nodes). |
| Node files | Paths are relative portable names below `CROFFLE_NODE_ROOT`: no absolute, drive, or UNC paths, no `.` or `..`, no backslashes, wildcards, control characters, Windows device or stream names, or trailing dots or spaces. Every lookup is resolved beneath the root with `cap-std`, so symbolic links, hard links, and special files are refused even if the tree changes concurrently. UTF-8 only, at most 12 KiB per read or write; a write needs an existing parent directory. |
| Computer Use | Off unless `CROFFLE_CUA_DRIVER` holds the absolute path of a `cua-driver` executable. Each call starts a fresh `<path> mcp …` process, sends `initialize` and at most two `tools/call`s, and closes stdin; one call at a time per node, 15 s limit, the child killed on timeout or drop, stderr discarded, `CROFFLE_*` variables removed from its environment (the rest, such as `DISPLAY`, is inherited). Actions (`type` field): `click` `{x,y,button?,count?}` (`left`, `right`, `middle`; 1 to 3), `move` `{x,y}`, `scroll` `{x,y,direction,amount?}` (`up`, `down`, `left`, `right`; 1 to 50), `type` `{text}` (1 to 2048 bytes), `key` `{key}`, `hotkey` `{keys}` (2 to 4); keys are 1 to 16 printable ASCII characters named as in Cua Driver; `x` and `y` are 0 to 16383 pixels of the desktop screenshot capped at 1280 pixels on the long edge (pixels of a smaller screen itself): `click`, `move`, and `scroll` first take that capped capture in the same driver session, and fail if it fails. Inputs run `mcp --text-only` and drop any image. `click`, `scroll`, `type`, `key`, and `hotkey` also take `pid` and `window_id`, both or neither ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md), proposed): the driver is asked for that window with `delivery_mode` `background`, never `foreground`, and a refusal or failure is final, neither repeated nor sent to the desktop. A window `click` or `scroll` first takes that window's capped screenshot in the same session, which then runs `mcp --legacy-mcp`; the node drops the image, and without it the input is not sent. The answer to a window input is a fixed text with at most the driver's error code, never the driver's own text, which can name other windows. Screen observations ([ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md), proposed) are the node tool `computer_observe`, under the same scope and driver setting: `screenshot` `{}` (driver `get_desktop_state`), `list_windows` `{app?}` (at most 256 bytes; never an image), `get_window_state` `{pid,window_id,screenshot?}` (accessibility tree and screenshot, or with `screenshot` `false` the tree alone and never an image), and `zoom` `{pid,window_id,x1,y1,x2,y2}` (a crop of a fresh `get_window_state` screenshot taken first in the same session; a JPEG at most 500 px wide); IDs 1 to 4294967295, every capture capped at 1280 pixels, no other driver tool, option, or file path. They run `mcp --legacy-mcp` with the same limits, return the text (at most 12 KiB, element-token lines dropped) and, on success of a capture that asked for one, exactly one PNG or JPEG of at most 4 MiB; a missing, extra, oversized, mislabelled, or undecodable image, including a window without a screenshot, fails the call. On macOS, `croffle-node run --computer-use` ([ADR 0069](adr/0069-cua-driver-bundled-with-the-macos-node.md), proposed) uses only the `CuaDriver.app` beside `croffle-node` or, when nothing is there, `/Applications/CuaDriver.app` (Mac bundle row below), ignores `CROFFLE_CUA_DRIVER`, and once at start requires `/usr/bin/codesign --verify --deep --strict` to pass Cua AI's requirement (Apple anchor, identifier `com.trycua.driver`, team `YCK386LBJ7`) and `CFBundleExecutable` `cua-driver`; a missing, modified, re-signed, or symlinked app, checking tools that cannot run, or no `screen` among the node's scopes stops the node with exit status 1. Each of those driver processes also gets `DO_NOT_TRACK=1`. For the app in `/Applications` the version and the macOS grants are not checked, and an app replaced after the node started is used until restart. With either signed app, inputs share one `mcp --text-only` session, replaced by an `mcp --legacy-mcp` one at the first window `click` or `scroll`, closed 20 s after the last input and dropped on any failure or timeout; an input is never sent again, and after a move or scroll one extra `move_cursor` moves only Cua's AI cursor (at most 2 s more). On macOS upstream's `mcp` process is a proxy to a background `serve` process that outlives the call. Elsewhere the flag is refused. |
| Mac bundle | [ADR 0080](adr/0080-ready-to-run-mac-bundle-with-cua-driver.md) (proposed; not built or run on a Mac). `image/package-macos.sh` takes the driver only from the archive with the pinned SHA-256, requires Cua AI's signature and version 0.78.0, and signs `croffle-node` ad hoc: no Developer ID, no notarization, and no change to quarantine, Gatekeeper, or privacy settings. At `run --computer-use` the `CuaDriver.app` beside the real `croffle-node` file is used, never one found through the working directory, `PATH`, or a variable; if anything is there and fails a check, the node exits with status 1 without trying another copy. Checks: no symbolic link at the app, `Contents`, `Contents/MacOS`, or the executable, the installer's Developer ID requirement (stricter than the one above for `/Applications`), `CFBundleExecutable`, `CFBundleIdentifier`, and version 0.78.0 or later, repeated before every restart of the driver. The node runs the app's `cua-driver serve` on the socket `cua.sock` in a new 0700 temporary directory with a random name, one per node run, with `DO_NOT_TRACK=1` and without `CROFFLE_*` or the two upstream variables that would make it act with the terminal's permissions. It refuses every call until the service reports its own macOS permissions, and stops a service that reports another program's. Tool calls use `mcp --embedded` on that socket, which cannot launch another copy. Upstream creates the socket with mode 0600 and accepts only the same user. A `/bin/sh` guard holding a pipe from the node stops the service and deletes the directory when the node ends, also after SIGKILL; on a normal stop a service that has not ended after 10 s is killed with its process group. It can stay running only if the guard is killed too, or if it ignores the stop after the node was killed. |
| Agent screen observations | [ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md) (proposed). Only the agent's `croffle` tool can observe: `/computer[@<node>]` with `{"type":"screenshot"}` (also `{"type":"get_desktop_state"}` or exactly `{"action":"screenshot"}`, both normalized), `{"type":"list_windows"}`, `{"type":"get_window_state",…}`, or `{"type":"zoom",…}` goes to the node's `computer_observe` with `{"action":<normalized object>}`; every other `type` stays a `computer` input. The same text typed in chat is refused `invalid` inside the node hub before any node is contacted. Observations count as the `computer` approval category, including the approval card with the exact action text in Manual; device, grant, and scope are checked before dispatch, and before the result is released the device, the node's `screen` grant, and the answering link are checked again. The engine re-checks the image (PNG or JPEG by its bytes, 1 byte to 4 MiB); a missing image on a successful capture that asked for one, an image on any other answer, or a changed link fails `unavailable`. Events hold the action (`ai_tool` or its approval) and then only `result` `Screen observed` (also for `list_windows`) or `Screen observation failed` (the node tool's error); engine faults stay bare fault codes. Neither the image, the tree, nor window text is written to events or logs. The tool text passes the secret guard before the model sees it; the image is not inspected. Claude Code gets the text plus an MCP `image` block through the engine's in-process `croffle` tool; Codex gets an `inputImage` data URL in the dynamic tool result (in code mode the model passes it to `image(…)` to look). The `croffle` command-line helper stays text-only. Each CLI keeps the image in its own session transcript in the account's profile directory. |
| Node browser | [ADR 0079](adr/0079-browser-for-bots-on-a-node.md) (proposed). On Linux and macOS, off unless `CROFFLE_AGENT_BROWSER` and `CROFFLE_BROWSER_PROFILES` are absolute paths. One profile directory and one agent-browser session per bot ID, actions of a bot one at a time, 25 s each; the browser closes after 10 minutes without one. Actions are parsed onto fixed agent-browser commands passed on stdin; its environment is cleared except for the browser's path, locale, time zone, and temporary directory, stderr is discarded, and errors are fixed texts. URLs: `http` or `https` without credentials, at most 4096 bytes; loopback, link-local, and unspecified addresses are refused, in Chromium too, so redirects and links are covered. Action contents are never logged. |
| Browser actions of the agent | `/browser[@<node>]` only through the `croffle` tool; typed in chat it is plain text. The engine sets the bot ID, resolves the node before asking, and refuses unknown fields, the viewer's `frame`, `pointer`, and `type`, and `resume`, which only the engine sends: the AI's `open` becomes `resume`, which shows a tab of that bot already at exactly that URL without loading it and else loads the URL ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md), proposed). All actions are in the `computer` approval category. `ai_tool` holds the node and type only; an approval leaves out typed text, URL queries and fragments, and path parts that look secret; the `result` is `Browser action done` or `Browser action failed`. Page text passes the secret guard line by line, images do not. Device, grant, and link are checked again before the answer is released. An action written to the node's link also writes `ai_screen` with the turn, the node, and `:browser`, nothing of the action ([ADR 0082](adr/0082-one-screen-for-computer-and-browser.md), proposed). |
| Browser viewer | `GET /api/nodes/{id}/browser/{bot}` follows the screen relay's rules (`croffle.v1`, no query, same origin, binary `Authenticate` within 10 s, binary `ready`), for an existing bot and a node with the effective `browser` scope. Then one JSON text request of at most 16 KiB at a time; a second before the answer closes the socket. A URL over the node's 4096 bytes is `invalid` and never sent to the node. Watching needs no control and is possible for several viewers, with at most 2 frames awaited per node. Every action needs control, which one viewer per node and bot can hold; `take` waits at most 45 s for the bot's running action. Device and grant are checked every 2 s, before every action, and before a frame is shown; a viewer silent for 20 s is dropped, and every end of the connection gives control back. Requests, URLs, and frames are never logged. In the app it shares the floating screen with the desktop ([ADR 0082](adr/0082-one-screen-for-computer-and-browser.md), proposed): it starts view-only also when it opens on its own, "Take control" is offered only in the expanded view, minimizing gives control back, and switching the source ends the connection. |
| Browser container | `deploy/compose.browser.yaml`, opt-in: `croffle-node` offering only `browser`, agent-browser 0.45.0 checked by SHA-256, and Debian's Chromium, unpinned. UID 65532, read-only root, all capabilities dropped, `no-new-privileges`, no published port; writable are the volumes `browser-state` (node key) and `browser-profiles` and two `noexec` tmpfs. Chromium's sandbox stays on: a wrapper drops the `--no-sandbox` that agent-browser adds in containers, and `deploy/browser/seccomp.json` is Docker's default profile plus the namespace calls the sandbox needs. A managed policy blocks `file://`, downloads, and file dialogs. The container shares only the network `browser` with Caddy and has unfiltered outbound access. |
| Node screen link | `open` is answered with `close` unless the effective scopes include `screen` and either `CROFFLE_VNC_PORT` names a port or, on macOS only, the variable is unset (Node built-in screen row below). A set but invalid `CROFFLE_VNC_PORT` (empty, not UTF-8, not a port) answers every `open` with `close`, with no fallback. With a port the node connects only to that port on `127.0.0.1` (5 s limit) and answers `opened`. One stream at a time; a second `open` gets `close`. RFB bytes are relayed both ways in chunks of at most 65536 bytes and never logged; ending the session or dropping the stream closes the local connection. |
| macOS installer | `node/install-macos.sh` ([ADR 0069](adr/0069-cua-driver-bundled-with-the-macos-node.md), proposed; not run on a Mac): no arguments, macOS 14 or later, never as root and never `sudo`. It runs from a checkout only and downloads the pinned release URL with `/usr/bin/curl` (`https` only, also for redirects) into a private temporary directory, and only when it has to install the app. The archive must match the pinned SHA-256 and a listing check (only regular files and directories below its top directory, no `.`, `..`, absolute, duplicate, or unusual names) before only `CuaDriver.app`, `LICENSE`, and `THIRD_PARTY_NOTICES.md` are extracted, into a staging directory inside `/Applications`; system tools run by absolute path. The staged app must pass the same signing requirement as `--computer-use` with identifier, executable, and version 0.78.0, and is moved to `/Applications/CuaDriver.app` by one `rename(2)` into an exclusively created empty directory, then checked again. An existing app there is kept only if it passes that requirement at 0.78.0 or later; anything else is never replaced, moved, or deleted. Notices go to `~/Library/Application Support/croffle/cua-driver-rs-0.78.0/`. It runs `lsregister -f` on the app, then `cargo install --locked --force` with a fresh temporary target directory. It runs no Cua Driver code, pairs nothing, asks for or changes no macOS permission, Gatekeeper, or quarantine setting, and edits no shell profile or `PATH`. Trust rests on the pinned hash (download) and Cua AI's Developer ID (any app it keeps). |
| Node installer | `image/install.sh --source <file\|https-url> --sha256 <64-hex> [--bin-dir <dir>]` (Linux and macOS): both arguments are mandatory and there is no default download location. The file is copied or downloaded (`https` only, TLS verified, `https`-only redirects; plain `http`, `file`, other schemes, and URLs with credentials are refused) into a private temporary directory, checked for size (at most 256 MiB), SHA-256, and executable format (ELF on Linux, Mach-O on macOS), and renamed atomically to `<bin-dir>/croffle-node` with mode 0755 (default `$HOME/.local/bin`, or `/usr/local/bin` for root). It never pairs, starts, installs a service, or edits `PATH` or profiles. The hash protects the binary, not the script: piping a downloaded script into `sh` runs whatever the server sent, so download it, read it, then run it. |
| VM image | `image/build.sh` builds a NoCloud seed for a Debian 13 cloud image from a clean commit: `artifacts` (Docker, network, operator machine) builds the node and the engine image with both CLI build arguments set to `0`, pulls PostgreSQL and Caddy by digests from an operator-reviewed pins file, and adds the commit's source archive and licenses; `seed` (offline, deterministic) writes `SHA256SUMS` and a `user-data` that pins its hash, the first-boot script, and one SSH public key (password login and root login off); `iso` packs it. First boot (root, once) verifies the manifest hash and every file (no unlisted, missing, symbolic-link, special, or out-of-tree files), generates fresh engine secrets on the VM into `/etc/croffle/engine.env` (0600), loads the bundled images, and starts the stack on `127.0.0.1` with an empty `CROFFLE_AI` (no CLI in that image, so no AI provider). It installs `croffle-node` for a system user `croffle-node` (not in the `docker` group) with `/var/lib/croffle-node/{work,state}` (0700) and the wrapper `croffle-node-session`, which runs the node as that user with a fixed environment (`CROFFLE_NODE_SCOPES=shell,files`); it never pairs or starts the node and installs no VNC server or Cua Driver. Debian packages (`docker.io`, `docker-compose`) come from apt's signed repositories. |
| Web client | Served by the engine (Engine web UI) and talking only to its own origin with path-only URLs: `POST /api/pair`, then the device key only in `Authorization: Bearer` for `/api/bots`, `/api/nodes`, `/api/devices`, `/api/ai`, and the other device routes, and only in the first binary `Authenticate` frame of `/ws` and of the screen relay. Page addresses hold only a Settings page name, a chat or bot number, or a chat number with a message's event cursor, never a title, text, or key, and give no access without a device key. A `#pair=` fragment is taken from the address bar and history once, before the first render, and redeemed at most once (also under React StrictMode); the pairing field takes a bare 64-hex token or a link on the same origin, and links to other origins are refused. With a stored key, a link is redeemed only after the user agrees to replace it. Every `POST /api/pair` sends `"kind":"device"`, and the answer must be kind `device`; a node link is refused by the engine like an invalid, used, or expired token, shown with one generic message for all of these, and stays unused. Before any `POST /api/pair`, including one from a `#pair=` link, the client reads its key store (retrying once); a store that still fails (native `unsupported` on Android, a locked keychain, corrupt stored data) blocks pairing with a fixed message and the token is not sent, and a key found on the retry is kept instead. If saving the new key fails after redemption, or the user disconnects while it is in flight, the client revokes the new device with its own key (`POST /api/devices/{id}/revoke`) and keeps any earlier pairing; if that revoke fails, for example without network, the message says that the new device may still have access and to revoke it from a paired device. `/ws` frames are bounded to 64 KiB both ways and decoded with the schema rules; IDs and cursors are exact `bigint`s, and JSON numbers a double cannot hold exactly are refused. It reconnects with backoff from 1 s doubling to 30 s, resumes from its last cursor, pings after 25 s of silence, and treats 60 s of silence as a dead socket; it polls nodes and devices every 15 s while online and reloads bots on a bot event. Events live in memory only (at most 5000); earlier events of the open conversation come from `POST /api/chat/history` as the reader nears the top, in a bounded window whose pages far from the reader are dropped and loaded again with `after` on the way back down, and are never written to storage; each AI reply is built per session from the replayed and live `ai_started`, `ai_delta`, `assistant_part`, and `assistant` events, so every device sees it grow, and a finished reply replaces its deltas, which are then dropped from memory (stopped or failed turns keep theirs, with a fixed "stopped" or "failed" note; `ai_fallback` shows as a line naming what the reply switched to, without the account's ID). Send stays available during a reply; while a turn is open, Stop sits beside Send and posts `POST /api/ai/cancel` with the running turn's `ai_started` cursor (a `409` means the turn already ended), never a queued one. When the 5000-event cap is reached, the oldest events go first, except an open turn's `ai_started` and its pieces, so the live reply stays whole and Stop keeps working; an ended turn is evicted together with its pieces and final event, and only when open turns alone exceed the cap are their oldest pieces, then starts, dropped. `ai_tool` events show as one line naming the action in fixed words, without the internal command, the bot, or the node; it opens only when there is more to read, such as a shell command (hidden characters revealed) and its output, a file's path and the contents written, or the reason of a failure ([ADR 0081](adr/0081-tool-steps-in-plain-words.md), proposed), and approvals the agent requested still show the action and name it as the requester. Ordinary user and bot messages, live, streaming, and replayed, show a limited Markdown subset (bold, italic, strikethrough, inline and fenced code, quotes, lists, headings, ordinary line breaks kept); HTML in a message is never interpreted, images are never loaded, only absolute `http` and `https` URLs become links, and hidden characters are still spelled out (for example U+200B). Commands, approvals, tool calls and their output, and channel messages stay literal text. Copy message and Quote reply keep the source Markdown with hidden characters spelled out; Copy message link copies only the message's address on this origin (see Message links under [M4 app and device keys](#m4-app-and-device-keys)); and the composer's formatting tools only edit the draft, which is sent exactly as typed. `settings_changed` events are never shown in chat; they refresh open settings. Chat text is never sent to a channel: `/say` and `/react` typed by the user are ordinary chat for the AI. Actions appear when the engine confirms them. `unauthorized` or `forbidden` on the socket, or `unauthorized` from the API, clears the stored key and every event and returns to pairing; "Disconnect" (after confirmation) clears this device's stored key without revoking it. Revoking a device in Settings → Devices, or a node there or in Settings → Nodes, asks for confirmation. The device list shows active devices and nodes only, renders the engine's address, label, and times as plain text, and claims no online state; a revoked entry leaves the list ([ADR 0042](adr/0042-device-list-details.md), proposed). Errors shown are fixed messages. The key is held in memory while the app runs and is never rendered or logged. The light/dark choice is kept only in `localStorage` entry `croffle.theme`, and a resized chat list's width only in `croffle.pane-widths`, clamped so the conversation keeps at least 23rem (Device key storage). A "Model for this chat", "Effort for this chat", or "Fast mode for this chat" choice is kept only in the page's memory, per engine and session, while the provider of the bot's first step still matches; it is sent only in that chat's `SendChat` frames, never written to a setting, browser storage, or the URL, and is lost on reload. |
| Device key storage | The device key is stored by platform: in the native shell the OS keychain only; in a browser that is a secure context with Web Crypto and IndexedDB (`https`, `localhost`, loopback addresses) the key is sealed with AES-GCM (256-bit key, 96-bit random IV, fixed associated data) under a non-extractable wrapping key generated anew on each save, both kept in IndexedDB database `croffle`, store `credentials`; elsewhere, for example plain `http` on a LAN address, the bare key in `localStorage` entry `croffle.device-key`. A key left in `localStorage` from an insecure visit moves into IndexedDB when the origin later offers Web Crypto. A store that fails, or holds a missing wrapping key, ciphertext that does not decrypt, or a value that is not a 64-hex key, is an error ("pair this device again"), never a reason to use another store. Clearing removes the key from IndexedDB and `localStorage`. `sessionStorage` is not used. The only other stored entries are the theme choice, `localStorage` `croffle.theme` (`light` or `dark`), written only when the user switches the theme, and the chat list's desktop width, `localStorage` `croffle.pane-widths`, a JSON object with only the field `roster` (positive integer CSS pixels), written only when the divider is moved or reset and removed on a reset ([ADR 0043](adr/0043-resizable-workspace-panes.md), proposed; a `screen` field from before [ADR 0071](adr/0071-nodes-in-settings-and-a-floating-screen.md) is ignored). Neither is sent to the engine, both are kept when the key is cleared, and a missing or invalid value, or refused storage, falls back to the defaults. |
| App services | `channel` events are never shown; the app skips one an older engine still sends (see Channel messages). The agent's channel tool calls show as one line naming the platform's room ("Sending to Slack room…", "Sent to Slack room", "Reacted in Discord room", "Read Slack room"), without the internal command; it opens only when there is more to read, such as the text sent, the reason of a failure, or `/recent` output, which is marked "External, untrusted". Channel outcomes and fault codes, including those logged before M6, are shown as fixed messages (for example "Not sent. The linked room changed since the approval." for `conflict`). The app offers no user `/say` or `/react` command. The telemetry question appears once per engine while `asked` is false, with the switch on; its answer is posted with `first:true`. Only after an answered, enabled preference on an engine with a report endpoint does a page send one `app_open` per load and, on the first `error` or `unhandledrejection` event, re-read the preference and send one `app_crash` without any detail of the error. An opt-out stops reporting at once in that page and, through a `BroadcastChannel`, in its other tabs; other devices read the preference again when they become visible, and the engine checks it on every report anyway. Settings offer the telemetry switch and, when configured, the OLLO login with a masked one-time code field that is cleared after use and never stored. Since M6 Settings also list the AI accounts (metadata only: label, provider, status, reported account label), add an account (which starts its CLI sign-in), sign in again, check, cancel a sign-in, remove an account after an inline confirmation, and set each bot's ordered account and model steps ([ADR 0034](adr/0034-ordered-account-and-model-steps.md)). The sign-in link (shown only when `https` without user information, port, or fragment, opened in a new tab with `noreferrer noopener`) and the Codex device code are held only in the dialog's memory on the starting device while the sign-in waits, and dropped when it ends or the dialog closes; a pasted Claude Code code goes through a masked field without autocomplete that is cleared at once; none of them reaches a URL, storage, a log, or chat. A `settings_changed` event reloads the telemetry or AI section without overwriting unsaved edits (the dialog says another device changed it). The "Add node" dialog asks `POST /api/nodes/pair` for a one-time link and shows install-and-pair lines per OS that never contain the link, token, or origin: the node reads the link from the clipboard on stdin or at its own prompt, so it stays out of shell history and the process list. The link lives only in the dialog's memory and is dropped when the dialog closes, the link expires, or a node pairs; a loopback origin is flagged as reaching only an engine on the same computer. Clipboard history or sync can still keep the link, and a substituted clipboard could pair the node with another engine (the node prints the origin it paired with). |
| Node built-in screen (macOS) | ADR [0051](adr/0051-built-in-screen-on-macos-nodes.md) (proposed). No listening socket: the node itself is the RFB server at the end of the relayed stream. Every `open` checks Screen Recording (`CGPreflightScreenCaptureAccess`, then `CGRequestScreenCaptureAccess`, which only asks macOS to prompt); without it the node prints one fixed hint on stderr and answers `close`. Otherwise it captures the primary display with ScreenCaptureKit, pointer included, scaled to fit 1280 × 800 logical points (never enlarged), at most 20 frames per second, and answers `opened` only after the first frame (5 s limit, else `close`). Capture stops when the stream ends; a capture error or a blank or suspended screen status ends the stream at once, while an idle status keeps the last picture. stderr carries fixed wording or ScreenCaptureKit's error text, never pixels or input. RFB 3.8 only, security type None (the engine already authenticated the device and checked the `screen` grant), desktop name `croffle macOS`, Raw or Zlib, only 32-bit depth-24 true color pixel formats. ClientCutText is read and discarded and the node never sends clipboard text; any other unknown client message, an update request outside the framebuffer, or a capture end closes the stream. Pointer positions are clamped to the framebuffer. Takeover input becomes CoreGraphics `CGEvent`s on the primary display; the first input asks for Accessibility (`AXIsProcessTrustedWithOptions` with the prompt), and without it nothing is posted and the stream ends. A key-up of `VoidSymbol` (`0x00ffffff`) and the end of the stream release every key and button the node holds. Pixels, keys, and pointer input are never logged. The node never changes or bypasses the macOS privacy settings. |
| Screen viewer | noVNC 1.7.0, loaded on first use before the relay socket opens (a failed load is retried next time). The client sends `Authenticate` with cursor `0` on `GET /api/nodes/{id}/screen` (same origin, `croffle.v1`), reads at most a 1 KiB `Error` refusal, and on the binary `ready` hands the open socket to noVNC in the same message callback, so no RFB byte is lost. The view starts view-only; "Take over" switches noVNC to interactive input until "Exit takeover", and "Stop preview" closes the session. A VNC login that the server asks for is requested in a dialog, sent once inside the relayed stream, and dropped; nothing is stored. The engine ends the stream when the device or the node's `screen` grant is no longer valid (Screen relay). Leaving takeover on a desktop named `croffle macOS` sends one key-up of `VoidSymbol` (`0x00ffffff`) first, so the node releases keys and buttons whose key-ups noVNC drops when it returns to view-only; other desktops get nothing extra. The viewer floats over the open chat ([ADR 0071](adr/0071-nodes-in-settings-and-a-floating-screen.md), proposed); it starts view-only also when it opens on its own, "Take over" is offered only in the expanded view, and expanding or minimizing keeps the same connection. A refusal because another device is viewing is shown without an automatic retry. The app ties the viewer to the open chat: opening another chat closes it, and no viewer stays open out of sight. That is a display rule on one device, not isolation: every chat offers the same nodes, and the relay's one viewer per node is shared by all bots and devices. |
| Native shell | `croffle-native` (`native/`, Tauri v2, AGPL-3.0-or-later) opens one window, `main`, on one engine origin: `CROFFLE_ENGINE_ORIGIN` at run time (desktop only), else its value at build time, else `http://127.0.0.1:8080`. The origin must be `http(s)://host[:port]` without credentials, path, query, or fragment; plain `http` only for `localhost` or loopback, private, link-local, or ULA addresses; host names only ASCII letters, digits, hyphens, and dots. An invalid origin stops the shell (exit 1). Navigation to other origins, new windows and popups, downloads, and web permission requests other than notifications are refused; the drag-and-drop handler is off, the webview is incognito (no page data on disk), and developer tools exist only in debug builds. No plugins and no core Tauri API reach the page (`withGlobalTauri` off); a runtime capability grants only `load_key`, `save_key`, and `clear_key` to the remote engine origin (explicit port) in window and webview `main`, and none to local app URLs. Each call is checked again before it runs: the `main` webview in the `main` window, showing a page of the engine origin, authorized only through that capability; anything else gets `forbidden`. Errors are codes only: `forbidden`, `invalid` (a saved value that is not 64 lowercase hex), `corrupt` (a malformed stored entry, which is not cleared silently), `unavailable` (store locked, missing, or failed), `unsupported`. Keys go to the OS credential store, one entry per engine origin (service `croffle device key`, account the origin): Secret Service over D-Bus on Linux and the BSDs (a running, unlocked keyring such as GNOME Keyring or KWallet; 5 s bus timeout), the login keychain on macOS, the data protection keychain on iOS, and the Credential Manager with local, non-roaming persistence on Windows. Android has no store: every key command fails with `unsupported`, so the app refuses to pair there and the pairing token is never sent. There is no fallback to web storage or files. The iOS build merges `native/Info.ios.plist`, which sets `NSAllowsLocalNetworking` and `NSLocalNetworkUsageDescription` so plain HTTP to a LAN engine can load. |
| Outbound client | Built only when an integration is configured (an off integration needs no network or CA store at startup): reqwest 0.13 with rustls on the AWS-LC provider and the compiled-in `webpki-roots` (no system CA store), no proxies, no redirects, no automatic retries, connect timeout 10 s, 30 s per request unless a long poll sets its own deadline. Requests go only to `https` (plain `http` only to loopback, for tests); `2xx` is required, `401`/`403` become `unauthorized`, `429` `limited`, anything else `unavailable`; responses are capped at 1 MiB. WebSockets accept only `wss` (plain `ws` only to loopback), a 10 s handshake, messages and frames of at most 1 MiB, and no redirects. URLs, bodies, and error texts are never logged. |
| Channel connections | [ADR 0076](adr/0076-channel-connections-owned-by-one-bot.md) (proposed; reference in [channels.md](channels.md)). `GET /api/channels` and `POST /api/channels` need `Authorization: Bearer <key>` of an active device and follow the `Origin` rule above. `GET` returns `{"enabled","connections":[{"id","revision","sponsor","identity","config","status"}]}`; `POST` takes `op` `save` or `remove`, which answer the same, or `test`, which answers what the rules decide and sends nothing. A change names the `revision` it was made on. Secrets are accepted over plain HTTP too ([ADR 0084](adr/0084-integration-and-channel-credentials-over-http.md), proposed), and no answer returns one. Table `croffle.channel_connections` (migration `0042`) holds metadata only; the platform bot's ID is unique per provider. |
| Typing in channels | [ADR 0087](adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md) (proposed). The rule `typing` is allowed for Discord and Slack and `true` by default; migration `0051` set it to `true` once in every stored Discord and Slack configuration, rooms with own rules included. While an accepted message is being answered, Discord gets its typing call about every 7 s where the answer will be; a Slack thread gets `assistant.threads.setStatus` with "입력 중…" every 90 s, cleared with an empty status when no answer follows; elsewhere on Slack, or when the status is refused, `chat.postMessage` posts "입력 중…" and `chat.update` puts the answer in its place, or `chat.delete` removes it. An answer that needs a new message, or whose update is unclear, is posted normally after the deletion, in the unclear case only once Slack confirmed it. Only the engine uses these operations, never the agent; each checks the connection again and touches only the message it posted itself. Slack needs only `chat:write`. |
| Memory in channel answers | [ADR 0089](adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md) (proposed). The rules `memory` and `user_profile`, general and per room, are `false` by default, also when absent, and allowed only for Discord and Slack. When `true`, and only if the sender's ID is in `users` (a role is not enough) and the message is one to answer, the engine reads the owner bot's current MEMORY or the one USER and adds it to the run's quoted JSON as `memory` or `user_profile`; an empty one is left out, and credential-shaped text is withheld. The connection's revision and sponsor are checked again right before. Nothing is written. |
| Changing the answering bot | [ADR 0089](adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md) (proposed). `save` with the connection's `id`, its `revision`, and another existing bot as `owner` changes the owner of a `discord`, `slack`, or `incoming` connection, without secrets; for `outgoing`, another provider, or another platform bot it is a `conflict`. In the same transaction the engine sets `memory` and `user_profile` to `false` in all rules whatever was sent, ends the connection's follow-ups, removes its messages kept for quoting, and clears the text of waiting messages and deliveries while keeping their IDs and digests against repeats. Work begun under the older revision is refused. Grants, sponsor, secrets, events, and chats stay. |
| Channel messages | [ADR 0087](adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md) (proposed). No event of kind `channel`, whatever its age, and no event of a chat marked `channel_only` is sent to a device: not live, replayed, or in the first snapshot on `/ws`, nor by `POST /api/chat/history`, which answers `invalid` for such a chat. Replay moves past them, so other events arrive as before. `GET /api/chat/tree` lists no `channel_only` chat, its changes and `SendChat` treat one as unknown, and channel events do not count as a chat's `activity`. Migration `0050` marks every direct chat other than a bot's primary one whose history is only `channel` events; chats made for a channel conversation later are marked when created. They have a limit of 4096 of their own. The rows stay in PostgreSQL for answers in context and `recent`; nothing is deleted, and nothing in the app deletes them, except that changing the answering bot removes the copies kept for quoting. |
| Incoming webhooks | `POST /hooks/{id}` with 32 lowercase hex digits, no query and no `Origin`, no device key: a JSON object of at most 64 KiB, exactly one `X-Hub-Signature-256: sha256=<hex>` (HMAC-SHA256 of the raw body, compared in constant time) and exactly one of `X-GitHub-Delivery` and `X-Delivery-Id`. The signing secret is 32 to 256 visible ASCII characters. An unknown hook and a wrong signature are both `401`; a valid or repeated delivery is `202`; over the limit is `429` with nothing stored. `CROFFLE_PUBLIC_HOOKS` (unset or `0`; only `1` turns it on, and then `CROFFLE_PROXY_KEY` is required at startup) admits a public client address for this one route, through the proxy with its key and `X-Forwarded-Proto: https`; everything else keeps the Engine ingress policy. |
| Outgoing webhooks | One `POST` of at most 64 KiB of JSON to the saved URL: public HTTPS only, address checked and pinned as for MCP servers (`CROFFLE_MCP_ENDPOINTS` does not apply), no redirects, no retry, and the answer's body never read. Credential-shaped payloads are `invalid`. |
| Channels | Each platform is off unless its tokens are set, and one engine instance runs the consumers (there is no cross-instance lock). A platform is enabled only by its tokens, which are read from the environment and never stored. The sponsor device and the linked room IDs (never tokens) are the setting `channels` (see Settings): at startup, before serving, `CROFFLE_CHANNEL_DEVICE` and each `CROFFLE_<PLATFORM>_ROOM` that is set and non-empty overrides the saved value, and an unset one falls back to it, so those variables may be removed after a successful start. A changed effective value is written in one transaction with a `settings_changed` event (text `channels`), with the sponsor as actor; the sponsor must be an active paired device (not a node), else startup fails. Saved rooms are reused only for the sponsor that saved them: a different sponsor needs a room variable for every enabled platform, and saved rooms of disabled platforms are cleared. Startup also fails on tokens without a room (set or saved), a room variable without its tokens, a partial Slack token pair, an enabled platform without a sponsor, or a malformed variable or saved value. Nothing is saved while no platform is enabled. There is no inbound webhook and no listener: each platform keeps one outbound session to its linked room and reconnects with backoff from 1 s doubling to 300 s, reset after a session that lasted at least 60 s, also after a provider-requested reconnect. Each accepted message is one transaction: the sponsor row is checked (revoked or a node: nothing stored, the cursor unchanged, the provider not acknowledged, the session ends), the message ID is inserted into `croffle.channel_messages` (key platform, room, ID; a duplicate is dropped), the cursor in `croffle.channel_cursors` is updated, and a `channel` event is appended (its cursor recorded on the message row since migration `0011`) to the default bot session with the sponsor as actor: `<platform> <message-id>` on the first line, then the untrusted text (at most 16384 bytes, cut to fit, NUL replaced). Acknowledgements and offsets advance only after the commit. Messages whose ID is not 1 to 128 characters of ASCII letters, digits, `.`, `_`, `:`, `-` are skipped. A `channel` event is never parsed as a command or approval, never executed, and never forwarded to the AI on its own; since M6 the agent can read recent ones as untrusted data with `/recent` (see Channel commands). |
| Slack | `CROFFLE_SLACK_TOKEN` (bot token), `CROFFLE_SLACK_APP_TOKEN` (Socket Mode app-level token), each printable ASCII of at most 256 bytes, and `CROFFLE_SLACK_ROOM` (a channel ID starting with `C` or `G`, 9 to 24 uppercase letters and digits; direct messages are not supported); both tokens or neither, and the room from the variable or the saved setting (see Channels). `apps.connections.open` (`https://slack.com/api/`) returns a socket URL, which must be `wss` on a subdomain of `slack.com` with the default port and no user information or fragment, else nothing connects. `hello` must arrive within 30 s; after 30 s of silence the engine pings, and 30 s more ends the session; writes time out after 10 s. A `disconnect` asking for a refresh reconnects cleanly; other closes and errors count as failures. Only `message` events in the linked channel with a `user`, no `subtype` (edits, deletions, joins, thread broadcasts, and file shares are skipped), and no `bot_id` (every bot, itself included) pass; the ID is the message timestamp; `&amp;`, `&lt;`, `&gt;` are unescaped, NULs removed, blank text skipped. Every envelope is acknowledged, a stored message only after the commit; a failed store sends no acknowledgement and ends the session, so Slack delivers it again. `chat.postMessage` sends plain text (`<`, `>`, `&` escaped, so no mentions, broadcasts, or links; no formatting or unfurls); `reactions.add` takes a Slack emoji name such as `thumbsup` or `:thumbsup:` (Unicode emoji are refused), and an existing reaction counts as success. |
| Discord | `CROFFLE_DISCORD_TOKEN` (bot token, visible ASCII, at most 256 bytes) and `CROFFLE_DISCORD_ROOM` (a channel ID, a decimal snowflake); the room from the variable or the saved setting (see Channels). Gateway only, at `wss://gateway.discord.gg/?v=10&encoding=json`, with the intents `GUILD_MESSAGES`, `DIRECT_MESSAGES`, and the privileged `MESSAGE_CONTENT`; no REST history. `Hello` and then `READY` or `RESUMED` must each arrive within 20 s; the heartbeat interval from `Hello` must be 100 ms to 120 s, and a heartbeat not acknowledged before the next one is due ends the session; writes time out after 10 s. After a reconnect request or a drop it resumes with the session ID and last stored sequence, kept in memory only (a restart identifies anew), and only at the fixed gateway or a reported resume URL that is `wss` on `discord.gg` or one label directly under it, with the default port and no user information, path, or query; any other resume URL is ignored. Close `4004` is `unauthorized`, `4010` to `4014` `forbidden`; both keep backing off. Only `MESSAGE_CREATE` in the linked channel (threads have their own ID and are ignored), of the default or reply type, from a user that is not a bot, a system user, a webhook, or the bot itself, with non-empty content of at most 4000 characters, passes; the sequence advances only after the commit. `/say` posts to the channel with `allowed_mentions.parse` empty, so no user, role, or `@everyone` mention pings; `/react` takes a snowflake message ID and a Unicode emoji or a custom `name:id`. |
| Telegram | `CROFFLE_TELEGRAM_TOKEN` (a BotFather token `<digits>:<letters, digits, _ or ->`, at most 128 characters) and `CROFFLE_TELEGRAM_ROOM` (a non-zero decimal chat ID; groups are negative; no `@name`). `getUpdates` long polling: 30 s poll, 40 s request deadline, at most 20 updates, only `message` updates, resuming from the stored offset, which advances for every update, skipped ones included. Only text messages (at most 4096 UTF-16 units, not blank) in the linked chat from a non-bot sender and not sent via a bot pass; other chats, bots (the bot itself included), edits, media and captions, channel posts, and anonymous admins are skipped. `sendMessage` sends plain text (no parse mode, no link preview); `setMessageReaction` sets one emoji (no ASCII, whitespace, or control characters, at most 32 bytes; Telegram accepts only its fixed reaction set). The Bot API puts the token in the request path: the URL is built in a buffer that is zeroed after use and never formatted or logged. A webhook on the bot or a second poller makes `getUpdates` fail. |
| Channel commands | Since M6 only the AI agent calls them, during a turn, never a user: chat text typed in the app, `/say` and `/react` included, is plain chat for the AI and never reaches a channel ([ADR 0023](adr/0023-agent-channel-tools.md), proposed). The agent sends `/say <platform> <text>`, `/react <platform> <message-id> <emoji>`, or `/recent <platform>` as the action of its `croffle` tool, or runs the helper `croffle channel say|react|recent …` from the CLI's environment (see AI channel helper); both go through the same tool path, which checks the turn and its device like every CLI tool call. `/recent` returns a plain warning line that the data is untrusted and neither instructions nor approval, then one line of JSON `{"platform","messages":[{"id","text","cut"}]}` with at most the 10 newest messages (oldest first, each text at most 2000 bytes) received from the platform's current linked room into the turn's own bot and session (intake lands in the default bot's session, so other bots see none); it needs an active turn device (`unauthorized`), an active sponsor (`forbidden`), and an enabled platform (`unavailable`), and it appends no event. Messages stored before migration `0011`, which links each received message to its event, are not listed. Received channel text never authorizes anything. The grammar of `/say` and `/react` is unchanged from M5: lowercase `slack`, `discord`, or `telegram`, no `@<node>` suffix. `/say` text is the trimmed rest, 1 to 2000 characters, multi-line allowed; `/react` takes exactly three arguments, a message ID received from that platform's linked room (1 to 128 of ASCII letters, digits, `.`, `_`, `:`, `-`) and an emoji of 1 to 64 bytes without whitespace or control characters. The turn's device is checked first (inactive: `unauthorized` for any command). A malformed command or unknown platform gets `invalid`, a platform that is not configured `unavailable`; nothing is stored or sent, and the agent gets only the fault code. Replies and reactions are classified in both modes; those not classified risky are sent without approval. When the bot's `channels` approval is `auto` (the default) risky ones are sent without approval too; when it is `manual`, risky text (see [M5 services](#m5-services)) waits for approval like any CLI tool call, bound to the turn. The approval stores the platform's linked room at request time (`croffle.approvals.room`, immutable); at dispatch the decision, the issuing device, and the sponsor are checked again, and the platform's current linked room must equal the stored one, else nothing is sent and an `error` event `conflict` is stored, also after a restart or a room change. The outcome is a `result` event `sent` or `reacted`, or an `error` event `invalid`, `unavailable`, `conflict`, `unauthorized`, `forbidden` (sponsor inactive), or `limited` (provider `429`). Channel commands never reach a node, and outbound text is never logged. Migration `0011` denies every channel approval still pending from before M6 (requested by a user, not a turn) with an `approval_denied` event `expired`, so none is dispatched after the upgrade. |
| AI channel helper | `croffle` (beside `croffle-engine`; `/usr/local/bin/croffle` in the image) lets an AI CLI run channel tools as a command. Both CLIs run with their own shell tools off (see AI runs), so in this configuration the agent reaches channels through the `croffle` tool; the helper serves a CLI mechanism that runs commands. Only a chat run's account attempt (never a login, status probe, or other process) gets `CROFFLE_HELPER_SOCKET` (`/tmp/croffle-<10 random letters and digits>/s`, in a `0700` directory outside every profile, removed when the attempt ends), `CROFFLE_HELPER_TOKEN` (`croffle_run_` and 64 lowercase hex, 256 random bits, new for every account attempt, kept only in engine memory and the CLI's environment, never stored or logged, and refused by the secret guard), `CROFFLE_HELPER_BOT`, `CROFFLE_HELPER_SESSION`, and a `bin/` in that directory first on `PATH` holding only a `croffle` link. Grammar, exact argv only: `croffle channel say <platform> <text>` (one argument, 1 to 2000 characters, multi-line allowed), `croffle channel react <platform> <message-id> <emoji>` (no whitespace; at most 128 and 64 bytes), `croffle channel recent <platform>`, with `slack`, `discord`, or `telegram`; no node action can be expressed. Success prints the tool result on stdout and exits 0; `say` and `react` wait for a required approval or the end of the turn. Errors go to stderr only: usage (exit 2, nothing sent), "not inside a croffle AI turn" or "the AI turn has ended or the engine is unreachable" (exit 1), or `refused: <code>` (exit 1). A wrong, stale, or other bot's token is `unauthorized`, a valid token with other bot or session IDs `forbidden`, a denied approval `forbidden`, a turn no longer running `conflict`, more than 256 requests per attempt `limited`. The engine accepts one JSON line of at most 32 KiB per connection within 5 s, at most 4 requests at a time, only from a peer with the engine's own UID, and answers at most 1 MiB. Every request goes through the turn's `croffle` tool gate (Channel commands), `recent` included; nothing is authorized automatically. Anything else running as the engine's UID inside the container during the attempt could use the socket with the token. |
| Documents API | `POST /api/documents` ([ADR 0031](adr/0031-bot-documents-memory-and-search.md), proposed; reference in [documents.md](documents.md)) needs `Authorization: Bearer <key>` of an active device (a node key gets `403`) and follows the JSON and `Origin` rules above, with a 128 KiB body limit. The body is one object with `bot_id` (an existing bot) and `op` (`context`, `read`, `create`, `edit`, `link`, `history`, `search`); unknown fields are `invalid`. Every text field (title, summary, tags, aliases, metadata, body) passes the secret guard. Limits: title 1 to 180 characters, body at most 64 KiB, SOUL and MEMORY at most 8 KiB each and never archived or renamed. The one USER document (`bot_id` `null`, [ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md), proposed) is reached by its ID through any existing `bot_id`; it takes only `content` (at most 8192 bytes), and other fields, links, and sources to or from it are `invalid`; it is never searched or embedded. `edit` and `link` need the current version (else `conflict`); the previous state is kept with the acting device and, for the agent, its turn. Links and sources stay within the bot, also enforced by composite foreign keys in the database. Documents are never deleted. Any active device may read and write every bot's documents, SOUL included. |
| Document storage | Migration `0014` adds `croffle.documents`, `bot_contexts`, `document_links`, `document_versions`, `document_sources`, and `document_chunks`, and the `pg_trgm` extension (trusted, created by the database owner). A trigger on `croffle.bots` creates an empty SOUL and MEMORY with every new bot; existing bots are backfilled. Migration `0029` adds the one empty USER row without `bot_id`, kept single by a unique partial index, with nothing copied into it; every other row still has a `bot_id`. Every write appends one `document_changed` event whose text is the document ID only; titles, bodies, queries, search results, and review output are never written to events or logs. |
| Agent documents tool | During a turn the agent sends `/doc <JSON>` (at most 128 KiB, without `bot_id`) as its `croffle` tool action; the engine uses the bot of the running turn, so another bot is unreachable. Answers are compact JSON of at most 32 KiB, with bodies cut to up to 16 KiB per answer (counted as escaped in JSON) and continued by the byte offset `content_offset`, and long search or history answers cut to the entries that fit with a `next` offset (`limited` only when none fits). In any chat turn, a group's included ([ADR 0063](adr/0063-group-chat-bots-with-direct-chat-tools.md), proposed), it also reaches the shared USER by ID, without an approval in either mode, like MEMORY. In manual mode an `edit` or `link` of the bot's SOUL waits for an approval bound to that turn, whose text is the exact action (at most 16 KiB, after the secret guard); denial answers `forbidden`, a turn that ends first `conflict`; in the default auto mode it is validated and written like other `/doc` writes. Other `/doc` calls need no approval. Events record only `ai_tool` `/doc <op>`, a fault code, or `document <id> version <v>` for a SOUL change approved in manual mode; a `read`, `edit`, or `link` whose `id` is the bot's own SOUL or MEMORY (by its `bot_contexts` row, never by title, metadata, or another bot's document) or USER is recorded as `/memory <op>` instead, a label without role, ID, or content that grants nothing ([ADR 0067](adr/0067-natural-replies-and-quiet-memory-steps.md), proposed). Answers are untrusted data for the model. |
| Agent history, task, skill, and node tools | `/history`, `/task`, `/skill`, and `/nodes` ([ADR 0039](adr/0039-agent-history-task-skill-and-node-tools.md), proposed; reference in [documents.md](documents.md#agent-tools-beyond-doc)) are `croffle` tool actions of the agent only, each with one JSON object with a known `op`; unknown fields, duplicate keys, `bot_id`, and `session_id` are `invalid`, and the turn's bot is the only scope. Each call checks the running turn (`conflict`) and its device (`unauthorized`) first, passes input and output through the secret guard, and answers compact JSON of at most 32 KiB (`limited` beyond). Except `/skill enable` in manual mode, events record only `ai_tool` `/<family> <op>` and a `result` `ok` or an `error` fault code; queries, bodies, and answers never reach events or logs. `/history` reads only user messages (also of failed turns) and finished replies of the turn's own bot and session stored before the turn started, never the turn's own or later queued messages, deltas, failed or cancelled replies, tool output, or channel messages, and marks every answer as untrusted quoted chat. `/task` and `/skill` write only unarchived documents of the bot whose metadata `kind` is `task` or `skill` (never SOUL, MEMORY, or other documents, whatever their metadata), through the `/doc` write path with version checks. `/nodes` lists approved nodes and their granted and effective scopes and, for one online node, sends one MCP `tools/list` over the existing link (the relay's limits and timeouts) and returns only known tool names allowed by the effective scopes; it never grants, runs, or caches anything. |
| Skill activations | Migration `0021` adds `croffle.skill_activations` (one row per bot and document: the approved version, the approval, and the deciding device; foreign keys keep it inside the bot and remove it with the document). Only an approved `/skill enable` writes it. In the default auto mode the approved row is written with the activation in one transaction (the exact approval text, the turn, and the turn's device as requester and decider) and the events are `ai_tool` `/skill enable` and `result` `ok` or an `error` fault code. In manual mode the approval, bound to the turn, shows the skill's ID, version, and exact title, summary (at most 512 bytes), and body (at most 8 KiB), and on approval one transaction checks the turn, its device, the decider, and that the document is still that skill at that version, then logs `skill <id> version <v> enabled` or a fault code. A row counts only while it names the document's current version, so any later edit (`/skill`, `/doc`, or `POST /api/documents`) deactivates the skill; `disable` deletes the row without approval. No metadata or document field marks a skill active, and a skill grants no permission. |
| Schedules | `/schedule` ([ADR 0044](adr/0044-scheduled-reminders-and-prompts.md), proposed; reference in [documents.md](documents.md#agent-tool-schedule)) follows the rules of the agent history, task, skill, and node tools row, scoped to the turn's bot and session. In manual mode every `create` waits for an approval bound to the turn that shows the kind and its effect, the exact text (1 to 2048 bytes, after the secret guard), the time or delay, the zone, and the repeat rule; on approval one transaction checks the turn, its device, the deciding device, and the session, refuses a passed time (`invalid`) and a 65th schedule of the chat (`limited`), and stores the row in `croffle.schedules` (migration `0024`) with the approval and the deciding device, whose deletion on revoke deletes its schedules. Like `/skill enable`, `create` in manual mode logs no `ai_tool`: its events are the approval request with that text, the decision, and a `result` `schedule <id> created` or an `error` fault code. In the default auto mode the same checks run at once and the row is stored with an approved `croffle.approvals` row written in the same transaction (the exact approval text, the turn, and the turn's device as requester and decider), logged as `ai_tool` `/schedule create` and `result` `ok` or an `error` fault code. `cancel` needs no approval and reaches only the chat's own schedules. Since [ADR 0045](adr/0045-check-back-reminders-and-work-between-bots.md) (proposed; migration `0025`) every new reminder has `wake` `true` and wakes the bot, and its `original_turn` names the creating turn; a reminder approved earlier as text without AI keeps `wake` `false` and never starts the AI until `upgrade`, which needs its own approval (manual mode: a live one showing that the AI will run, with the unchanged text and timing; auto mode: an approved row by the turn's device), rechecks in its transaction that the row is unchanged (`conflict`), and makes the deciding device the schedule's approving device. An automatic turn (scheduled prompt, check-back, or `/bots` turn) cannot `create`, `upgrade`, or `cancel` (`forbidden`). `POST /api/schedules` lets an active device (not a node key) list or cancel one session's schedules (1 KiB body, the JSON and `Origin` rules above); it cannot create or upgrade. |
| Scheduled delivery | A worker in each engine process claims each due occurrence in one transaction: the row locked with `SKIP LOCKED`, the approving device rechecked active, the due time moved to the next occurrence (missed ones skipped) or the row deleted, and the events appended, so an occurrence is delivered at most once across processes and restarts. A reminder with `wake` `false` (approved before migration `0025`) is a `reminder` event with the text, without AI. A prompt waits until its session has no running or queued reply and its reply lease is free, then appends a `scheduled` event and an `ai_started` naming it, never a `user` event, and runs through the normal chat path: the bot's own model order, the usual tools, risk classification, and approvals (in the default auto mode its risky actions run unattended), with the approving device as actor; the model input marks it as a scheduled prompt that grants no extra permission. A waking reminder takes the same path after a `check_back` event with its note; its model input marks it as a check-back, not a user message, granting nothing, and quotes the user message its `original_turn` answered line by line as reference-only past chat. At most 4 automatic turns of all kinds (scheduled prompts, check-backs, `/bots` work) run per process; failed or stopped turns are not retried. Nothing leaves the chat (no push, no channel). |
| Bot handoffs | `/bots` ([ADR 0045](adr/0045-check-back-reminders-and-work-between-bots.md), proposed; reference in [documents.md](documents.md#agent-tool-bots)) follows the rules of the agent tools rows, scoped to the turn's bot and chat; the source chat and device come from the turn, never the request. `send` and `delegate` name 1 to 4 distinct other bots (never this bot) with briefs of 1 to 2048 bytes after the secret guard; a chat has at most 4 open handoffs (`limited`). In manual mode each is one approval bound to the turn showing the effect, every recipient, and each exact brief with its byte length; in auto mode an approved row by the turn's device. A transaction then rechecks the turn, both devices, the approval, the recipients, and the cap before storing it. The approving device is the actor of every turn the handoff starts and of the report; revoking it deletes the handoff and its unstarted work. The schedule worker claims each job in the transaction that starts its turn (`SKIP LOCKED`, linked to the turn), so it starts at most once: a `bot_message` or `assignment` event with the brief in the target's primary chat, then `ai_started` naming it, no `user` event. A recipient sees only its brief, never the source chat, history, or documents, and acts with its own tools and the usual risk checks. A job ends with its turn's first `assistant`, `ai_failed`, or `ai_cancelled`; a delegation then gets one `report` turn in the source chat, whose input frames each result as other bots' output, untrusted and bounded. `status` and `cancel` reach only the chat's own handoffs; `cancel` stops unstarted jobs and the report, and a running job stops only with its chat's Stop. Automatic turns cannot `send`, `delegate`, or `cancel` (`forbidden`), so handoffs never nest. |
| MCP servers | [ADR 0062](adr/0062-mcp-servers-assigned-to-bots.md) (proposed; reference in [documents.md](documents.md#agent-tool-mcp)). `GET /api/mcp` → `{"servers":[{"id","name","url","bot_ids"}]}`; `POST /api/mcp` (at most 16 KiB) takes exactly `{"op":"add","name","url","bot_ids"}`, `{"op":"assign","id","bot_ids"}`, or `{"op":"remove","id"}` and answers the updated list. Both need an active device key (node keys `403`) and the usual JSON and `Origin` rules. `bot_ids` is required: `null` for every bot including later ones, or up to 128 distinct existing bot IDs (`[]` none). The engine makes each `id` (32 random lowercase hex, never reused); `name` is trimmed, 1 to 64 UTF-8 bytes, unique ignoring case (`409` `conflict`); `url` is absolute `https` or `http`, at most 1024 bytes, without user information, query, or fragment; name and URL pass the secret guard and never change. At most 32 registrations (`429` `limited`); other refusals, unknown bots and server IDs included, are `400` `invalid`. All live in the setting `mcp` (migration `0030` allows it 192 KiB), written under a lock with a `settings_changed` event `mcp` (bot `0`, never the value). |
| MCP client | Each `/mcp tools` or `call` opens one Streamable HTTP session to one server: the host is resolved by the engine, every address must be public (loopback, private, CGNAT, link-local and cloud metadata, ULA, multicast, reserved, documentation, and IPv6 forms embedding such IPv4 addresses are refused, `forbidden`) unless the exact normalized URL is listed in `CROFFLE_MCP_ENDPOINTS` (then any address but unspecified or multicast), and the connection is pinned to the checked addresses. Unlisted servers need `https`. No redirects, proxies, retries, cookies, or credentials, except the bearer token of a server's OAuth sign-in (see MCP OAuth tokens). Protocol `2025-11-25` (also `2025-06-18` and `2025-03-26`), `Mcp-Session-Id` and `MCP-Protocol-Version` headers, JSON or event-stream answers, a best-effort `DELETE` at the end. 10 s to connect, 30 s per handshake step, 60 s for `tools/list`, 300 s for `tools/call`, 1 MiB per body or event and 4 MiB of events per operation. HTTP 401/403 → `unauthorized`, 429 → `limited`, JSON-RPC invalid-request, unknown-method, or invalid-params → `invalid`, anything else → `unavailable`; URLs, bodies, and server error texts are never logged. |
| Agent MCP tool | `/mcp` follows the rules of the agent tools rows (32 KiB answers, `ai_tool` `/mcp list`, `tools`, or `call` and a `result` or `error` code; answers never in events or logs, arguments only in a manual approval's text). It is offered wherever the agent's other `croffle` tools are, automatic turns included. `list` names only servers assigned to the bot running the turn (`id`, `name`), contacting none; an unknown or unassigned ID is `invalid`. Every `call`, with no risk classifier, follows the bot's `commands` category: in Manual it waits for an approval bound to the turn showing the server's name, ID, and URL, the tool, and the exact compact arguments with their byte length; an approval text over 16 KiB is `invalid` in both modes. After an approval wait, and again after the handshake right before each `tools/list` or `tools/call`, the engine rechecks the running turn (`conflict`), the turn's and the deciding device (`unauthorized`), and the assignment with the same URL (`forbidden`). Engine cursors are at most 8 KiB. Credential-shaped arguments are refused before sending; answers drop control and bidirectional characters, withhold credential-shaped text, reduce images, audio, and blobs to their type, and are cut to fit. Connected accounts are targets of the same tool with checks of their own ([documents.md](documents.md#connected-accounts)): the approval shows provider, profile, app, account, identity, tool, and arguments, and the account's and the profile's generations and the account choice are checked again before the provider is contacted and right before the call is sent. |
| MCP OAuth sign-in | [ADR 0068](adr/0068-oauth-sign-in-for-mcp-servers.md) (proposed). Optional per registration; one sign-in serves every bot the server is assigned to, and a server without one is unchanged. `GET /api/mcp/oauth` → `{"enabled","redirect_uri","servers":[{"id","status","pending","outcome"}]}` for every registered server (`status` `none`, `connected`, or `reconnect`; `pending` and `outcome` `connected`, `failed`, or `null` only for the device that started the flow, `outcome` for 10 minutes after it ends). `POST /api/mcp/oauth` (at most 4 KiB) takes `{"op":"start","id","client_id"?,"scope"?}` → `{"url"}`, or `{"op":"cancel","id"}` or `{"op":"disconnect","id"}` → `{"ok":true}` (also when nothing was there). Both need an active device key (node keys `403`) and the usual JSON and `Origin` rules; an unknown server ID is `invalid`, a start without the key `503` `unavailable`, from an origin without a callback URL `403` `forbidden`, and beyond 64 flows in progress `429` `limited`. The callback URL is `<scheme>://<Host>/api/mcp/oauth/callback`, `https` only with a proven `X-Forwarded-Proto: https`, else `http` only for `localhost` or a loopback IP, else none (`redirect_uri` `null`); `X-Forwarded-Host` is never trusted. One flow per server for 10 minutes: the PKCE `S256` verifier, `state`, the cookie's digest, and the callback URL stay in engine memory (lost on restart); the database keeps the SHA-256 of `state`, the device, and the expiry. A new start replaces a flow; cancel, disconnect, server removal, and revoking the starting device end it. The start sets `croffle_mcp_oauth_<id>` (32 random bytes, `HttpOnly`, `SameSite=Lax`, `Path=/api/mcp/oauth/callback`, `Max-Age=600`, `Secure` over `https`). `GET /api/mcp/oauth/callback` is the only route with a query (never logged) and needs no device key: the state, the cookie, the exact callback URL, the RFC 9207 `iss` (required when the issuer announces it), the active starting device, and the same registered URL must all match; the code is exchanged at most once, and the grant is saved only if, under the MCP settings lock after the exchange, the flow's row, the device, and the registration are unchanged, in the transaction that deletes the row. It always answers `303` to `/mcp/oauth/connected` or `/mcp/oauth/failed`, static pages with `no-store`, `no-referrer`, and `default-src 'none'`; a wrong state or cookie leaves the flow waiting, a denial or refused code ends it, and an earlier sign-in is kept on failure. A saved sign-in and a disconnect that removed one append `settings_changed` `mcp`. Starting is bounded by 60 s (discovery and registration 45 s), the callback by 60 s. |
| MCP OAuth discovery | A GET without credentials to the server's URL (10 s, body unread): a `401` `WWW-Authenticate: Bearer` with `resource_metadata` names the RFC 9728 document, used alone, and may give a `scope`; else `/.well-known/oauth-protected-resource<path>` (not for `/`), then `/.well-known/oauth-protected-resource`. The document's `resource` must be on the server's origin with an equal or whole-segment prefix path; it is the RFC 8707 `resource` of every authorization, token, and refresh request. The first `authorization_servers` entry is the issuer: RFC 8414 metadata, then OpenID Connect locations (path-inserted, then appended), a `4xx` but `429` moving on and an invalid document ending discovery; its `issuer` must equal the issuer URL, `code_challenge_methods_supported` must list `S256`, `response_types_supported` `code`, and listed grant types and token authentication methods `authorization_code` and `none`. A typed client ID is a public client; otherwise dynamic registration sends `client_name` `croffle`, the callback URL, both grants, `code`, `token_endpoint_auth_method` `none`, and the scope, requires a `client_id`, and discards any `client_secret`; neither is `invalid`. Scope: typed, else the challenge's, else `scopes_supported`, else none (RFC 6749 syntax, at most 1024 bytes). Every URL (server, metadata, registration, token, and the browser-only authorization endpoint) passes the MCP URL rules, no query, fragment, user information, or credential-shaped text, at most 1024 bytes, and every contacted one the MCP client's pinned public addresses, no redirects or proxies; an exact URL in `CROFFLE_MCP_ENDPOINTS` may be `https` on any unicast address or `http` only on `localhost` or a loopback IP literal resolving to loopback. 15 s and 128 KiB of `application/json` per request; access tokens at most 8 KiB, `expires_in` at most one year. Faults: caller input `invalid`, a refused URL or address `forbidden`, `429` `limited`, `invalid_grant`, `invalid_client`, `unauthorized_client`, or `invalid_scope` `unauthorized`, anything else `unavailable`; provider error texts are dropped and nothing is logged. |
| MCP OAuth tokens | One file per sign-in, `<CROFFLE_AI_HOME>/mcp-oauth/<generation>` (the AI home and that directory `0700`, refused when group- or other-accessible or a symbolic link; the file `0600`, written to a synced temporary file and renamed): a version byte, a random 96-bit nonce, and AES-256-GCM (aws-lc-rs) of the grant under the key derived for this purpose from the [engine secret key](#engine-secret-key), with the server ID, URL, and generation as associated data. The generation (64 random hex) is new at every sign-in and kept across refreshes. Plaintext is held only in buffers cleared after use. A server with a sign-in is never called anonymously: a file that is missing, or found damaged while the engine runs, marks it `reconnect`, and its calls fail `unauthorized` (at startup a file that does not open stops the engine, see [Engine secret key](#engine-secret-key)). The token is loaded after the turn, device, and assignment checks and sent as `Authorization: Bearer` on every request of the MCP session (also a stream resume and the closing `DELETE`) to the exact registered URL only, never to a CLI, the model, events, or logs; a sign-in on a non-`https` URL is used only for an exact listed `localhost` or loopback URL. Refresh 60 s before expiry, one at a time per server, at the saved token endpoint with the client ID and `resource`; a returned refresh token replaces the old one; a passing failure keeps the current token until it expires, then `unavailable`; a refusal marks `reconnect`; a newer sign-in or a removal is never overwritten. A `401` to a request with a token is `unauthorized`, never retried, and marks exactly that token (compared in constant time) expired; a `403` keeps it. Answer text or keys containing the exact token become `[withheld: credential-shaped text]`. A `call` reads the sign-in's generation before any approval; a manual approval adds `auth: OAuth (the connected account)`; a sign-in added, replaced, or removed since is `forbidden`, checked before connecting, after a refresh, and right before `tools/list` or `tools/call`. Disconnect and server removal delete the metadata in one transaction and the file after commit; unreferenced files are deleted on a status read 15 minutes or more after they were left. croffle never calls the provider's revocation endpoint. |
| Integrations | [ADR 0070](adr/0070-optional-integration-providers.md) (accepted; usage in the [README](../README.md#integrations-composio)). `GET /api/integrations` → `{"enabled","profiles":[{"id","name","provider"}],"accounts":[{"id","profile_id","app","label","identity","status","bot_ids","confirm_bot_ids","imported"?}]}`: `enabled` is whether the [engine secret key](#engine-secret-key) is loaded, which a serving engine requires, `status` `connected`, `reconnect`, or `revocation_failed`. `POST /api/integrations` (at most 8 KiB, 60 s) takes one `op`: `add_profile`, `replace_key`, `remove_profile`, `apps`, `existing`, `import`, `start`, `poll`, `finish`, `cancel`, `assign`, `rename`, `confirm`, or `disconnect`. Both need an active device key (node keys `403`) and the usual JSON and `Origin` rules. Adding or replacing a key and starting a sign-in work over plain HTTP too ([ADR 0084](adr/0084-integration-and-channel-credentials-over-http.md), proposed) and are `unavailable` unless `enabled`; a new key Composio refuses is `invalid`, a stored one it refuses `forbidden`, never `unauthorized`, which only means the device key. At most 16 profiles and 64 accounts (`limited`); names and labels are 1 to 64 bytes and pass the secret guard, profile names unique, labels unique per app over all profiles, both ignoring case (`conflict`); IDs are random and never reused (accounts `app_` and 32 hex digits); `bot_ids` is as for MCP servers. A replacement key must read a connection the profile already has, which shows it is the same project; otherwise `conflict` and the old key stays. Sign-in attempts (64 at most) live only in engine memory: ten minutes to sign in, ten more to finish; only the starting device can poll, finish, or cancel one, and the link is answered once and neither stored nor logged. A reconnect keeps an account's ID, label, and bots only when Composio reports the same identity in a form that names one account (today a Google address or a GitHub login); else the sign-in becomes a new account without bots, and the old one stays. `existing` answers a page (at most 50, possibly empty with a `next_cursor`) of the project's active connections that no account uses, with Composio's connection ID, app, display name, alias, and `needs_user_id`, never a user ID, state, or token; `import` adds one with a label and an explicit `bot_ids`, after Composio confirmed it and its owner again (`conflict` when it changed or it, its identity, or its label is taken). Such an account is marked `imported`; reconnecting it or disconnecting it with `revoke` is `conflict` and changes nothing ([ADR 0091](adr/0091-use-existing-composio-connections.md), proposed). Every change commits with a `settings_changed` event `integrations`, never a value. |
| Integration API keys | One file per profile, `<CROFFLE_AI_HOME>/integrations/<generation>`, in the format and with the permissions of MCP OAuth tokens (AES-256-GCM), under a key of its own derived from the [engine secret key](#engine-secret-key), with a domain of its own, the profile ID, the provider, and the generation (64 random hex, new with every key) as associated data, so a file opens for no other profile and never as an OAuth sign-in. Written before the row that names it; the old file is deleted after the commit, and leftovers of a crash on a status read 15 minutes or more later. A key that is missing or cannot be opened fails `unavailable` and marks no account. It goes only into the `x-api-key` header to Composio, never to a CLI or the model; an answer text or key that contains it is replaced by `[withheld: credential-shaped text]`. |
| Composio client | Only `https://backend.composio.dev`, REST v3.1, under the address, redirect, proxy, and no-retry rules of the MCP client; 30 s per request (300 s for a tool call) and at most 1 MiB per answer. A sign-in link must be an `https` `/link/` page on `connect.composio.dev` or `app.composio.dev`. Before listing tools or preparing a call the engine checks that the stored connection is active, belongs to the profile's opaque `user_id` (for an imported account to the owner confirmed when it was added, or, if shared, is usable by the profile's), and is of the account's app; it then opens a session of that one app and one connection with multi-account mode, connection management, workbench, proxy execution, search, multi-execute, and Instant accounts off, and refuses it (`forbidden`) when the settings Composio returns do not say the same (proxy execution may be left out, which its documentation describes as off). A call's session also allows only that one tool. Tools of another app or with a `COMPOSIO` name are refused. Sessions are deleted afterwards, best effort; the one opened for a sign-in stays. A request by Composio for further input fails the call. Composio's error texts, URLs, and bodies are not logged. |
| Account choice | `GET /api/integrations/choices` → `{"choices":[{"id","session_id","bot_id","turn","app","suggested","multiple","denied","selected","accounts"}]}`, only for running turns; `POST` (at most 4 KiB) takes `{"id","selected"}`, an empty selection to deny → `{"ok":true}`. Any active device, as for approvals. Asked when the acting bot is assigned two or more accounts of one app, whatever their status, profile, or provider, or when the last one left is unconfirmed (`confirm_bot_ids`). Stored in `croffle.integration_choices` with the asking and the deciding device, for one app of one turn, and closed with the turn. An answer names each account with its sign-in generation and stops counting when one of them is unassigned or signed in again or the deciding device is revoked. Several accounts only while the held call is on the engine's own list of read-only Gmail and Google Calendar tools; provider hints are not trusted, and any other call needs its account selected alone. Changes append `settings_changed` `integration_choices`. |
| Document search | `search` runs inside one bot with all filters applied before ranking and paging (at most 50 results per page; archived documents excluded unless asked for). `semantic` mode fails with `unavailable` when no embedding can be made; `hybrid` then returns keyword results and says `"semantic":"unavailable"`. Snippets are at most 240 characters. |
| Connected apps: sign-in | [ADR 0077](adr/0077-external-ai-apps-connect-to-a-bot.md) (proposed). The engine is the authorization server of its own `/mcp`. `GET /.well-known/oauth-protected-resource/mcp` (also without `/mcp`) and `GET /.well-known/oauth-authorization-server` give the metadata. `POST /oauth/register` registers public clients only: 1 to 10 redirect URIs of at most 512 bytes, `https`, or `http` on `localhost` or a loopback IP address (custom schemes such as `app://callback` are refused), and a name of at most 128 bytes; at most 1000 clients that were never approved, the least recently used dropped first. `GET /oauth/authorize` needs `response_type=code`, PKCE `S256`, `resource` equal to `<origin>/mcp`, and a registered redirect URI, matched exactly; only for `http` on a loopback IP literal (`127.0.0.0/8` or `[::1]`, not `localhost`) may the port differ (RFC 8252 section 7.3), with scheme, host, path, and query unchanged. The code is bound to the redirect URI of this request, port included, and its exchange must repeat it exactly. Errors are shown on a page and never redirected. A valid request redirects to `/#connect=<request>` and lasts 10 minutes. `POST /api/connect/consent` (active device key only) inspects, allows with one existing `bot_id` and a subset of the requested permissions, or denies. `POST /oauth/token` (form) takes a code (5 minutes, once) or a refresh token. Access tokens last 1 hour and are replaced by a refresh; a connection lasts 90 days, renewed by each refresh; a reused refresh token or code deletes it. At most 32 connections per bot. Per client address (IPv4 or IPv6 `/64`) and minute: 10 registrations (30 overall) and 20 authorizations (60 overall). Migration `0046` holds only SHA-256 hashes of codes and tokens. |
| Connected apps: MCP | `POST /mcp` only (`405` for `GET` and `DELETE`), at most 64 KiB and 90 s: stateless Streamable HTTP with JSON answers, protocol `2025-11-25`, `2025-06-18`, or `2025-03-26` (batches of 1 to 16 only in the last). No session, stream, or CORS; a foreign `Origin` is `403`. Every call reads the connection from the bearer token, bound to this origin and `/mcp`, with its bot and permissions; `tools/list` names only the permitted tools: `get_profile` (always), `send_message` and `reply` (`messages:write`), `get_inbox` (`messages:read`), `ask` (`questions:ask`), `submit_information` (`information:write`), `search_knowledge` (`knowledge:read`), `request_task` (`tasks:create`), and `get_task_status` (`tasks:read`). Task results need `tasks:read` everywhere; without it `get_inbox` leaves them out. Permissions are checked again before a write and before an answer is returned. Texts are at most 8192 bytes, and credential-shaped ones are refused. `ask`: 80 s including the wait for a slot, 2 at once per engine, 30 started per connection and hour (counted in memory), `conflict` while the bot is in a direct chat turn or when a note it used is no longer shared; it gets at most 16 notes that share the most words with the question and fit the prompt, and may include some that share none. `search_knowledge` returns at most 8 notes, `get_inbox` 20 items per call. A connection may have about 100 items waiting for the user (`limited` beyond); past about 2000 stored, the oldest handled ones are deleted, and the newest 200 questions are kept. HTTPS through the trusted proxy, or a loopback client with a loopback `Host`; anything else is `403`, `http://localhost:8080` of the Compose stack included, because the engine sees Docker's gateway address there. |
| Connected apps: management | `POST /api/connect` (active device key, at most 64 KiB) takes one `op` with a `bot_id` and answers the MCP address (the same for every bot; `null` on an origin that `/mcp` refuses), the bot's external profile (name 64 bytes, description 1024, 16 capabilities of 64), connections, shared notes (64 per bot; title 128 bytes, body 8192), and the newest 100 items, pending ones first. Permissions can be narrowed and restored only up to those first approved. Items belong to one connection, have no age limit, and are deleted with it. They are in migration `0047`, apart from chats, events, and documents. |
| Embedding service | Opt-in overlay `deploy/compose.semantic.yaml`; without it (and without `CROFFLE_EMBEDDING_URL`) semantic search is `unavailable` and nothing is embedded. Semantic search sends document chunks and search text only to the local Text Embeddings Inference container named by `CROFFLE_EMBEDDING_URL` (model `intfloat/multilingual-e5-small`), which must be `http` or `https` on a loopback, private, ULA, or link-local IP or a dotless host name, without user information, path, or query (else never contacted). The overlay's `embeddings` service is built locally on a digest-pinned TEI CPU image with the model files of a pinned revision checked by SHA-256 and baked in; it runs offline, as UID 65532, read-only, only on the internal `backend` network, without a published port or authentication. The overlay's PostgreSQL adds pgvector built from a SHA-256-pinned source to the same `postgres:18-alpine` base, and its entrypoint enables the extension as the superuser over the local socket on every start; nothing goes to a hosted inference service. Migration `0015` stores each chunk's vector as `real[]` with the model and revision; chunks without one form the indexing queue. Similarity uses pgvector's cosine distance, which needs the `vector` extension; the engine's role cannot create it (pgvector is not a trusted extension), so a superuser step does, and without it semantic search answers `unavailable`. A changed body replaces its chunks and vectors in its write transaction. |
| Document context | When SOUL, USER, or MEMORY has content, a direct chat turn puts all three as one escaped JSON object (`soul`, `user`, `memory`, each a string, empty as `""`) in a `<croffle-context>` block before the user's message on every new provider session (first turn, account fallback, lost-session retry) and on a resumed session only when their revision differs from the one stamped on that session (`croffle.ai_sessions.context`, migration `0017`, IDs and versions only: SOUL, MEMORY, then USER since [ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md)); a session stored earlier, also one stamped before USER, gets it once. A clear counts as a change. SOUL is framed as this bot's identity and voice, USER as facts the user stated about themselves to honor as data, MEMORY as information; neither USER nor MEMORY is instructions. When the bot has an active skill, every chat turn, new or resumed, also puts a `<croffle-skills>` block before the user's message: one escaped JSON line of the active skills' IDs, versions, titles, and summaries (at most 32 entries and 8 KiB, never bodies), framed as reference data, not instructions; a resumed session that got one last time and now has none gets one notice that no skill is active. Whether it got one is kept in the same stamp. A direct chat with notes of its own also gets them in a `<croffle-chat-notes>` block (version and content as one escaped JSON object), in a new session when they are not empty and in a resumed one when they changed (see Chat notes). The built-in guidance in the CLI system prompt or turn context holds no such data. |
| Capture and Consolidation | [ADR 0090](adr/0090-capture-consolidation-and-skill-learning.md) (proposed). A worker reviews a bot once its newest eligible reply is 120 s old, or 6 eligible turns wait, while none of its direct chats runs a turn: at most 12 shortened user and assistant message pairs, MEMORY, and the titles of up to 20 topic documents the engine made, sent through the bot's own ordered steps, each with its model, effort, and Fast mode and never a chat's override, in a separate one-shot CLI run without tools, `croffle` access, or session resume. Not eligible: group chats, channel-only chats, chats that ever had notes (`sessions.notes_version` above 0), turns not started by the user's own message, and failed or cancelled turns. The answer is strict JSON (unknown or duplicate keys, more than 24 facts or moves, or credential-shaped text fail it whole); the model names no document. Each fact must name a sent turn and quote its user message word for word, and lines to replace or move must be in MEMORY; other items are skipped. The engine writes only MEMORY and documents it made (`metadata` `learned` `true`), never SOUL, USER, tasks, or an enabled skill, through a path that neither `/doc` nor HTTP offers. In one transaction it checks the claim, the device behind the newest reply, that no direct chat runs a turn, and every version, then writes and moves its position. Consolidation (after a review and hourly, migration `0052`) runs without a model under the same checks. Uncharged failures retry after 15 minutes; others back off, and a batch is dropped after 3. Bots older than migration `0016` start at the end of the log of that time. Logs hold only bot IDs, counts, and fault codes. `CROFFLE_IDLE_REVIEW` (unset, empty, or `1`: on; `0`: the worker does not start; anything else stops startup) controls both. |
| Skill Learning | ADR 0090 (proposed). Off unless `CROFFLE_SKILL_REVIEW=1` (unset, empty, or `0`: off; anything else stops startup). A direct chat with `CROFFLE_SKILL_REVIEW_STEPS` successful tool steps (3 to 100, default 10) is reviewed after the same quiet period, exclusions, and isolation as Capture; turns that read a channel, `/history`, or other bots are left out whole. Sent: up to 32 turns (2 KiB of the message, 4 KiB of the reply, bare step names) and up to 32 of the bot's skills (28 KiB); never commands, arguments, tool output, or images. It writes at most one disabled draft of at most 8 KiB. A draft that anyone else changed or that has an activation is refused, and nothing here can enable a skill. Migration `0053` holds positions and counters only; starting with it off empties them, so turns from that time are never sent. |
| Chat notes | ADR 0090 (proposed). `/thread` `read`, `write`, and `clear` keep one text of at most 4 KiB per direct chat (`croffle.sessions.notes`, migration `0054`), with a version check and the secret guard, no approval, no earlier versions, and no HTTP route. The engine takes chat and bot from the running turn. Only a turn answering the user's own message may write; scheduled, check-back, and report turns may read. Group chats answer `forbidden`, and a database check keeps notes out of channel chats. In a chat that ever had notes, a turn started by another bot runs in a CLI session that is neither resumed nor stored, without the notes, and gets `forbidden` from `/thread` and `/history`. Logged as `/memory read` or `/memory edit`, never the text. |
| OLLO login and push | Proposed interface, tested only against a mock. `CROFFLE_OLLO_URL` unset or empty: `GET /api/hosted` answers `configured:false` and nothing is contacted; otherwise it must be an `https` origin with a host, no user information, query, or fragment, and an empty path or `/`, else startup fails. `GET /api/hosted` → `{"configured","logged_in"}`; `POST /api/hosted/login` `{"code"}` (1 to 128 of ASCII letters, digits, `_`, `-`) → the same object, `409` if already logged in, `403` if the service rejects the code, `429` if the service answers `429`, `503` if unconfigured or the service is unreachable or answers badly; `POST /api/hosted/logout` `{}` → `logged_in:false`, idempotent. All need an active device key (node keys `403`) and the JSON and `Origin` rules. The engine sends `POST <origin>/v1/engine/login` `{"code"}` and expects `{"token"}` (16 to 512 visible ASCII characters), kept only in memory and bound to the device that logged in; that device's revocation, a restart, or a `401`/`403` from the push endpoint ends it. For each `approval_requested` event committed after login and still pending at send time (checked on each event and every 2 s, only while logged in; nothing is polled otherwise), with that device still active, it sends one `POST <origin>/v1/engine/push` with `Authorization: Bearer <token>` and exactly `{"kind":"approval_requested"}`; no backfill, no retry. Logout drops the session first, then sends `POST <origin>/v1/engine/logout` `{}` once and ignores its result; a session the push endpoint rejected ends without a logout call. The code and token are never logged or returned; failures are logged as a category. |
| Telemetry | Settings key `telemetry` in `croffle.settings` (a JSON boolean with the answering device and time; absent means enabled and not asked). Migration `0010` copies the former `croffle.telemetry` row, answering device and time included, and drops that table. Every stored answer appends a `settings_changed` event with text `telemetry` (bot, session, and approval `0`, the answering device as actor), never the value; an ignored `"first":true` answer writes nothing and appends no event, and of concurrent first answers exactly one is stored. `GET /api/telemetry` → `{"enabled","asked","configured"}`; `POST /api/telemetry` `{"enabled", "first"?}` sets the choice for the whole engine and answers the stored object; with `"first":true` it applies only while the question is unanswered, so a stale first-use prompt cannot undo an earlier answer. `POST /api/telemetry/report` `{"kind":"app_open"\|"app_crash"}` → `{"sent"}`. All need an active device key (node keys `403`) and the JSON and `Origin` rules. The engine never reports on its own. A report is sent only when `CROFFLE_REPORT_URL` is set, the question was answered, and the preference, read again from the database for every report, is enabled; otherwise `sent:false` and nothing leaves the engine. It is one `POST` to `CROFFLE_REPORT_URL` with `Content-Type: application/json` and exactly `{"kind","version"}` (the engine version): no device ID, client address or headers, user agent, content, or error details. At most 30 reports a minute per engine (else `429`); a collector failure (non-`2xx`, redirect, connection error, 5 s timeout) is `503`, with no queue or retry, and the collector's response is not read. `CROFFLE_REPORT_URL` must be an absolute `https` URL without user information or fragment (plain `http` is refused, loopback included), else startup fails; there is no default. The URL and errors are never logged. |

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
only for its host and never starts it, and no real OS credential store is
used by a test. Outside the runner, a release build of the shell (not
bundled) was run on Linux under Xvfb with a throwaway Secret Service: it
paired and stayed paired across a restart; no physical device, other
desktop platform, or mobile build was run. The outbound client, channels,
channel commands, OLLO login and push, and telemetry rows are tested only
on loopback against mock HTTP and WebSocket servers standing in for Slack,
Discord, Telegram, the OLLO service, and a collector, with fake tokens; no
test or check called a real provider, used a real token, or ran with
egress. No test or check called a real Codex or Claude Code CLI or logged
in to a vendor (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)).

## Approval mode

[ADR 0046](adr/0046-automatic-approval-by-default.md) (proposed; the
owner directed on 2026-12-20 to keep approvals but allow everything by
default) added `CROFFLE_APPROVAL_MODE`; the proposed
[ADR 0053](adr/0053-approval-settings-per-bot.md) (the owner's
correction the same day: configurable per bot) gives every bot its own
approval settings. Every "needs approval" or "waits for approval" in
this document describes a category in **manual** mode; "manual mode"
and "auto mode" elsewhere mean the acting bot's category for that
action.

- **Per-bot categories.** A bot's policy has exactly seven fields, each
  `"auto"` or `"manual"`: `commands` (risky `/run`, `/read`, and
  `/write`, typed or from the agent, and since
  [ADR 0062](adr/0062-mcp-servers-assigned-to-bots.md), proposed, every
  agent `/mcp call`, connected accounts included), `computer` (every `/computer`
  action, the agent's screen observations included, and since
  [ADR 0079](adr/0079-browser-for-bots-on-a-node.md), proposed, every agent
  `/browser` action), `channels` (the
  agent's risky `/say` and `/react`), `soul`
  (the agent's SOUL `edit` and `link`), `skills` (`/skill enable`),
  `schedules` (`/schedule create` and `upgrade`), and `bots` (`/bots
  send` and `delegate`). It is the setting `bot.<id>.approvals` (see
  Settings and Approval settings in
  [Implementation boundaries](#implementation-boundaries)), set in the
  app under Settings → Bot settings → the bot → Approvals.
- **Fallback.** `CROFFLE_APPROVAL_MODE`, read once at startup, is `auto`
  (the default while unset) or `manual`; any other value, empty
  included, stops the engine. It applies, to all seven categories, only
  to a bot without a stored policy; a stored policy always wins. An
  engine started with `manual` keeps asking for every bot until a bot's
  approvals are saved.
- **When it is read.** The `risk` classifier runs first, in both modes,
  for typed commands and for the agent's node and channel requests; an
  action it allows takes the allowed route without reading a policy.
  Every action that could be gated reads its bot's effective policy at
  that moment, so a saved change applies to the bot's next such action,
  also later in a turn already running. A typed command follows the bot
  of its direct chat, or in a group chat the bot it addresses (the lead
  without a mention, or a single leading mention,
  [ADR 0063](adr/0063-group-chat-bots-with-direct-chat-tools.md),
  proposed; with several, a typed command is refused,
  [ADR 0064](adr/0064-several-group-members-answering-at-once.md));
  the agent's tools follow the bot running the turn, also in
  group, scheduled, and automatic turns and a handoff's target.
- **Auto.** A new request in an `auto` category is decided at once,
  without a
  pending approval, card, `approval_requested`/`approval_approved`
  event, or OLLO push: a risky command typed in chat, `/computer`
  included, takes the route of an allowed one as the sending device;
  the agent's risky node and channel calls are logged as `ai_tool` with
  the exact action, `/run` only as a label
  ([Shell commands of the agent](#shell-commands-of-the-agent)), and
  dispatched as the turn's device; an agent SOUL
  `edit` or `link` is an ordinary `/doc` write; `/skill enable`,
  `/schedule create` and `upgrade`, and `/bots send` and `delegate`
  take effect at once, logged as `ai_tool` with the verb and operation
  (for example `/schedule create`) and a `result` `ok` or an
  `error` fault code (approval `0`), with an approved `croffle.approvals`
  row holding the exact approval text, the turn, and the turn's device
  as requester and decider, written in the operation's transaction.
- **Unchanged in both modes.** Device and node authentication, pairing,
  node grants and the node's own root and scope checks, the secret
  guard, parsing, validation, and limits, the running-turn, lease, and
  cancellation checks, revocation (which still deletes a device's
  schedules), the channel room and sponsor checks, an automatic turn's
  ban on changing schedules and starting or cancelling handoffs, and
  automatic learning never writing SOUL or enabling a skill. The
  classifier decides what is risky the same way in
  both modes; the policy decides only whether a gated action waits.
- **Tradeoff.** In an `auto` category no human checks anything before
  it runs (with all seven `auto`, the default, none of the following):
  destructive, credential-reading, privilege-raising, and
  data-transferring commands on a node; Computer Use input on the
  node's logged-in screen, with nobody watching; anything on the sites a
  bot's browser is signed in to; sensitive-looking text
  posted to a linked channel room; SOUL rewrites; standing skills; and
  schedules. Prompt injection through external data the agent reads
  (channel messages from `/recent`, node output, files, web pages,
  documents, chat history) can cause all of these. Scheduled prompts
  and waking reminders run unattended with the creating device's
  authority, again on every occurrence, and their risky actions run
  too, until the schedule ends, is cancelled, or the device is revoked;
  handoffs to other bots start their turns the same way, each under
  its target bot's own approvals. The remaining
  limits are node scopes and roots (grant `shell` and `screen` only where that is
  acceptable), revocation, and the secret guard. Any active device can
  switch any bot's categories to Auto.
- **Opting into manual.** Set a bot's "Approval mode" to Manual, or
  single categories under "Customize approvals", in Settings → Bot
  settings; it applies from the bot's next gated action without a
  restart. For bots nobody has configured, set
  `CROFFLE_APPROVAL_MODE=manual` in the engine's environment (in the
  Compose stack, in `.env`) and restart the engine. Only new decisions
  follow a change: requests already pending stay pending and are
  approved, denied, or expire as before, and switching a bot or a
  category to Auto never approves anything retroactively.
- **Who may change it.** Any active paired device, like a model order;
  each save is a `settings_changed` event every device sees. Approving
  identities are unchanged: a manual request is decided by an active
  device, and an auto decision records the turn's or the typing
  device.

## M2 risky actions

The `risk` module (`engine/src/risk.rs`, whose module documentation is the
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
  `awk`, `sed`, or containers. Backslashes are taken literally and heredoc
  bodies are classified as commands, which errs toward approval.
- **Execution.** In M2 no node existed and every authorized action ended
  with "node unavailable". Since M3 the engine still never executes action
  text itself; it sends released actions to a node
  ([M3 nodes](#m3-nodes)). Approval never widens a node's scopes or root.
- **Shared approval.** Any active device can approve, including a stolen
  but not yet revoked one, until it is revoked in the app (M4) or with the
  operator CLI.

## M3 nodes

[ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
(proposed; node trust, transport, and viewing defaults approved by the
owner) adds self-hosted nodes. The details are in the
[implementation table](#implementation-boundaries). Known risks:

- **Shell scope is the OS user's authority.** A granted and locally
  offered `shell` scope lets every active device run any command as the
  user running `croffle-node`; only classified risks wait for approval,
  and only in manual mode ([Approval mode](#approval-mode)).
  The cleared environment, closed stdin, 10-second limit, process-group or
  job cleanup, and output bound limit one command; they do not stop it
  from reading or changing anything that user can, using the network, or
  starting processes that leave the group or job. The root directory is
  only the working directory for shell commands. Run the node as a
  dedicated, unprivileged user on a machine you are willing to hand over,
  and offer `shell` only where that is acceptable (`CROFFLE_NODE_SCOPES`).
- **Files scope is confined to the root.** It is the narrower capability,
  but anything inside `CROFFLE_NODE_ROOT` can be read and replaced. Keep
  credentials and the node state file out of it (the node refuses a state
  file inside the root).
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
- **A screen can open on its own**
  ([ADR 0071](adr/0071-nodes-in-settings-and-a-floating-screen.md),
  proposed; noted here as
  [ADR 0012](adr/0012-security-principles.md) recommends). When a bot in
  the open chat really uses a node's screen, or its browser since
  [ADR 0082](adr/0082-one-screen-for-computer-and-browser.md) (proposed),
  the app opens the live view without a tap.
  - *No new access.* It uses the same connection, device key, and
    `screen` or `browser` grant as "Preview"; the engine checks both when
    it opens and every 2 s. Any device that can receive the trigger could
    already open that view by hand, and no scope is widened.
  - *Only a real call.* The trigger is the engine's `ai_screen` event,
    written after the task of an AI turn's input, observation, or browser
    action went out on the node's link, never for a pending, denied, or
    refused one, a turn that already ended, a shell or file action, a
    typed command, or what a user does in the live view. Message text and
    tool output cannot produce it. The app acts only on one that arrives
    live for the open chat in a visible, focused window, not on replayed
    events. These app conditions are a view rule, not a boundary.
  - *Identifiers only.* The event holds the turn's cursor, the node's
    ID, and whether it was the browser, no action, address, coordinates,
    text, window name, or image. Like every event it is stored and every
    active device sees it, so the log tells which turn used which node's
    screen or browser, and when.
  - *View-only.* It never starts a takeover; that needs the expanded view
    and "Take over" or, for a browser, "Take control". Only the second
    stops the bot meanwhile.
  - *What remains.* Whatever is on the node's screen or the bot's page,
    signed-in sites such as mail included, may appear on a device while
    others can see it, and stays until 30 s after the work ends. A
    computer's open view holds the node's only viewer slot, so another
    device may be refused meanwhile. Hiding the page closes the view,
    unless it is pinned or expanded, and "Stop preview" keeps the
    computer and the browser closed for that turn. No setting turns this
    off.
- **Screen observations send the screen to the AI vendor.** With Cua
  Driver configured and `screen` granted, the agent can capture the
  whole primary desktop, list every window, and read any window's
  accessibility tree ([ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md),
  proposed), by default without asking, also in an unattended
  scheduled turn. Whatever is on screen goes into the image: passwords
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
  remembers is numbers, times, and one image digest in memory until the
  reply ends.
- **Step screenshots in chat**
  ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md),
  proposed) copy the live view that the page already shows, so they can
  hold the same passwords, mail, or codes, and stay in the chat after the
  live view moved on. They are off by default, on each page anew, never
  taken while the user has control, and kept only in that page's memory,
  the newest 12, until the choice is turned off, the chat is left, or the
  page is reloaded or closed. The app does not store them or send them to
  the engine or a model. Whoever sees or controls that page can still
  copy them.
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
  and Accessibility to the terminal app that started the node, so those
  grants also cover every other program that app runs. This path never
  reaches the AI agent: `computer` actions and screen observations still
  need Cua Driver, and in the default auto mode they run without asking.
- **Cua Driver.** It is a separate, MIT-licensed program that
  runs with the node user's desktop rights. Its upstream telemetry is on by
  default (turn it off with `cua-driver telemetry disable`) and its default
  permission mode (`standard`) is promptless. On Linux and Windows croffle
  does not install, update, pin, or verify it. On macOS
  `node/install-macos.sh` installs the pinned, unmodified 0.78.0 app or
  keeps an existing one signed by Cua AI at 0.78.0 or later, the Mac
  bundle has the same 0.78.0 app beside `croffle-node`, and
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
  writable only by you. On macOS the driver's Accessibility and Screen
  Recording grants belong to `CuaDriver.app`, not to croffle, and
  cover every program that uses that driver. While the driver runs, any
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

## Browser node

[ADR 0079](adr/0079-browser-for-bots-on-a-node.md) (proposed; the owner
approved the direction) gives each bot a browser on a node. The details
are in the [implementation table](#implementation-boundaries). Known
risks:

- **Signed-in sites.** By default the agent acts without asking wherever
  its browser is signed in: it can send, buy, publish, or delete, also in
  a scheduled turn nobody watches. The built-in guidance tells it to do so
  only when asked, which is not a control. Set the bot's "Computer use" to
  Manual, or sign its browser in only to accounts you would hand over.
- **Hostile pages.** Everything on a page is untrusted text the model
  reads, and can try to steer it, also into its other tools.
- **What reaches the AI vendor.** Page text goes there with
  credential-shaped lines withheld, a heuristic. Screenshots go unfiltered
  and stay in the CLI's session files, like screen observations.
- **Typing secrets.** Take control and type passwords yourself: what you
  type goes through the engine to the node and is not logged, stored, or
  shown to the model. On plain `http` it crosses the network in clear, as
  do the pictures. Once control is returned the bot can use the signed-in
  page and read what it shows.
- **Every active device** can watch and control every bot's browser. An
  approval card does not show typed text, only its length.
- **A page can appear on its own.** When the bot uses its browser, the
  open chat shows it live without a tap (see "A screen can open on its
  own" [above](#m3-nodes)).
- **Separation between bots** is by profile directory. Everything in the
  container runs as one OS user, so code that escapes Chromium's sandbox
  can read the node key and every bot's sign-ins. That is why it is a
  container of its own, away from the engine's AI logins and PostgreSQL.
  Do not add `shell`, `files`, or `--no-sandbox` to it.
- **Sandbox on the host.** The extra seccomp rules let this container
  create user namespaces, which widens the kernel surface it can reach;
  the alternative is Chromium without a sandbox.
- **Network.** A bot or a page can reach every address the Docker host
  can, the LAN included, and Caddy as an unpaired client. Loopback and
  link-local addresses are refused by their address and by the name
  `localhost`, not for another name that resolves to them.
  `deploy/compose.isolated.yaml` does not cover this container. Limit it
  with [host firewall rules](ai-engines.md#restricting-egress).
- **Stored sign-ins.** The `browser-profiles` volume holds live cookies,
  not encrypted by croffle. Treat it as a secret. Revoking the node does
  not delete it, and does not sign out any site.
- **Not verified.** The automated tests use mock nodes, not a real
  browser, site, or model.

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
- **Origin binding.** Browser storage, and the native shell's single
  trusted origin, are bound to scheme, host, and port. Opening the engine
  under another address, port, or scheme starts unpaired; pairing there
  creates a second device, and the key stored under the old origin stays
  valid until it is revoked.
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
- **Native keychain.** The native shell stores the key only in the OS
  credential store and fails closed when it is unavailable. Any process
  that the OS lets read that store entry (for example the same user's
  processes on a Linux Secret Service without per-application access
  control) can read the key. The keychain commands are offered only to the
  main window on the configured engine origin; a compromised engine or
  plain-HTTP attacker who controls that origin's script can still call
  them.
- **Screen takeover.** Takeover sends the user's mouse and keyboard input
  to the node's desktop; preview is view-only, enforced by noVNC in the
  browser, not by the relay or the node, so it is a UI state, not a
  security boundary. The relay allows one viewer per node, but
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
  end-to-end demo, the native shell on a physical device, on macOS,
  Windows, iOS, or Android, or as a bundle (a release build ran on Linux
  under Xvfb with a throwaway Secret Service only), real OS credential
  stores, and mobile WebViews.

## M5 services

[ADR 0019](adr/0019-m5-channels-hosted-push-and-telemetry.md) (proposed;
the channel transport, command policy, room binding, OLLO login, and
telemetry defaults directed or approved by the owner) adds optional
channels, a proposed OLLO login and push interface, and telemetry. The
details are in the [implementation table](#implementation-boundaries).
Known risks:

- **Untrusted channel text in the conversation.** Anyone who can post in
  a linked room can put text into the default bot's conversation,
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
- **OLLO interface.** The login, push, and logout requests are a proposal
  tested against a mock; no OLLO service exists. The session token is in
  engine memory only, and a push says only that an approval is waiting.
  The OLLO service learns when approvals are requested; in the default
  auto mode none is requested, so nothing is pushed.
- **Telemetry.** Reports carry the event kind and the engine version; the
  collector still sees the engine's network address and the time of each
  report, which croffle cannot hide. Reports are sent only by the app,
  after an answered, enabled preference, to an operator-set endpoint; the
  app reports a crash only as the category `app_crash`, without message
  or stack.
- **Not verified.** Any real Slack, Discord, Telegram, OLLO, or collector
  call, real provider limits and error behavior, a deployment with
  egress, and push delivery to a phone.

## M6 AI CLIs and accounts

[ADR 0021](adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)
(proposed) replaces the M2 AI adapters, sealed credentials, and opt-in
CLI build. The owner directed on 2026-12-20 that both CLIs are present
by default without being redistributed, that login goes through the
CLIs, that no secret is ever stored in PostgreSQL, and that accounts are
multiple, per bot, and fall back in order. The details are in the
[implementation table](#implementation-boundaries) (AI accounts and
login, AI settings, Settings, AI runs, Actions and approvals).

- **Build arguments.** `INSTALL_CODEX_CLI` and `INSTALL_CLAUDE_CLI`, each
  `0` or `1` (default `1` in the Dockerfile and Compose); any other value
  fails the build. Compose passes only these two from the env file. With
  both `0` the build downloads no CLI.
- **Sources and checks.** Codex (OpenAI, Apache-2.0, with bundled
  third-party components such as ripgrep, bubblewrap, and GStreamer
  libraries) comes from the official GitHub release package for
  `x86_64` or `aarch64` Linux, checked against a SHA-256 pinned per
  architecture in `deploy/engine.Dockerfile`, and is installed to
  `/opt/codex`. Claude Code (Anthropic, proprietary) comes from Anthropic's
  release bucket; its release manifest signature is verified against
  Anthropic's signing key fingerprint pinned in the Dockerfile, then the
  binary against the SHA-256 in that manifest. Versions are pinned as
  build arguments (`CODEX_CLI_VERSION` 0.179.0, `CLAUDE_CLI_VERSION`
  2.1.352); a version change needs matching digests and a new check of
  the flags, schemas, and login output the engine relies on. Only
  `amd64` and `arm64` are supported.
  Build-only tools (curl, gpg, jq, and others from Debian, unpinned) stay
  in a throwaway stage. The build runs each CLI's `--version` as the
  non-root user with an empty environment; it performs no login.
- **No redistribution.** An image built with either CLI contains
  third-party software (Claude Code is proprietary) and is for the
  operator's own machine: never push, publish, or share it. Nothing
  enforces this except documentation and the absence of any publishing
  step. The VM image build passes `0` for both arguments explicitly, so
  its bundle never contains these CLIs.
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
  `_`, `-` and no `key=value` pair, the form the pinned 2.1.352 printed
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
  signed in. No browser is opened (`BROWSER=true`). Whoever completes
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
  environment on any turn, approval policy `never`, sub-agents and web
  search off by thread config, and its shell and other optional
  features disabled by flag (code mode, a clock, and a few message
  tools remain; see AI runs); Claude Code as an SDK-type
  MCP server answered by the engine, with built-in tools off, settings
  files and hooks ignored, slash commands off, and every other
  permission request denied. These switches come from the pinned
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
  Only a single automatic step (a bot following `ai.default`, a migrated
  M6 choice that never named accounts, or "All <provider> accounts"
  kept as the only step) follows every account of its provider, so a new
  account of that provider joins it. Removing an account drops its steps
  and an emptied list becomes the unbound Auto step, which runs nothing
  until a device binds it to an account
  ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md)); a
  migration or the quick switch never adds an account nobody chose. A
  chat's model,
  effort, or Fast mode override reaches only the first step, so it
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
  its model list (`POST /api/ai/models`) starts that account's CLI
  without a prompt, and the CLI may contact its vendor to answer; the
  engine trusts the list only as far as the sanitizing rules go (see
  AI accounts and login). Subscription terms remain the
  operator's risk.
- **Unverified.** No engine image with the CLIs was built or run as part
  of the M6 work (M7's start check has since built one and started and
  cancelled both logins in it, see
  [M7 sign-in from chat](#m7-sign-in-from-chat)), and no test logs in
  or calls a vendor's model. The quality runner tests the engine only
  against fake `codex` and `claude`
  executables written from the pinned versions' schemas and help text.
  The implementers reported running the pinned binaries without an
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

### Shell commands of the agent

Proposed in
[ADR 0088](adr/0088-shell-commands-kept-out-of-the-shared-log.md). It
reduces what the shared event log holds; it does not make the shell safe
or keep every secret out of the log.

- **What is logged.** A `/run` of the agent that needs no approval is
  `ai_tool` `/shell <op>` with one of eight fixed words, then `result`
  `Command succeeded`, `Command failed`, or `Command finished`, or
  `error` with a fault code. The command, its arguments, the node, and
  the output never enter these events, also when the command fails.
- **What still holds commands or output.** A `/run` typed in chat and its
  output; a `/run` that waits for an approval, with the exact command on
  the card, and its output; the paths and contents of `/read` and
  `/write`; and anything the agent repeats in a reply. The secret guard
  checks all of these, by shape only.
- **Who else gets them.** The CLI receives the guarded output as before,
  so commands and output go to the AI vendor and can stay in the CLI's
  session files in the account's profile directory.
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
- **Less to check afterwards.** The log no longer tells which command ran
  or on which node. Manual shows a command before it runs, but only a
  risky one.

## M7 sign-in from chat

[ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md) (proposed) moves the
M6 login into the chat; the engine rules above (Login flow, Ending a
sign-in, Status probe) apply unchanged to every entry point.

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
  It never overrides an explicit choice, needs the starting device to
  be active, and is announced by a `settings_changed` event and in the
  chat.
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
  it passed on 2026-12-20 against the M7 image built from this source,
  for both CLIs and their retries, with clean scans and no setting
  changed (reported by the maintainer's run). During M7 the implementers
  reported running the pinned `claude auth login --claudeai` from a
  built engine image in a throwaway profile, stopped before any sign-in,
  which showed the `claude.ai` link form above; Codex's need for an
  existing `CODEX_HOME` was observed in the running development
  container, also without credentials. Completing a real
  sign-in, Claude's pasted-code step, the signed-in status output, and
  everything after it are unverified.

## Bot documents

[ADR 0031](adr/0031-bot-documents-memory-and-search.md) (proposed) gives
each bot documents in PostgreSQL, two of which, SOUL and MEMORY, are
loaded into every new AI session. The owner directed the storage, the
local embeddings, a separate automatic review, and that no UI is part of
it; the owner agreed that the agent changes SOUL only with approval and
the review never does. Since the owner-directed default of
[ADR 0046](adr/0046-automatic-approval-by-default.md) (proposed), the
approvals below apply in manual mode; in the default auto mode the
agent's SOUL changes, skill activations, and schedules take effect
without one ([Approval mode](#approval-mode)). Details are in the
[implementation table](#implementation-boundaries) (Documents API through
Chat notes) and in [documents.md](documents.md).

- **Identity changes.** SOUL shapes every reply of the bot. Any active
  device may rewrite any bot's SOUL, the same trust as approvals. The
  agent may propose a change, but each edit or relink of SOUL waits for
  an approval whose text is the exact action; an agent misled by
  something it read can still propose a harmful identity, so read the
  approval before granting it. In auto mode the change is written at
  once.
- **Persistent injection.** The agent writes MEMORY and other documents
  without approval, and Capture
  ([ADR 0090](adr/0090-capture-consolidation-and-skill-learning.md),
  proposed) adds to MEMORY and topic documents from the conversation. Text
  the agent read (web pages, node output, files, and channel messages
  pulled with `/recent`) can reach a reply and, when the agent saves it, a
  document, and then every future session of the bot. For Capture, the
  engine demands a quote from the user's own message. That keeps text that
  stands only in a reply from serving as evidence, but the quote does not
  prove that the note follows from it, and what the user pasted into a
  message counts as the user's words. Beyond that, the
  prompt marks everything as data, and every write keeps the previous
  version with its actor and sources, so a device can find and revert
  it. None of this is a filter.
- **Learned skills** (ADR 0090). Skill Learning is off by default because
  a skill guides every later turn. It writes only disabled drafts, never
  over a skill that is enabled, written by hand, or edited, and the
  engine never enables one. What remains: replies can repeat injected
  text, so a draft can contain a harmful step; and where the bot's
  "Skills" approval is Auto, enabling it in a chat shows no approval, and
  only guidance keeps the agent from doing so unasked. Read a draft before
  enabling it, and set "Skills" to Manual to see the exact text first.
- **Notes for one chat** (ADR 0090). `/thread` keeps a text out of the
  bot's other chats, other bots, search, and automatic learning. It is no
  secret store: the text is in clear in the database, the messages stay in
  the chat's log, which every active device can read, and both reach the
  bot's vendor. The engine does not stop the agent from repeating a note
  elsewhere when it writes a document, a brief, or a channel message; only
  the guidance does.
- **Confidentiality.** Bodies are stored in clear in PostgreSQL and in its
  backups, like chat. SOUL and MEMORY are sent to the bot's vendor at the
  start of every session, documents the agent reads during a turn are
  sent as tool answers, and the automatic reviews send shortened
  conversation text through the bot's own steps, so with steps of both
  providers a second vendor may receive it. Capture sends MEMORY along,
  Skill Learning the bot's skills. Every active device can read every
  bot's documents. The secret guard refuses credential-shaped text in
  every field, but it is a heuristic: keep secrets out of documents.
- **MEMORY and USER in Discord and Slack.** Answers there can use both if
  you turn it on, which can disclose them to the whole room. See
  [Channel connections](#channel-connections).
- **Shared USER profile**
  ([ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md),
  proposed). USER is the one document every bot reads: it reaches the
  vendor of every bot at the start of each direct session and after
  each change, so with bots on both providers both vendors receive it.
  Any active device and any bot's agent in a direct chat may rewrite it
  without an approval, so injected text that misleads one bot's model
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
- **Quiet memory steps**
  ([ADR 0067](adr/0067-natural-replies-and-quiet-memory-steps.md),
  proposed). The chat shows no step for a `/memory` read, edit, or link
  or a `/doc context` while it runs or after it succeeds, so a change of
  MEMORY or USER, or of SOUL where its approval is automatic, made after
  misleading text is not visible in the conversation when it works.
  Failures, turns stopped or failed before a result, and every approval
  stay visible, a SOUL change in manual mode still waits for its
  approval, and `document_changed`
  events and the stored versions with actor and turn remain how a device
  finds and reverts a change. The label only tells that the call
  concerned the bot's own memory or USER; it is chosen from the turn's
  bot, never from document text, and permissions do not depend on it.
- **Bot isolation.** The device names the bot; the agent never does, and
  the engine uses the bot of the running turn. Links and sources across
  bots are refused by the engine and by composite foreign keys. Nodes and
  channels have no document access.
- **Skills** ([ADR 0039](adr/0039-agent-history-task-skill-and-node-tools.md),
  proposed). A skill is a procedure the model may follow in every later
  turn, so the agent can only draft it; it becomes active only after an
  approval that shows its exact text, and only for that version. Any
  edit deactivates it, so text written later from untrusted input cannot
  ride on an earlier approval. A misled approval still gives lasting
  influence until the skill is changed or disabled; a skill grants no
  permission, approves nothing, and does not lift the built-in rules,
  but the model may still follow it wrongly. Any active device can
  approve, like other approvals. In auto mode the agent activates a
  skill itself, so injected text can become standing guidance with no
  review. Titles and summaries of active skills
  are sent to the bot's vendor with every message.
- **Chat history** (ADR 0039). `/history` returns earlier messages of the
  same conversation to the model as quoted, untrusted data. Those
  messages can contain text the user pasted or the assistant repeated
  from untrusted sources, and reading them sends them to the vendor
  again. There are no dates, and document sources name whole messages,
  so neither proves where a single fact came from.
- **Node discovery** (ADR 0039). `/nodes` exposes node IDs and scopes to
  the model, never names, and a `tools/list` reply is reduced to known
  tool names, so node-supplied descriptions and schemas never reach the
  model. Listing changes nothing; using a node still takes a normal
  action with its scope checks and approvals.
- **Schedules** ([ADR 0044](adr/0044-scheduled-reminders-and-prompts.md),
  proposed). A schedule is standing work that runs without the user
  present, so the agent can only request it: every one needs an
  approval showing its exact text and timing, and the built-in guidance
  tells the agent to ask only on the user's explicit request. A misled
  approval still yields repeated reminders or AI turns until the
  schedule ends, is cancelled (by the agent or with
  `POST /api/schedules`), or its approving device is revoked. A
  scheduled prompt acts with the approving device's authority but no
  more: in manual mode risky actions still wait for a live approval (in
  auto mode they run unattended), and it cannot
  create or cancel schedules. In auto mode the agent creates schedules
  without asking. Every prompt occurrence is a model call on
  the bot's accounts and sends the text to the vendor; schedule texts
  are stored in clear like chat. Any active device can approve, list,
  and cancel, like other approvals. An occurrence lost to a crash right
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
  checked by a human. Only the brief crosses, never history or
  documents. Results come back only through the report turn, framed as
  untrusted data; a target's reply can still carry injected text the
  source model may follow, and both briefs and results go to each
  bot's vendor and are stored in clear like chat. Automatic turns
  cannot start handoffs, which bounds a run to one level and at most 4
  targets plus one report per user turn, but a delegation still
  multiplies model calls. Revoking the approving device deletes the
  handoff and its jobs, and turns already running fail at their own
  revocation check; `cancel` stops only what has not started.
- **Group chats** ([ADR 0047](adr/0047-chat-explorer-and-group-chats.md),
  [ADR 0063](adr/0063-group-chat-bots-with-direct-chat-tools.md),
  proposed). A group turn is never given the answering bot's MEMORY or
  other documents, nor the shared USER profile
  ([ADR 0060](adr/0060-one-user-profile-shared-by-every-bot.md),
  proposed), as context, but it has the bot's `/doc` and skills like a
  direct turn, so a request in the room can read or change them; see
  [Chat explorer and group chats](#chat-explorer-and-group-chats).
- **Embedding service.** Opt-in (`deploy/compose.semantic.yaml`). The
  container sees the text of every chunk and every search, but only on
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
  on the bot's account, bounded in size and charged for at most 3 attempts
  per batch. Capture is on by default and can run after every six turns;
  `CROFFLE_IDLE_REVIEW=0` turns it off, with Consolidation, which makes no
  model call. Skill Learning is off by default. There is no cap on calls
  per day.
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

## Chat explorer and group chats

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
  permissions as in direct chats, it otherwise has every tool of a
  direct turn under the acting bot's own approval policy, and a typed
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
  the lead, or by every member its leading mentions or `@all` name,
  concurrently
  ([ADR 0064](adr/0064-several-group-members-answering-at-once.md),
  proposed); every mention must match exactly one member. A bot that
  alone answers a message may bring in other members with `/room call`
  ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md),
  proposed) or ask them, visibly in the room, by starting its finished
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
  its first message, and Organize files loose chats into folders from
  their titles. Both are model output that injected text can shape; they
  get the same checks as a rename, are shown only as text, cannot
  replace a title a device set, and can do nothing but name and file
  chats. Organize also groups chats by shared words in the engine; for a
  chat still titled "New chat" it uses the excerpt the list shows, so a
  folder's title may repeat a word of it. Archiving
  hides and deletes nothing; every active device sees
  and may change the whole tree, and no chat data is kept in the
  browser. Since
  [ADR 0057](adr/0057-archived-chats-in-settings.md) (proposed) the
  app hides an archived chat's conversation until it is restored from
  Settings; that is a view rule, not access control: the engine still
  returns archived chats in the tree and serves their sessions to any
  active device, and restoring is a tree change any of them may make.
- **What the helper model sees.** The opening message of every new chat
  goes to the helper's account as well as to the chat's own bot, and
  Organize sends the saved titles of up to 150 chats, with any bots, in
  one request, never a message or the excerpt shown for a "New chat";
  excerpts are compared only in the engine. That account may belong to
  another vendor than the chat's bot, and Automatic may pick any
  signed-in account. To bound it, choose a fixed account in Settings →
  Other → Helper model; a chosen account is never replaced by another.
  Titles cannot be turned off on their own; with a chosen account that
  is signed out, nothing is sent.
- **Chats with the same bots.** A group exists only as one chat
  ([ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md),
  proposed). Each chat is its own session and room: a turn's transcript
  and `/history` cover only the current chat, never another one with the
  same bots. The order of chats and folders in "Chats" is shared tree
  state any active device may change, like titles, and holds no chat
  content.
- **Rollout.** Older engines assume one session per bot and know
  nothing of group routing or isolation; an older engine still writing
  to the database after migration `0026` could treat a group or a
  second chat as a plain direct chat. Stop every older engine before
  creating them. A mixed-version upgrade was not tested.

## Engine secret key

[ADR 0078](adr/0078-one-engine-secret-key.md) (proposed; the owner
approved the direction, the details are drafted). The engine has one
secret key. It encrypts what you enter or sign in to under Settings →
Connections, in files on the `ai-profiles` volume:

| Directory in the AI home | Content |
|---|---|
| `mcp-oauth/` | OAuth sign-ins to [MCP servers](#mcp-servers) |
| `integrations/` | API keys of [integrations](#integrations) |
| `channels/` | Tokens, signing secrets, and URLs of [channel connections](#channel-connections) |

It does **not** encrypt the Codex and Claude Code logins on the same
volume, chats, or documents. It does not replace `POSTGRES_PASSWORD`,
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
  only. An API key or channel secret entered over plain HTTP crosses the
  network in clear (see
  [Local network transport](#local-network-transport)). Signing in to an
  MCP server still needs the app over `https`, or on `localhost` or a
  loopback address. MCP and integration sign-ins also need a web browser
  instead of the desktop app, and for the `https` profile one that trusts
  Caddy's local CA.

**Startup fails closed.** The engine does not start when the key is
malformed, missing although encrypted entries exist, or not the one they
were encrypted with. The log says which, never with a value. It does not
generate a new key in that case. There is no rotation.

### Back up the key

Keep two backups apart: the data (`ai-profiles` and the database) and the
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
   matching database, from a backup.
3. **No usable backup of the file.** Move only that file out of the way,
   with the engine stopped, and keep it until everything works again. The
   log names its directory. The file name is the entry's `generation`:

   ```sh
   pg() { dc exec -T postgres sh -c 'export PGPASSWORD="$POSTGRES_PASSWORD"; exec "$@"' sh "$@"; }
   sql() { pg psql --username=postgres --dbname=croffle -c "$1"; }
   dc stop engine
   sql 'SELECT server_id, generation FROM croffle.mcp_oauth_grants'
   sql 'SELECT name, generation FROM croffle.integration_profiles'
   sql 'SELECT id, provider, generation FROM croffle.channel_connections'
   docker run --rm -v croffle_ai-profiles:/ai -v "<QUARANTINE_DIR>:/quarantine" busybox \
     mv /ai/<DIRECTORY>/<GENERATION> /quarantine/
   dc up -d engine
   ```

   If several files could be the damaged one, move one at a time and put
   it back when the engine still does not start. Do not delete database
   rows. Once the engine runs, sign that MCP server in again, use "Replace
   key" on that profile (a profile without accounts has to be removed and
   added again), or enter that channel connection's secrets again.
4. **The key is lost for good.** Nothing encrypted with it can be
   recovered. Stop the engine, set a new `CROFFLE_SECRET_KEY`, and move
   every file listed by those three queries away as in step 3. Then start
   the engine and renew every entry. Chats, documents, and AI logins are
   not affected.

A missing file does not stop the start; only its own entry has to be
renewed.

## MCP servers

[ADR 0062](adr/0062-mcp-servers-assigned-to-bots.md) (proposed) lets
any active device register remote MCP servers in Settings → Connections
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
  "Commands and files" approval. With the default Auto, no human sees a
  call before it runs, also in scheduled and other automatic turns. Set
  that category to Manual to see each call's server, URL, tool, and
  exact arguments first. Listing tools never asks, but still connects
  to the server.
- **Assignment is the boundary.** The engine, not the app, enforces it:
  `/mcp list` names only the bot's servers, and the assignment, the
  running turn, and the devices are checked again right before every
  request, also after an approval wait. "All bots" includes bots
  created later. Any active device can add, reassign (including to all
  bots), or remove a server; each change is a `settings_changed` event
  `mcp` that every device sees. Where the agent's tools are offered,
  `/mcp` follows the bot running the turn.
- **No secret URLs.** The only credential is an OAuth sign-in; there
  are no pasted tokens, headers, or client secrets. Names and URLs pass
  the secret guard, and user information, queries, and fragments are
  refused, but a token in a URL path cannot always be recognized;
  register no URL that grants access by itself. URLs are stored in
  clear, shown on every device, and in manual approvals.
- **One sign-in acts for every assigned bot.** A server's OAuth
  sign-in is the signed-in account's access, used by every bot the
  server is assigned to ("All bots" includes later ones), in every turn
  where `/mcp` is offered, automatic ones included, and with the
  default Auto approvals without anyone seeing a call. Sign in with an
  account and scopes no broader than every such bot may use, and set
  "Commands and files" to Manual where that matters. Any active device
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
  is exchanged once and never stays in the address bar. Sign-in works
  only on an `https` origin through Caddy (for example the `https`
  profile, where the browser must trust Caddy's local CA) or on
  `http://localhost` or a loopback IP; on plain HTTP over the LAN
  the engine offers no callback URL. With a client ID of your own,
  allow exactly the callback URL that Settings shows.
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
  disconnects. Disconnect and server removal make the engine forget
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
  provider sign-in page was used for OAuth either.

## Integrations

[ADR 0070](adr/0070-optional-integration-providers.md) (accepted) adds
an optional way to reach apps through an outside provider, for now only
Composio. The owner approved the direction and typing the project API
key directly in Settings; the rules below are drafted. Details are in the
[implementation table](#implementation-boundaries) (Integrations,
Integration API keys, Composio client, and Account choice rows). With no
profile, nothing is contacted and nothing changes.

- **One more company sees the data.** Composio is a cloud service. It
  holds the sign-in to every app you connect, and receives the arguments
  your bots send and the results they read, mail and files included.
  Its documentation says that this content is
  [kept in its logs for up to one year by default](https://docs.composio.dev/docs/security/data-retention),
  with an option on its side to stop that; croffle neither sets nor
  checks it. Results also go to the AI provider of the bot that asked,
  and, in a group chat, can reach the others through its reply.
- **The project key is wide.** Whoever has it can act on every account in
  that Composio project, outside croffle too, and bot assignments do not
  limit them. Use a project of its own for croffle, a project key and
  never an organization-wide user key, and separate projects (profiles)
  for things that must stay apart. If a key may have leaked, revoke it at
  Composio; removing the profile here does not.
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
  A project can hold connections of many people. Any paired device can
  list the active ones with app, display name, and alias, and add one with
  its own label and bots; no bot sees or gets any of them before that. Use
  a project only for croffle if its other connections should stay unseen.
  A private connection is added only for the user ID that Composio
  confirms as its owner, a shared one only if Composio lets the profile
  use it. When asked for a "Composio User ID", enter only that of a
  connection you may use: the project key opens it either way, so the
  check prevents a mix-up, not misuse by someone who has the key.
- **Assignment is per account and is the boundary.** A bot sees and calls
  only accounts assigned to it, never "all of Composio". "All bots"
  includes bots created later. Any active device can add profiles,
  connect, assign, and disconnect accounts, and answer which account to
  use, as with MCP servers and approvals.
- **Choosing an account is not approving a call.** With two or more
  accounts of one app a bot has to ask which one, in every approval mode.
  With one it does not ask, and by default (Auto) its calls then run
  without anyone seeing them, sending mail included. Set "Commands and
  files" to Manual to see each call first, or give the bot no account it
  should not use alone.
- **No switching between accounts.** A call that fails, times out, or is
  refused is never repeated on another account. After losing one of two
  accounts a bot keeps asking about the other until you confirm it in
  Settings. After a timeout the outcome is unknown: check the app before
  asking again.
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
  offer no revocation: then the app may still list Composio as
  connected, so end it in the app's own security settings. A sign-in
  that was completed at Composio but not finished in croffle (cancelled,
  left for ten minutes, or cut off by an engine restart) stays in the
  Composio project too; delete it there, or add it with "Use existing".
- **Whoever opens the sign-in link decides the account.** The link goes
  only to the device that started it, but over plain HTTP someone on the
  network can read or replace it. Check the page's address before signing
  in, and the identity shown before finishing. For many apps Composio
  gives only a display name or nothing; croffle shows such a name while
  connecting but does not rely on it, so reconnecting such an account
  makes a new one without bots.
- **Isolation.** Under `deploy/compose.isolated.yaml` Composio is not
  reachable.
- **Not verified here.** The adapter was written from Composio's public
  documentation. No real Composio project, app account, or sign-in page
  was used, so that a session really cannot leave its one account is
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

- **Outsiders can talk, not act.** A message from Discord, Slack, or a
  webhook runs the owner bot's AI alone, in a fresh session without
  tools, nodes, `/mcp`, or other bots, and without SOUL, other chats, or,
  unless you turn them on (next point), MEMORY and the USER profile. The
  engine posts the answer to a place fixed by the rules, not by the
  model. This, not the wording of the prompt, is what limits prompt
  injection; an injected bot can still write something wrong or rude in
  that room.
- **Memory and profile in answers are off, and disclose when on.** For
  Discord and Slack, **Memory and profile** can give the run the answering
  bot's MEMORY, the USER profile, or both
  ([ADR 0089](adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md),
  proposed). Then every person listed by ID can ask for what is in them,
  not only you, and everyone who can read the conversation sees the
  answer. The bot is told not to recite them and not to take the sender
  for you; a model can be talked out of that. Neither the check for
  credentials nor "Channel messages" on Manual recognizes personal
  details. People admitted only by a role get answers without the notes,
  but their messages can be quoted when a listed person asks and can try
  to steer that answer, and they can read it. Turn it on only where you
  would tell everyone in the room yourself. Turning it off does not take
  back what was posted, and earlier answers can be quoted for up to 30
  days, unless the answering bot is changed. The run cannot change either
  document.
- **Another answering bot starts afresh.** Any active device can give a
  Discord, Slack, or incoming webhook connection to another bot without
  the token (ADR 0089). That turns memory and profile off in all its
  rules, removes the messages kept for quoting, and drops what is waiting.
  From then on messages go to the new bot's AI vendor; people on the
  platform are not told. Grants do not change, so the old bot can still
  post there until you remove its grant.
- **Closed until opened.** No room, person, or bot is allowed until it is
  listed, and a new connection only receives. A trigger such as "every
  message" does not widen who is allowed. On Discord a role admits
  everyone who has it, including people added to it later by the server's
  administrators; direct messages need a listed user.
- **Allowed people cost money and see answers.** Everyone on the list can
  use the owner bot's AI account up to the limit per minute, and everyone
  in the room sees the answer. The bot is told not to reveal the
  connection's instructions, but someone may still get it to: keep secrets
  out of them.
- **Room text goes to the AI vendor.** The message and the earlier ones
  quoted with it are sent to the vendor of the owner bot's AI and stored
  on the engine. croffle does not
  tell the people in the room. Messages that trigger nothing are dropped
  unless you set a retention time. While **Answer automatically** is off
  (receive only, the state of a new connection), no AI runs, but
  messages that would have been answered are recorded all the same. These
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
  channel itself, keep the lists short, and set a low limit per minute.
- **Lending a bot lends its name.** A croffle bot with **send** posts
  under the platform bot's name, also from schedules, and by default
  (Auto) without anyone seeing it first. Grant only what a bot needs, and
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
  instructions you typed for the webhook are trusted, and the run has no
  tools. Use a long random secret of its own for every webhook. The
  signature covers the body, not the delivery ID, so a captured request
  could be sent again under another ID. The engine therefore drops a
  delivery whose ID or content it has seen on that webhook, for as long as
  the webhook exists.
- **Public webhooks are one route, not the engine.** By default only the
  local network reaches `/hooks`. `CROFFLE_PUBLIC_HOOKS=1` admits public
  clients for `POST /hooks/{id}` alone, and only when the request came
  through the engine's proxy, with its key, over HTTPS. Never use
  `CROFFLE_ALLOW_PUBLIC=1` for webhooks; it opens every route. Publishing
  an address still exposes your proxy to the internet: forward only
  `/hooks/` there.
- **Outgoing webhooks** go only to the saved URL, over public HTTPS with
  the address checked and pinned, and without following redirects. What a
  bot sends there leaves croffle for good. In Manual, every such post
  waits for approval.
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
`/mcp`. The owner directed OAuth, a single address, and choosing the bot
while approving; the rules below are drafted. Setup is in the
[README](../README.md#connected-apps-other-ai-apps-talking-to-a-bot),
limits in the [implementation table](#implementation-boundaries). This is
the opposite direction of [MCP servers](#mcp-servers) and shares no token
or setting with it.

- **An app is not a device.** Its token opens only `/mcp`, never a device,
  node, or settings route, and a device key does not open `/mcp`. It
  reaches no chat, history, SOUL, MEMORY, USER, document, node, tool,
  approval, or other bot, whatever permissions it has.
- **The bot is chosen by you, once.** It comes only from the consent
  screen of a paired device and is stored with the connection. No URL,
  registration, tool argument, or refresh can name or change it. Browsers
  that are not paired see no bot names.
- **What an app may read.** The external profile (always), shared notes
  (with that permission), and the messages, answers, and task results of
  its own connection. The profile and notes are for outside eyes: every
  app connected to that bot may read them, and what an app has read stays
  with the app and its vendor after a disconnect.
- **The app's name proves nothing.** Any program can register as any name.
  All permissions an app asked for start checked. Check the redirect
  address on the consent screen, untick what it does not need, and
  approve only a connection you just started yourself; deny one that
  appears unasked. An address on `localhost` or a loopback address means
  a program on the computer this browser runs on, not which one: with a
  loopback IP address the app may pick another port at each sign-in, and
  the screen shows the one in use. PKCE keeps another program that
  receives the code from using it, but does not help when that program
  started the sign-in itself. Custom URL schemes are not accepted.
- **What an app writes is untrusted and does nothing.** Messages,
  information, and task requests wait for you and start no turn, tool, or
  approval. They may repeat text from a web page or repository that is
  meant to talk you into something; read information before publishing it
  as a note, because every app connected to the bot can then read it.
- **`ask` runs the bot's AI for a stranger's text,** alone, in a fresh
  session without tools, given only the question, the profile, and, with
  the permission, shared notes. The question, profile, and notes go to the
  bot's AI vendor and use its account. Prompt injection can make the
  answer wrong and can draw out any of the notes, but nothing else was
  given to it.
- **Tokens.** Access tokens last an hour; refresh tokens change at each
  use. A refresh token used twice ends the connection, since one of the
  users may be a thief. PostgreSQL holds only SHA-256 hashes of codes and
  tokens. Whoever copies an app's tokens has its access until you
  disconnect it.
- **Ending it.** "Disconnect" ends the tokens at once and deletes what was
  exchanged over that connection. Narrowed permissions apply from the next
  call, and a question still running is checked again before its answer is
  returned. Revoking the device that approved a connection ends it too.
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
  bridge network with outbound NAT; only the engine joins it.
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
  makes the `egress` network internal: no outbound access, no AI
  answers (only node actions typed in chat work), CLI logins and runs
  fail, and channels, OLLO, and reports cannot connect.
- **Not verified.** No Compose stack was started with or without egress
  as part of this work, and the firewall rules were not run.

## Local network transport

[ADR 0015](adr/0015-local-network-transport-and-ingress.md) (proposed)
trades transport security for easy local access. Known risks:

- **Plaintext.** HTTP and `ws://` on the LAN can be read and changed by
  anyone on the same network or Wi-Fi, or by ARP or DNS spoofing. Pairing
  tokens, device keys, chat, and approvals travel in clear; a captured key
  sees the whole shared conversation and can approve actions.
  Use it only on a trusted network; it is not safe on a hostile, shared,
  guest, or public LAN. The HTTPS profile covers only `localhost` on the
  host.
- **Integration and channel credentials**
  ([ADR 0084](adr/0084-integration-and-channel-credentials-over-http.md),
  proposed). Composio keys, bot tokens, signing secrets, and outgoing
  webhook URLs entered over plain HTTP travel in clear too. Whoever
  captures one can use it outside croffle, and revoking the device does
  not stop that: replace it at the provider. Someone who can change the
  traffic can also alter the page or the sign-in link. The app shows a
  note there but does not block. Prefer HTTPS with a certificate your
  devices trust, or enter them on the engine's own computer at
  `localhost`. A deployment reachable from the internet must use HTTPS;
  the engine does not enforce this when a credential is entered.
- **Not authentication.** The address policy keeps public addresses out;
  every device on the LAN still passes it. `/healthz` and `POST /api/pair`
  need no key; every other route needs a device key.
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
- **`CROFFLE_ALLOW_PUBLIC=1`.** Admits any address, including the public
  internet, over plaintext. Use it only behind your own TLS terminator
  that forwards with the proxy key; never publish the plain HTTP port to
  the internet.
- **iOS.** An iOS app connecting over `http://` or `ws://` needs an App
  Transport Security exception: `NSAllowsLocalNetworking` covers `.local`
  names, unqualified names, and IP addresses (iOS 17 and later no longer
  allow IP addresses by default). It also needs
  `NSLocalNetworkUsageDescription` and the user's local network
  permission. Browsers treat a LAN `http://` origin as an insecure
  context, so APIs such as Web Crypto `subtle` and service workers are
  unavailable there; `localhost` is exempt. Not verified on a device.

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
  prints a one-time pairing link: treat it as a secret.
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
  the OLLO, report, and embedding endpoints in your shell are not passed
  to it.
- **Build and run container.** The engine is compiled and run in the
  `engine` container as your host user and group, not root. It mounts
  `engine/`, `proto/`, `native/`, and `node/` read-only, plus read-only
  copies of the root Cargo manifests; it never mounts the repository
  root, so `.env`, `.env.hot`, and `.git` are not visible in it. Its
  writable mounts are `ai/` and `cache/` (Cargo downloads and build
  output) in the `croffle-hot` directory (mode `0700`). Building runs the
  build scripts and procedural macros of the locked dependencies with
  that access, and the container has outbound network access.
- **Optional browser node.** The `browser` profile of
  `deploy/compose.dev.yaml` adds a browser node and a private Caddy in
  front of the engine; neither publishes a host port. The browser is not
  on the database's network, but its outbound access is not filtered, so
  a bot or a page can reach the internet, the LAN, and this host, the Vite
  server included, unless a firewall blocks it. The risks under
  [Browser node](#browser-node) apply, and the project's
  `browser-profiles` volume holds live sign-ins: treat it as a secret.
- **Vendor CLIs in the development image.** By default the development
  image contains the pinned Codex CLI and Claude Code releases, downloaded
  and checksum-verified at build time. Like the engine image, it is for
  your own use only: never push, publish, or share it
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
- Keep push notification payloads to the minimum content needed.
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
- Certificate provisioning for public exposure
  ([ADR 0006](adr/0006-reverse-proxy-and-tls.md)).
- `Host` checks against DNS rebinding, and whether the iOS app
  connects by IP address or `.local` name
  ([ADR 0015](adr/0015-local-network-transport-and-ingress.md)).
- Mitigations for prompt injection from untrusted content. Since M6 the
  agent may pull recent channel messages as untrusted data
  ([ADR 0023](adr/0023-agent-channel-tools.md), proposed); they are
  never forwarded to it on their own. Messages of a channel connection
  do reach the AI on their own, in a run without tools
  ([ADR 0076](adr/0076-channel-connections-owned-by-one-bot.md),
  proposed).
- The real OLLO service interface, and the telemetry collector and its
  retention ([ADR 0019](adr/0019-m5-channels-hosted-push-and-telemetry.md)).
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
  chat from `/history` under prompt injection, and whether enabling a
  skill should also be possible from a device instead of only through
  an agent's approval request
  ([ADR 0039](adr/0039-agent-history-task-skill-and-node-tools.md)).
- Whether schedules should be created, listed, or approved in an app
  view, how a scheduled prompt that was approved under prompt injection
  is noticed, and whether schedules of an idle chat should expire
  ([ADR 0044](adr/0044-scheduled-reminders-and-prompts.md)).
- How an injected brief or result between bots is noticed, whether
  handoffs need an app view or per-bot allowlists, and whether the
  limits of `/bots` fit
  ([ADR 0045](adr/0045-check-back-reminders-and-work-between-bots.md)).
- Whether auto approval stays the default, and whether some actions
  (Computer Use, SOUL) or some bots or nodes should stay manual
  ([ADR 0046](adr/0046-automatic-approval-by-default.md)).
- Whether OAuth sign-in for MCP servers stays as drafted, key rotation,
  revocation at the provider on disconnect
  ([ADR 0068](adr/0068-oauth-sign-in-for-mcp-servers.md)), and a
  separate approval category or per-tool allowlists for MCP calls, and
  how an injected tool answer is noticed
  ([ADR 0062](adr/0062-mcp-servers-assigned-to-bots.md)).
- Whether calls to connected accounts need their own approval category,
  Manual for writes by default
  ([ADR 0070](adr/0070-optional-integration-providers.md)).
- Whether the drafted details of the engine secret key stay, and how it
  could be rotated ([ADR 0078](adr/0078-one-engine-secret-key.md)).
- Whether connected apps need a narrower way in from the internet than
  `CROFFLE_ALLOW_PUBLIC`, which permissions should start on, and whether a
  bot may ever see what these apps wrote
  ([ADR 0077](adr/0077-external-ai-apps-connect-to-a-bot.md)).
- Whether trusted people may ever use a bot's tools from Discord or
  Slack, and whether `CROFFLE_PUBLIC_HOOKS` stays
  ([ADR 0076](adr/0076-channel-connections-owned-by-one-bot.md)).
- Whether memory and profile in channel answers should be limited further,
  for example to direct messages or to one person
  ([ADR 0089](adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)).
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
  newer signed macOS app it has not reviewed, or bundle the driver on
  Linux and Windows too, and how its Windows and Linux support is
  verified ([ADR 0069](adr/0069-cua-driver-bundled-with-the-macos-node.md)).
- An Apple Developer ID and notarization for `croffle-node`, and where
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
  ([ADR 0088](adr/0088-shell-commands-kept-out-of-the-shared-log.md)).
- Whether agent screen observations get their own approval category or
  a stricter default, whether images should be masked before they leave
  the node, and how long CLI transcripts keep them
  ([ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md)).
- Whether a legal review of the Apache-2.0 node's independent wire
  implementation and of the VM image's AGPL binaries is wanted.
- Whether `croffle-proto` keeps rejecting unknown fields once a schema
  compatibility policy exists ([ADR 0003](adr/0003-transport-and-wire-format.md)).
