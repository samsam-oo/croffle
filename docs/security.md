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
| Event log and chat history | Contain conversations, memory, and tool output. |
| Channel credentials | Bot tokens for Slack, Discord, and Telegram. |

## Trust boundaries and key threats

| Boundary | Key threats |
|---|---|
| Local network ↔ Caddy ↔ engine | Plaintext HTTP and `ws://` read or changed by anyone on the LAN; forged `X-Forwarded-For`; requests that reach the engine around Caddy; outside traffic that looks local through NAT, VPNs, or tunnels; DNS rebinding from a website open on a LAN device. See [Local network transport](#local-network-transport). |
| App / browser ↔ engine | Stolen or brute-forced pairing tokens; replay of a used token; stolen device key; session hijacking; unauthenticated access to the exposed engine port; malicious input reaching the engine. |
| Node → engine (outbound connection) | Rogue node pairing with an engine; impersonation of an approved node; a node exceeding its approved scopes; a compromised engine abusing node access. |
| Engine ↔ AI CLIs | Leakage of CLI login files from the volume, a backup, or a copy of it; credentials or sign-in links in CLI output reaching events, the database, or logs; one account's CLI reading another account's profile; prompt injection from anything the model reads leading to tool calls that act on nodes; a compromised or updated CLI acting with the engine's network access. |
| Engine → network (default egress) | The engine and the CLIs reach the host's LAN, cloud metadata addresses, and any internet host; a compromised engine or CLI has the same reach. See [M6 engine egress](#m6-engine-egress). |
| Engine ↔ channels | Spoofed incoming events; leaked channel bot tokens; untrusted message content treated as instructions. |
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
  app only in the OS keychain, failing closed. Nothing else, and no chat,
  is persisted. This gives no protection against same-origin script or a
  plain-HTTP attacker
  ([ADR 0007](adr/0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys)).
- Nodes pair the same way and must be approved in the app with explicit
  per-node scopes (shell, files, screen).
- Permissions are open by default inside a paired engine; risky actions
  require approval. The owner directed on 2026-12-19 that approval follows
  a risk classification, not every shell command or write, and that any
  active device may decide; the classification itself is a proposed
  default ([M2 risky actions](#m2-risky-actions)).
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
[ADR 0022](adr/0022-node-onboarding.md), and
[ADR 0023](adr/0023-agent-channel-tools.md)
(all proposed; the owner approved parts of 0016, 0017, and 0019 as
defaults and directed the device key storage of 0018 and the main
points of 0021, 0022, and 0023), not decisions.
Node risks are summarized under [M3 nodes](#m3-nodes), app and device key
risks under [M4 app and device keys](#m4-app-and-device-keys),
channel, OLLO, and telemetry risks under [M5 services](#m5-services),
AI risks under [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts), and
network risks under [M6 engine egress](#m6-engine-egress).

| Surface | Behavior |
|---|---|
| Engine ingress | Before routing, the client address must be loopback, private IPv4 (the three RFC 1918 ranges), link-local (IPv4 RFC 3927, IPv6 `fe80::/10`), or IPv6 ULA (`fc00::/7`); IPv4-mapped IPv6 is checked as IPv4. Unspecified, multicast, and broadcast addresses are always rejected. With `CROFFLE_PROXY_KEY`, non-loopback peers must send exactly one matching `X-Croffle-Proxy-Key` (constant-time compare) and exactly one `X-Forwarded-For` holding one bare IP; peer and client both pass the policy. Without a key, any `X-Croffle-Proxy-Key` or `X-Forwarded-For` is rejected. `Forwarded` and `X-Real-IP` are always rejected. A loopback request without proof or `X-Forwarded-For` is allowed (health check). Every rejection is the same `403` `{"error":"forbidden"}`. Proxy headers are stripped after admission. |
| Engine HTTP | `GET`/`HEAD /healthz`: `200` when a database check succeeds within 2 s, otherwise `503` without error details. `POST /api/pair`, `GET`/`POST /api/bots`, `GET /ws`, `GET /api/nodes`, `POST /api/nodes/pair`, `POST /api/nodes/{id}/scopes`, `GET /api/nodes/{id}/screen`, `GET /api/devices`, `POST /api/devices/{id}/revoke`, `GET`/`POST /api/telemetry`, `POST /api/telemetry/report`, `GET /api/hosted`, `POST /api/hosted/login`, `POST /api/hosted/logout`, `GET /api/ai`, `POST /api/ai/accounts`, `POST /api/ai/settings`, `POST /api/ai/login`, `POST /api/ai/rename`, `POST /api/ai/remove`, `POST /api/ai/cancel`, the node link `GET /node`, and, when the web UI is loaded, `GET`/`HEAD /` and `/assets/{name}` are described below. Only the `POST` routes accept a body: `application/json` (else `415`), at most 1 KiB (else `413`), unknown fields rejected. On `POST /api/*`, `GET /ws`, and `GET /api/nodes/{id}/screen`, an `Origin`, when present, must equal the request origin (scheme `http`, or `https` when Caddy with a valid proxy key sends `X-Forwarded-Proto: https`; `Host` authority, default ports normalized), else `403`; an absent `Origin` (non-browser client) is allowed. API errors are `{"error":"<code>"}` with `400`, `401`, `403`, `409`, `429`, or `503`. Everything else gets a fixed JSON error (`400` query string, `404`, `405`, `413` body, `414` URI over 2 KiB, `431` over 64 headers or 16 KiB head, `503` after 10 s). HTTP/1.1 only, 10 s header-read timeout, at most 512 connections. No CORS headers; `nosniff` and `no-referrer` on every response, and `no-store` plus a `default-src 'none'; frame-ancestors 'none'` CSP on every response except where the web UI sets its own (see Engine web UI). No debug endpoints. |
| Engine web UI | `CROFFLE_WEB_ROOT` (at most 4096 bytes) names the built UI; unset means `web/dist` relative to the working directory, and the engine runs without UI when that directory does not exist, while a configured root that cannot be loaded stops startup. At startup the engine reads `index.html` and the regular files directly inside `assets/` into memory: names of ASCII letters, digits, `_`, `-`, and `.` (not leading, no `..`, at most 128 bytes) with a known media type (JavaScript, CSS, WOFF/WOFF2, SVG, PNG, JPEG, WebP, AVIF, GIF, ICO); directories, symbolic links, hidden and other files are skipped; at most 16 MiB per file, 64 MiB in total, and 1024 assets. Requests never touch the file system: `GET`/`HEAD /` serves the document and `/assets/{name}` an exact loaded name, both without a query string (else `400`); every other path, including unknown `/api/` routes, stays a JSON `404`, with no fallback document. The document has the CSP `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self' ipc: http://ipc.localhost; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'` (no inline script or style, no third-party origin; `ipc:` and `http://ipc.localhost` are the Tauri IPC endpoints), `no-store`, and `Cross-Origin-Opener-Policy: same-origin`; assets get `Cache-Control: public, max-age=31536000, immutable`; both get `Cross-Origin-Resource-Policy: same-origin`. Load errors name neither paths nor contents. |
| Pairing and device keys | `croffle-engine pair <device\|node> <base-url>` prints `<origin>/#pair=<token>` on stdout only. The base URL must be `http(s)://host[:port]` without credentials, path, query, or fragment; plain `http` only for `localhost` or loopback, private, link-local, or ULA IP literals. Tokens: 32 random bytes (64 lowercase hex), single-use, 5-minute TTL by the database clock, bound to their kind, stored only as SHA-256. `POST /api/pair` takes exactly `{"token","kind":"device"\|"node"}`, with `kind` mandatory and no other value accepted (proposed [ADR 0020](adr/0020-pairing-request-expected-kind.md)), and returns `{"id","key","kind"}`; the key (32 random bytes, hex) is shown once and stored only as SHA-256. The token is redeemed only when its kind equals the requested one, in the same statement that deletes it and creates the credential; a token of the other kind gets the same `401` `unauthorized` as an unknown, used, or expired one, stays unused, and creates nothing. Every redemption attempt, including malformed and wrong-kind tokens, counts against fixed 60 s windows in PostgreSQL: 10 per source (IPv4 address or IPv6 /64) and 100 in total, then `limited` without touching the token. Keys are checked against the database on every use: unknown or revoked → `unauthorized`, wrong kind → `forbidden`. A node starts pending, with no scopes, until it is granted some (see Node grants). `POST /api/nodes/pair` with exactly `{}` from an active device (node keys `403`) returns `{"token"}` (no-store), a node-kind token with the same format, lifetime, and hashing; at most 5 unexpired node tokens may exist when the app asks (tokens from the CLI count but are not limited), else `429` `limited`; the token is neither logged nor put into an event ([ADR 0022](adr/0022-node-onboarding.md), proposed). |
| Operator CLI | `croffle-engine devices` prints `id kind active\|revoked` per line, no keys; `croffle-engine revoke <id>` revokes once (idempotent; unknown ID fails); `croffle-engine grant <id> <shell,files,screen\|none>` sets the scopes of an active node (distinct lowercase names, comma-separated; `none` withdraws all; any other ID fails with `invalid`). There is no credential import (removed in M6); AI accounts log in through the app. Every command needs `DATABASE_URL`, applies migrations first, and exits `0`, `1` (failure), or `2` (usage). The CLI talks to the database directly and is trusted. Devices list and revoke through the app routes below (Device management). |
| Device management | `GET /api/devices` returns every paired device and node, revoked ones included, oldest first, as `[{"id","kind":"device"\|"node","revoked"}]`, never with key material. `POST /api/devices/{id}/revoke` with exactly the body `{}` revokes that device or node (the caller itself included) and returns it in the same form; repeating it is a no-op, an unknown or malformed ID is `invalid`. Both need `Authorization: Bearer <key>` of an active device (a node key gets `403`) and follow the JSON and `Origin` rules above. Live connections of a revoked key close at their next check (about 2 s). Any active device may revoke any device or node, the same trust as approvals and grants. |
| Shared conversation | One bot and session roster and one event log per engine; every active device sees all of it. `GET /api/bots` returns `[{"id","name","session_id"}]` (creating the default bot and session once) and `POST /api/bots` `{"name"}` returns `201` `{"session_id"}`; both need `Authorization: Bearer <key>` of a device (a node key gets `403`). Bot names are 1 to 64 characters without control characters; at most 64 bots (else `limited`). One AI turn at a time per session, held by a 65-minute database lease (a concurrent send gets `conflict`); turns of different bots and sessions run concurrently. A turn appends `ai_started` (empty text; its cursor is the turn and is stored on the session), `ai_tool` events for CLI tool calls, `ai_fallback` before each further account, coalesced `ai_delta` events of at most 16 KiB, and then either `assistant_part` events plus one `assistant` event whose texts together are the full reply, or `ai_cancelled` (empty) or `ai_failed` (a fault code: `unavailable`, `unauthorized`, `limited`, `invalid` for credential-shaped CLI text, rarely `conflict` or `forbidden`). Output beyond 4 MiB fails the turn with `limited`, without truncation; a turn lasts at most 61 minutes. `POST /api/ai/cancel` `{"session_id","turn"}` → `{"ok":true}` from any active device marks the running turn cancelled (`409` when `turn` is not the session's running turn); the turn checks for cancellation and for revocation of its device every 250 ms, kills the CLI, and ends with `ai_cancelled` or `ai_failed` `unauthorized` (no reply stored); a cancellation recorded before the end wins over a finished reply. At startup every open turn fails with `unavailable`, its pending CLI approvals are denied as `expired`, and its lease is freed; a turn left open by a dropped run is closed the same way when its session's next message arrives. Every stored event carries `actor_id`, set by the engine from the authenticated device. |
| Event log | `croffle.events` is append-only: a trigger refuses updates and deletes. A transaction-scoped advisory lock taken before cursor allocation keeps one writer across instances. Events are validated against the wire schema before storage. AI output is stored as coalesced `ai_delta` events (M6); there is no unstored delta. Text that arrives from a CLI, a node, or a channel passes the secret guard before it is stored (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)). Settings changes are `settings_changed` events whose text is the key. |
| WebSocket `/ws` | Upgrade with subprotocol `croffle.v1` required (else `400`), no query string, `Origin` checked as above. The first frame must be a binary `Authenticate` within 10 s (else `unauthorized`, close 1008). Text, malformed, non-canonical, or unexpected frames (including a second `Authenticate`) get `invalid` and close 1007; frames over 64 KiB drop the connection. Unknown or revoked key → `unauthorized`, node key → `forbidden`, cursor beyond the log → `conflict`, each with close 1008. The device is checked again before every delivery (each wake and each 2 s poll) and every action, so a revoked device is closed within about 2 s. Replay in pages of 100, then `Ready`. `SendChat` returns at once: each message runs as a background task that survives a disconnect, at most 8 per connection (else `limited`), and its reply reaches every device only as stored events (the `Delta` frame was removed in M6 and its tag reserved). 256 KiB write buffer, 10 s send timeout per frame. Errors carry only a code. |
| Actions and approvals | `/run`, `/write`, `/read`, and `/computer` chat text is classified by the `risk` module (see [M2 risky actions](#m2-risky-actions)); every `/computer` action needs approval. Risky actions wait for approval; any active device decides, the first decision wins, later ones get `conflict`, and the deciding device is recorded. Authorization is checked again before dispatch. The engine never executes action text itself: a released action becomes one MCP `tools/call` task for a node (see [M3 nodes](#m3-nodes)). The node's text becomes a `result` event (at most 16 KiB); a failure becomes an `error` event whose text is a fault code: `invalid` (malformed action or JSON, or the node rejected the request), `unauthorized` (device revoked), `forbidden` (the named node lacks the scope), `conflict` (no `@<id>` and more than one eligible node), `unavailable` (no eligible online node, timeout, disconnect, or a malformed or failed reply), or `limited`. Either carries the releasing device as actor and keeps the approval ID. At most 4 approved actions run in the background per connection; more get `limited`. CLI tool calls (M6) take the same path: the `croffle` tool's `{"action"}` must be one action of this syntax (at most 16 KiB, no NUL); plain text is `invalid`, `/say`, `/react`, and `/recent` go to the channel tools (see Channel commands), and text the secret guard refuses is `invalid` before anything is stored. Every write or dispatch first checks that the turn is still the session's running, uncancelled turn with a live lease (else `conflict`) and that the turn's device is active (else `unauthorized`). An allowed action appends an `ai_tool` event with the exact action (actor the turn's device) and is dispatched as that device; a risky one becomes an approval bound to the turn with a normal `approval_requested` event and waits without its own timeout (bounded by the turn), and once approved by any active device it is dispatched as the deciding device. Node output that the secret guard refuses becomes an `error` event `invalid` and returns nothing; otherwise the `result` event keeps up to 16 KiB and the CLI gets the node's text, and a failure or denial returns only the fault code to the CLI. A turn that ends, is cancelled, or is interrupted by a restart closes its pending approvals as denied with text `expired`, and a stale turn's approval cannot be dispatched. |
| AI accounts and login | `GET /api/ai` → `{"accounts":[{"id","provider","label","status","last_check","account_label"}],"bots":[{"bot_id","provider","model","accounts"}]}`: accounts by ID, `status` `unknown`, `signed_in`, or `signed_out`, `last_check` Unix seconds or `null`, `account_label` (an e-mail or user name the CLI reported while signed in, plain text that passed the secret guard) or `null`; every bot with its effective choice (a bot without its own setting shows the default provider, model `""`, and `[]`). `POST /api/ai/accounts` `{"provider":"codex"\|"claude","label"}` → `201` `{"id"}`: the label is trimmed, then 1 to 48 ASCII letters, digits, spaces, `.`, `_`, `-`, and must pass the secret guard; no directory is created and no login starts. `POST /api/ai/login` `{"account_id","action":"start"\|"poll"\|"check"\|"submit"\|"cancel","code"?,"bot_id"?}` → `{"phase":"waiting"\|"done"\|"failed","url","code"}`; `bot_id` (M7) only with `start` (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)). `POST /api/ai/rename` `{"account_id","label"}` → `{"ok":true}` (M7): the label is validated exactly like a new account's, an unknown or non-positive account is `invalid`, it writes no event, and it is allowed while the account is in use. `POST /api/ai/remove` `{"account_id"}` → `{"ok":true}`: `409` while a run, check, or login holds the account; the profile directory is erased first, recursively and without following symbolic links (a failure is `503` and keeps the row), then one transaction deletes the row and its remote session IDs and removes the ID from every bot's explicit order: an order left empty switches the bot to `echo`, never to all accounts, and a removed first entry makes the new first account's provider the bot's (model reset when it changes). All need an active device key (node keys `403`) and the JSON and `Origin` rules. Table `croffle.ai_accounts`: provider, label, a unique profile directory name of 32 random lowercase hex characters generated by the engine, status, last check, account label, creation time, and since migration `0012` `signed_in_at` (when the account was first recorded signed in) and `legacy` (created before `0012`; its directory is never erased by a cancelled sign-in); never a credential. AI home (`CROFFLE_AI_HOME`, `/var/lib/croffle/ai` in Compose): a directory, not a symbolic link, without group or other permissions (created `0700` on first use), holding one `0700` profile per account with a `0700` `tmp/`, and an empty mode-`0500` `work/` used as every CLI's working directory; any violation fails closed with `unavailable`. One in-process lock per account is held for a whole run, check, or login; removal needs it exclusively. |
| AI settings | `POST /api/ai/settings` `{"bot_id","provider":"echo"\|"codex"\|"claude","model","accounts"}` → `{"ok":true}`: an existing bot; model `""` (the CLI's default) or 1 to 96 characters, an ASCII letter or digit, then letters, digits, `.`, `_`, `:`, `-`, passing the secret guard; accounts positive, unique, existing, the first of the chosen provider and later ones of either provider, with no count limit beyond the 1 KiB body; `echo` needs `""` and `[]`; `[]` for `codex` or `claude` means every account of that provider in ID order. Stored as the setting `bot.<id>.ai` (see Settings). The model applies only to accounts of the primary provider; others use their CLI's default. |
| Settings | Table `croffle.settings` (migration `0010`): `key` (lowercase dotted name, at most 64 bytes), `value` (JSON, not `null`, at most 16 KiB), `updated_by` (device or `NULL`), `updated_at`. A fixed registry in the engine is the only writer, and there is no generic settings route: `telemetry` (boolean; any active device), `ai.default` (`"echo"`, `"codex"`, or `"claude"`; no route writes it directly: seeded insert-only from `CROFFLE_AI` with `updated_by` `NULL` and no event, then switched at most once by the first sign-in of [ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md), written as the signing-in device with a `settings_changed` event `ai.default`, only while it is still that untouched seed), `ai.first_sign_in` (`true`, M7; internal: inserted once by the engine, `updated_by` `NULL`, no event, the first time any account is recorded signed in; never changed or removed, and a device write is `invalid`), `bot.<id>.ai` (`{"provider","model","accounts"}` as in AI settings, at most 16 KiB; any active device; the bot must exist; absent means it follows `ai.default`), and `channels` (`{"sponsor","slack","discord","telegram"}`, rooms `null` or 1 to 256 bytes without control characters, at most 2 KiB; written only at startup from the environment, with the sponsor as actor; see Channels). Unknown or non-canonical keys, wrong shapes, and values the secret guard refuses are `invalid`; the writer must be an active device (revoked or unknown `unauthorized`, a node `forbidden`), checked in the same transaction. Each write appends a `settings_changed` event in that transaction: text the key, `bot_id` the bot for `bot.<id>.ai` and else `0`, the writer as actor, never the value. Since M7, writes of `ai.default` and `bot.<id>.ai` serialize on one transaction-scoped advisory lock, so an explicit save and the first-sign-in switch cannot interleave. |
| AI runs | Chat that is not a node action (`/run`, `/read`, `/write`, `/computer`), from an active device, starts a turn for the session's bot (see Shared conversation). The engine reads the bot's provider, model, and account order; `echo` repeats the message. For each account in order it takes the account's lock, asks the CLI for its status (see AI accounts and login), and skips a signed-out account; before any account other than the first it appends an `ai_fallback` event with text `<provider>:<account id>`. An attempt that fails before any text or tool call (authentication, quota or rate limit, protocol) moves to the next account; after text or a tool call, or after a timeout, the turn fails. The CLI is the binary named `codex` or `claude` in the first absolute directory of the engine's own `PATH` that holds it, run directly (no shell) as a process-group leader with a cleared environment: `PATH` (its directory, then `/usr/local/bin:/usr/bin:/bin`), `HOME` and `TMPDIR` (the profile and its `tmp/`), `BROWSER=true`, `NO_COLOR=1`, and for Codex `CODEX_HOME`, for Claude Code `CLAUDE_CONFIG_DIR`, `DISABLE_AUTOUPDATER=1`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`; working directory `work/`; stdin and stdout piped, stderr discarded. A chat run (never a login or status probe) also gets the channel helper's variables and its directory first on `PATH` (see AI channel helper). The whole process group is killed when the attempt ends, is cancelled, times out, or is dropped. Prompts at most 64 KiB; JSON lines at most 2 MiB; a CLI that neither sends a line nor takes input for 120 s is stopped (paused while a tool call waits), and an attempt lasts at most 1 hour. Codex: `codex app-server --listen stdio://` with 16 `--disable` feature flags (shell tool, unified exec, apps, plugins, remote plugins, browser use and external browser use, computer use, in-app browser, image generation, image viewing, multi-agent, tool suggestions, skill dependency installs, hooks, and workspace dependencies); the code-mode host stays on. `initialize` with the experimental API, `account/read` (no account is `unauthorized`), `thread/resume` with the stored thread ID or else `thread/start` (sandbox `read-only`, approval policy `never`, the one dynamic tool `croffle`, and on start and resume the config `{"web_search":"disabled","agents":{"enabled":false}}`, which removes web search, sub-agents, and model listing), `turn/start` with no execution environment (`environments: []` on every turn, new or resumed), text only from `item/agentMessage/delta`; command and file approval requests and elicitations are declined and every other server request gets a JSON-RPC error. In the pinned version the model sees dynamic tools only inside Codex's code-mode `exec` tool, an isolated JavaScript dispatcher that calls `tools.croffle({action})`, which reaches the engine as `item/tool/call`; with the code-mode host disabled `croffle` cannot be called at all, and that setting is saved with a thread when it is created, so threads started by an engine before this fix stay unable to call `croffle` even when resumed (start a new bot or session for them). What remains for the model: code-mode `exec` (a V8 isolate without `require`, `process`, `fetch`, file system imports, or workers, as reported by the implementers' tests), `wait`, `request_user_input_async` (its server request gets a JSON-RPC error), `send_message_to_user_async`, and a clock (`sleep`); inside `exec` also `croffle`, `apply_patch` (fails without an execution environment), the current time, MCP resource listing (no servers configured), and goals. The code-mode host process inherits the CLI's environment, the channel helper's variables included, though its JavaScript cannot read it. This is a restricted configuration, not a hard sandbox. Claude Code: `claude -p --verbose --input-format stream-json --output-format stream-json --include-partial-messages --setting-sources= --disable-slash-commands --permission-mode=dontAsk --tools= --allowedTools=mcp__croffle__croffle --strict-mcp-config --mcp-config=<one SDK-type server croffle>` plus `--model` and `--resume <stored session UUID>` when set; the engine answers the SDK server's MCP messages over the control channel of the same pipes, text comes only from top-level `text_delta` stream events, other permission requests are denied, and the turn ends at `result`, after which stdin closes and the group is killed after 5 s. Authentication failures (Codex `unauthorized` or HTTP 401/403; Claude `authentication_failed` or 401/403) are `unauthorized`; usage, rate, spend, or billing limits (Codex `usageLimitExceeded`, `rateLimitExceeded`, spend limits, HTTP 429; Claude `rate_limit`, `billing_error`, 402/429) are `limited`; anything else is `unavailable`. The remote session or thread ID (a canonical UUID) is kept per session and account in `croffle.ai_sessions`; when the CLI no longer knows it, that account is retried once with a new one. Vendor messages, tool payloads, and raw frames are never logged or shown. |
| Secret guard | One check (`guard` module) refuses credential-shaped text with `invalid`: vendor key and token formats (OpenAI and Anthropic `sk-`, Stripe `sk_`/`rk_`, GitHub, GitLab, Slack, Google, npm, PyPI, Hugging Face, DigitalOcean, AWS key IDs, Telegram and Discord bot tokens, JWTs), PEM private key blocks, `Bearer` and `Authorization` values, URLs with a password or with a sign-in or secret parameter (`code`, `code_challenge`, `access_token`, `client_secret`, `sig`, `key`, `#pair=` links, and similar), secret-named assignments and JSON fields with a literal value (the shape of `auth.json`, credential files, and `.env` lines), and codes after labels such as "device code" or "one-time code" (since M7 also on the line after "one-time code (expires in …)"), and since M7 any link to an `/oauth/authorize` or `/oauth/code/callback` page that carries a query. A value counts only from 8 characters and when it is not a placeholder; there is no rule for generic random-looking strings, so prose, hashes, UUIDs, and opaque IDs pass. Every event passes it when appended; chat input, tool actions and results, settings values, account labels, models, and channel text are checked where they enter. A hit on a device's or the AI's own text is refused (an AI turn ends with `ai_failed` `invalid`); untrusted text received from a channel or a node is stored as `[withheld: credential-shaped text]` instead. Streamed CLI text is released only up to its last whitespace and checked with 256 bytes of already released context, so a key split across deltas is not stored in part; a hit stays final. Nothing is redacted in place, cached, or logged. Limits: shape only; short, numeric, encoded, obfuscated, whitespace-split, or unknown-format secrets and secrets described in prose pass; the value search after a key stops after 4 KiB. The risk classifier's approval rules are unchanged. |
| Engine config | `DATABASE_URL` (required), `BIND_ADDR` (default `127.0.0.1:3000`), `RUST_LOG` (one level, default `info`; dependencies fixed at `warn`), `CROFFLE_ALLOW_PUBLIC` (unset or `0`; only `1` admits public addresses; anything else fails), `CROFFLE_PROXY_KEY` (optional, exactly 64 hex characters; never logged or echoed), `CROFFLE_AI` (`echo` default, `codex`, `claude`; an empty or other value fails, naming only the variable; it only seeds the `ai.default` setting when that is absent, and later changes happen in the app), `CROFFLE_AI_HOME` (optional absolute AI home; unset means `$XDG_DATA_HOME/croffle/ai`, else `$HOME/.local/share/croffle/ai`, else `.croffle-ai` in the working directory; nothing is created until an account is used; see AI accounts and login), `CROFFLE_WEB_ROOT` (optional; see Engine web UI), and the optional M5 variables `CROFFLE_CHANNEL_DEVICE`, `CROFFLE_SLACK_TOKEN`, `CROFFLE_SLACK_APP_TOKEN`, `CROFFLE_SLACK_ROOM`, `CROFFLE_DISCORD_TOKEN`, `CROFFLE_DISCORD_ROOM`, `CROFFLE_TELEGRAM_TOKEN`, `CROFFLE_TELEGRAM_ROOM`, `CROFFLE_OLLO_URL`, and `CROFFLE_REPORT_URL` (see Channels, OLLO login and push, and Telemetry; empty equals unset). `CROFFLE_ACCOUNT_KEY` and `CROFFLE_AI_RUNTIME_DIR` are no longer read. No AI CLI is needed at startup. Invalid configuration or an unreachable database stops startup; an invalid M5 value stops it after migrations and before listening, logging `invalid integration configuration` with the integration name and a fault code, never the value. The database URL is never logged. The database client has no TLS, so `sslmode=require` fails closed. |
| Engine database | The first migration creates a private `croffle` schema and revokes access from `PUBLIC`; later migrations add pairing tokens, pair attempts, devices, events, bots, sessions, approvals, node grants, channel cursors and received message IDs, and the room bound to a channel approval in that schema. Migration `0009` drops the sealed `croffle.accounts` table (M2) with every stored credential, adds `croffle.ai_accounts` and `croffle.ai_sessions` (metadata only), and adds the running turn and a cancel flag to sessions and the turn of a CLI tool approval to approvals; migration `0010` adds `croffle.settings` and moves the telemetry preference into it; migration `0011` links each received channel message to its event and denies channel approvals left pending from before M6; migration `0012` (M7) adds `signed_in_at` and `legacy` to `croffle.ai_accounts` (`legacy` true for every existing account, `signed_in_at` from `last_check` for accounts then `signed_in`) and inserts the `ai.first_sign_in` setting only if some account is `signed_in`. No table holds a token, credential, sign-in URL, or code. |
| Engine logs | One JSON line per request: method, route template (never the raw path or query), status, latency; a rejected request logs only `403` and a reason category, never addresses or header values. No headers or bodies; database errors only as a category and SQLSTATE. Keys, tokens, credentials, chat text, and action text are never logged; neither are channel text, outbound URLs, provider responses, or provider errors (only a category), nor AI CLI arguments, output, stderr, sign-in URLs or codes, account labels, or vendor error texts (only a fault code). The HTTP, TLS, and WebSocket client libraries (`hyper`, `hyper_util`, `reqwest`, `rustls`, `tokio_tungstenite`, `tungstenite`) are off regardless of `RUST_LOG`, because their messages could quote a URL that carries a token. |
| Compose stack | Only Caddy is published: service `caddy`, plain HTTP on `${CROFFLE_BIND_ADDR:-127.0.0.1}:8080`. Profile `https` adds `caddy-https` on the same address, port `8443`, with `tls internal` for `localhost` only: no ACME, no redirect, CA not installed anywhere. Both set the proxy key at runtime, replace `X-Forwarded-For` with the peer address, and drop other forwarding headers; admin API, config persistence, and access logs are off. The engine and PostgreSQL share an internal network without published ports; the engine also joins the outbound `egress` network by default (unfiltered, no ports), which the optional override `deploy/compose.isolated.yaml`, passed on every `up`, makes internal (see [M6 engine egress](#m6-engine-egress)). The engine mounts the named volume `ai-profiles` at `/var/lib/croffle/ai` (`CROFFLE_AI_HOME`, set in the image). The engine image is built with `INSTALL_CODEX_CLI` and `INSTALL_CLAUDE_CLI` defaulting to `1` (see [M6 AI CLIs and accounts](#m6-ai-clis-and-accounts)) and must never be pushed or published. `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`, and `CROFFLE_PROXY_KEY` are required, and `CROFFLE_AI` defaults to `echo`; the M5 variables are passed as `${NAME:-}`, so unset stays off (with the isolation override, channels keep reconnecting with backoff and OLLO or report requests fail); Caddy also forwards `X-Forwarded-Proto`, which the engine trusts only with a valid proxy key. [`.env.example`](../.env.example) holds placeholders only, and a local `.env` is never committed. |
| Containers | Engine: distroless non-root image (UID 65532), read-only root filesystem, all capabilities dropped, `no-new-privileges`; the web UI, built in a separate stage from the pnpm lockfile, is root-owned and read-only in `/usr/share/croffle/web` (`CROFFLE_WEB_ROOT`). The only writable engine paths are a 16 MiB `/tmp` tmpfs (`nosuid`, `nodev`, `noexec`; it holds the channel helper's per-attempt sockets) and the AI home `/var/lib/croffle/ai`, created in the image as UID 65532 mode `0700` under a root-owned `0755` `/var/lib/croffle`, which Docker copies into a fresh `ai-profiles` volume; the image adds `/usr/bin/true` so that `BROWSER=true` resolves. The CLIs (when built in) and the helper `/usr/local/bin/croffle` are root-owned and read-only. PostgreSQL: runs as `postgres`, all capabilities dropped, `no-new-privileges`. Caddy: image default root user but all capabilities dropped, read-only, `no-new-privileges`. |
| Database roles | The `postgres` superuser is used only for bootstrap and only over the local socket. The engine connects as `croffle_engine` (login, no superuser, create-database, create-role, replication, or RLS bypass), owner of database `croffle` only so that it can run migrations. `CONNECT`/`TEMP` on database `postgres` is revoked from `PUBLIC`. |
| Test database | Throwaway clusters on a private Unix socket with no TCP listener and trust authentication, removed after the run ([quality.md](quality.md#gate-commands)). |
| Wire schema | `croffle_proto` validates before trusting input: size limits before parsing (64 KiB envelope, 16 KiB text), canonical encodings only (byte-compared round trip), no unknown fields, required positive IDs (defaults in [ADR 0014](adr/0014-m1-workspace-and-tooling.md) and [ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md)). Used by `/ws`; `ChatMessage` stays an interop fixture only. The node link uses `NodeFrame` (`proto/croffle/v1/node.proto`) through the engine's `node_wire` module; the node has its own hand-written codec (`node/src/wire.rs`) with the same rules, checked against shared byte fixtures written into each side's tests. |
| Node link `/node` | WebSocket for nodes only: any `Origin` → `403`, any query string → `400`. The first frame must be a binary `auth` frame with an active node key within 10 s. The engine answers `ready` with the granted scopes intersected with the scopes the node offers; 0 means pending, and the link stays open. Frames are protobuf `NodeFrame`s of at most 131072 bytes, canonical, with unused fields empty; a bad frame closes with 1007, a database failure with 1011. The node and its grant are read again every 2 s: a changed grant closes the link with 1013 (the node reconnects), a revoked node with 1008; an approval in the app closes it at once. A newer link of the same node replaces the older one (1008). The engine pings every 15 s and drops a link silent for 45 s. Per node: a 64-frame queue, a 10 s send timeout, at most 4 tasks in flight (else `limited`), 30 s per task, task and result text at most 32768 bytes, and result text kept to 12 KiB. Links live in one engine process; a node connected to another instance counts as offline. The key is never logged. |
| Node grants | Table `croffle.node_grants` (migration `0006`): scopes 0 to 7 per node ID (1 `shell`, 2 `files`, 4 `screen`), the granting device (`NULL` for the CLI), and the time. No row means pending with scope 0. A node that pairs again gets a new ID and starts pending. `GET /api/nodes` (device key) returns `[{"id","scopes","online"}]` for every active node, pending ones included. `POST /api/nodes/{id}/scopes` `{"scopes":0..7}` (device key, JSON rules above) sets the grant and returns `{"id","scopes","online"}`; scopes above 7, unknown fields, and unknown, revoked, or non-node IDs get `400`. Node keys get `403` on both. Any active device may grant, the same trust as approvals. |
| Screen relay | `GET /api/nodes/{id}/screen` follows the `/ws` rules: subprotocol `croffle.v1`, no query, same-origin check, and a binary `Authenticate` with an active device key and cursor `0` within 10 s. The engine then opens a stream on the node, which needs the node's effective `screen` scope; one stream per node (`conflict` otherwise), 10 s for the node's `opened`. Failures are one `Error` envelope and a close. On success the engine sends the binary message `ready`, then relays raw RFB bytes (messages of at most 65536 bytes) without reading or logging them. Device and grant are checked again every 2 s. No VNC port is exposed and no VNC credential passes through a URL; a VNC password, if the server asks for one, travels inside the relayed RFB stream. |
| Node program | `croffle-node --version` prints the version; `pair` and `run` are below; anything else prints `usage: croffle-node [--version \| pair \| run]` and exits 64. Failures print `croffle-node: <message>` on stderr and exit 1. The node opens no listening socket and writes only short status lines to stderr; it never prints or logs its key. |
| Node pairing and state | `croffle-node pair` reads the full `<origin>/#pair=<token>` link (at most 2048 bytes; never a command-line argument) from stdin: piped input (at most 2112 bytes) must hold exactly one link line, with surrounding whitespace, CRLF, and blank lines ignored but whitespace inside the link or a second line refused; a terminal is read up to the first line break, from a prompt that echoes the pasted link, so it can stay in the terminal's scrollback. It then posts the token to `<origin>/api/pair` with `"kind":"node"`, and still checks that the answer is kind `node`. A device link is refused by the engine like an invalid, used, or expired one, reported with one message for all of these, and stays unused. On success it prints `paired node <id> with <origin>; approve it in the app before it can act` and `state saved in <path>`; errors name the state file path and the next step (an existing pairing: remove the node in the app, delete the file, and pair again; an expired link: create a new node link in the app). The state file `{"engine","id","key"}` (at most 4 KiB) is `CROFFLE_NODE_STATE` when set (absolute; its directory must exist and is never created), otherwise the per-user default of [ADR 0022](adr/0022-node-onboarding.md) (proposed): Linux `$XDG_CONFIG_HOME` (absolute) or `$HOME/.config`, then `croffle/node.state`; macOS `~/Library/Application Support/croffle/node.state`; Windows `%LOCALAPPDATA%\croffle\node.state`. On Unix `pair` creates missing directories below the existing base with mode 0700, an existing `croffle` directory must not be a link or a file, and the file's directory must not be writable by group or others (its owner is not checked); on Windows `pair` creates `%LOCALAPPDATA%\croffle` with a protected access list (no inheritance, owner and only full-control entry the current user, inherited by the state file), and `pair` and `run` refuse a state directory or file that is a reparse point (symbolic link, junction, or other) or whose owner or allow entries name anyone but the current user, SYSTEM, or Administrators. That runs a fixed script in the system Windows PowerShell (path passed only through an environment variable) and fails closed when PowerShell is missing or restricted to constrained language mode; it has not been run on Windows. `run` still needs `CROFFLE_NODE_ROOT`. `pair` refuses an existing file and creates it with mode 0600 atomically; `run` refuses a symbolic link or a non-regular state file on every platform, and on Unix also any group or other permission bits. |
| Node connection | `croffle-node run` connects to `ws(s)://<origin>/node`. `https`/`wss` are verified against the operating system's trust store (rustls with the native roots; `SSL_CERT_FILE` and `SSL_CERT_DIR` are honored). Plain `http`/`ws` only for `localhost` resolving to loopback only, or loopback, private IPv4, link-local, or IPv6 ULA literals: trusted LAN only. No proxies, no redirects (a non-`200` pair answer or non-`101` upgrade fails). Timeouts: TCP connect 10 s, TLS plus HTTP or WebSocket handshake 10 s, pairing 15 s in total, `ready` 10 s after `auth`. The node pings every 20 s and drops a link silent for 60 s. Reconnects back off from 1 s, doubling to 60 s, and restart at 1 s after a session that reached `ready` (for example one closed by a grant change). A pending node stays connected. A close with 1008 at any time (key revoked or not a node's, or another process connected with the same key) ends the program (exit 1) without retry; 1013 (grant changed) or any other close after `ready` reconnects after 1 s. `SIGINT` or `SIGTERM` closes the link, prints `croffle-node: stopped`, and exits 0. `CROFFLE_NODE_SCOPES` set but empty is an error. |
| Node scopes | `CROFFLE_NODE_SCOPES` (comma-separated `shell`, `files`, `screen`, or `none`; `shell,files` when unset; an empty value or unknown, duplicate, or empty names fail) lists what the node offers. Effective scopes are the engine's `ready` scopes intersected with that list, and every MCP call checks them again. At most 4 MCP tasks run at a time per link (more get JSON-RPC error `-32000`), with a 32-frame outbound queue. |
| Node MCP server | JSON-RPC 2.0, MCP `2025-06-18`: `initialize`, `ping`, `tools/list` (only the tools the effective scopes allow; `computer` only when a backend is configured), and `tools/call` with `shell` `{command}` (scope `shell`), `read_file` `{path}` and `write_file` `{path,content}` (scope `files`), and `computer` `{action}` (scope `screen`). Unknown fields are rejected. Results are `content[0]` text of at most 12 KiB or `isError` with a short fixed message; the engine shows an `isError` result as `error: <text>`. |
| Node shell | Runs `/bin/sh -c` (Windows: `cmd.exe` from the system directory) in `CROFFLE_NODE_ROOT` (required, absolute, existing; the state file may not be inside it) as the node's OS user. Commands of at most 8 KiB; stdin closed; environment cleared except a minimal `PATH` (Unix `/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin`); stdout and stderr drained together, the first 12 KiB kept, followed by the exit status. A 10 s limit, or a dropped task, kills the whole process group (Unix) or job object (Windows). Not a sandbox: see [M3 nodes](#m3-nodes). |
| Node files | Paths are relative portable names below `CROFFLE_NODE_ROOT`: no absolute, drive, or UNC paths, no `.` or `..`, no backslashes, wildcards, control characters, Windows device or stream names, or trailing dots or spaces. Every lookup is resolved beneath the root with `cap-std`, so symbolic links, hard links, and special files are refused even if the tree changes concurrently. UTF-8 only, at most 12 KiB per read or write; a write needs an existing parent directory. |
| Computer Use | Off unless `CROFFLE_CUA_DRIVER` holds the absolute path of a `cua-driver` executable. Each action starts `<path> mcp --text-only`, sends `initialize` and one `tools/call`, and closes stdin; 15 s limit, the child killed on timeout or drop, stderr discarded, `CROFFLE_*` variables removed from its environment (the rest, such as `DISPLAY`, is inherited). Actions (`type` field): `click` `{x,y,button?,count?}` (`left`, `right`, `middle`; 1 to 3), `move` `{x,y}`, `scroll` `{x,y,direction,amount?}` (`up`, `down`, `left`, `right`; 1 to 50), `type` `{text}` (1 to 2048 bytes), `key` `{key}`, `hotkey` `{keys}` (2 to 4); keys are 1 to 16 printable ASCII characters named as in Cua Driver; `x` and `y` are 0 to 16383 desktop pixels. No screenshot or other capture; images from the driver are dropped. |
| Node screen link | `open` is answered with `close` unless the effective scopes include `screen` and `CROFFLE_VNC_PORT` names a port; the node then connects only to that port on `127.0.0.1` (5 s limit) and answers `opened`. One stream at a time; a second `open` gets `close`. RFB bytes are relayed both ways in chunks of at most 65536 bytes and never logged; ending the session or dropping the stream closes the local connection. |
| Node installer | `image/install.sh --source <file\|https-url> --sha256 <64-hex> [--bin-dir <dir>]` (Linux and macOS): both arguments are mandatory and there is no default download location. The file is copied or downloaded (`https` only, TLS verified, `https`-only redirects; plain `http`, `file`, other schemes, and URLs with credentials are refused) into a private temporary directory, checked for size (at most 256 MiB), SHA-256, and executable format (ELF on Linux, Mach-O on macOS), and renamed atomically to `<bin-dir>/croffle-node` with mode 0755 (default `$HOME/.local/bin`, or `/usr/local/bin` for root). It never pairs, starts, installs a service, or edits `PATH` or profiles. The hash protects the binary, not the script: piping a downloaded script into `sh` runs whatever the server sent, so download it, read it, then run it. |
| VM image | `image/build.sh` builds a NoCloud seed for a Debian 13 cloud image from a clean commit: `artifacts` (Docker, network, operator machine) builds the node and the engine image with both CLI build arguments set to `0`, pulls PostgreSQL and Caddy by digests from an operator-reviewed pins file, and adds the commit's source archive and licenses; `seed` (offline, deterministic) writes `SHA256SUMS` and a `user-data` that pins its hash, the first-boot script, and one SSH public key (password login and root login off); `iso` packs it. First boot (root, once) verifies the manifest hash and every file (no unlisted, missing, symbolic-link, special, or out-of-tree files), generates fresh engine secrets on the VM into `/etc/croffle/engine.env` (0600), loads the bundled images, and starts the stack on `127.0.0.1` with `CROFFLE_AI=echo`. It installs `croffle-node` for a system user `croffle-node` (not in the `docker` group) with `/var/lib/croffle-node/{work,state}` (0700) and the wrapper `croffle-node-session`, which runs the node as that user with a fixed environment (`CROFFLE_NODE_SCOPES=shell,files`); it never pairs or starts the node and installs no VNC server or Cua Driver. Debian packages (`docker.io`, `docker-compose`) come from apt's signed repositories. |
| Web client | Served by the engine (Engine web UI) and talking only to its own origin with path-only URLs: `POST /api/pair`, then the device key only in `Authorization: Bearer` for `/api/bots`, `/api/nodes`, `/api/devices`, `/api/ai`, and the other device routes, and only in the first binary `Authenticate` frame of `/ws` and of the screen relay. A `#pair=` fragment is taken from the address bar and history once, before the first render, and redeemed at most once (also under React StrictMode); the pairing field takes a bare 64-hex token or a link on the same origin, and links to other origins are refused. With a stored key, a link is redeemed only after the user agrees to replace it. Every `POST /api/pair` sends `"kind":"device"`, and the answer must be kind `device`; a node link is refused by the engine like an invalid, used, or expired token, shown with one generic message for all of these, and stays unused. Before any `POST /api/pair`, including one from a `#pair=` link, the client reads its key store (retrying once); a store that still fails (native `unsupported` on Android, a locked keychain, corrupt stored data) blocks pairing with a fixed message and the token is not sent, and a key found on the retry is kept instead. If saving the new key fails after redemption, or the user disconnects while it is in flight, the client revokes the new device with its own key (`POST /api/devices/{id}/revoke`) and keeps any earlier pairing; if that revoke fails, for example without network, the message names the still-active device ID to revoke from another device or with `croffle-engine revoke`. `/ws` frames are bounded to 64 KiB both ways and decoded with the schema rules; IDs and cursors are exact `bigint`s, and JSON numbers a double cannot hold exactly are refused. It reconnects with backoff from 1 s doubling to 30 s, resumes from its last cursor, pings after 25 s of silence, and treats 60 s of silence as a dead socket; it polls nodes and devices every 15 s while online and reloads bots on a bot event. Events live in memory only (at most 5000); each AI reply is built per session from the replayed and live `ai_started`, `ai_delta`, `assistant_part`, and `assistant` events, so every device sees it grow, and a finished reply replaces its deltas, which are then dropped from memory (stopped or failed turns keep theirs, with a fixed "stopped" or "failed" note; `ai_fallback` shows as "Switched to <provider> account <id>"). While a turn is open, Stop replaces Send and posts `POST /api/ai/cancel` with the turn's `ai_started` cursor (a `409` means the turn already ended). When the 5000-event cap is reached, the oldest events go first, except an open turn's `ai_started` and its pieces, so the live reply stays whole and Stop keeps working; an ended turn is evicted together with its pieces and final event, and only when open turns alone exceed the cap are their oldest pieces, then starts, dropped. `ai_tool` events show the exact action (hidden characters revealed) and its result, and approvals the agent requested name it as the requester. `settings_changed` events are never shown in chat; they refresh open settings. Chat text is never sent to a channel: `/say` and `/react` typed by the user are ordinary chat for the AI. Actions appear when the engine confirms them. `unauthorized` or `forbidden` on the socket, or `unauthorized` from the API, clears the stored key and every event and returns to pairing; "Disconnect" (after confirmation) clears this device's stored key without revoking it. Revoking a device in the Devices dialog asks for confirmation. Errors shown are fixed messages. The key is held in memory while the app runs and is never rendered or logged. The light/dark choice is not persisted. |
| Device key storage | Only the device key is stored, chosen by platform: in the native shell the OS keychain only; in a browser that is a secure context with Web Crypto and IndexedDB (`https`, `localhost`, loopback addresses) the key is sealed with AES-GCM (256-bit key, 96-bit random IV, fixed associated data) under a non-extractable wrapping key generated anew on each save, both kept in IndexedDB database `croffle`, store `credentials`; elsewhere, for example plain `http` on a LAN address, the bare key in `localStorage` entry `croffle.device-key`. A key left in `localStorage` from an insecure visit moves into IndexedDB when the origin later offers Web Crypto. A store that fails, or holds a missing wrapping key, ciphertext that does not decrypt, or a value that is not a 64-hex key, is an error ("pair this device again"), never a reason to use another store. Clearing removes the key from IndexedDB and `localStorage`. `sessionStorage` is not used. |
| App services | `channel` events are shown as "External, untrusted" text with their platform and message ID, never as device chat, and never rendered as markup. The agent's channel tool calls show as "Send message", "Add reaction", or "Read recent messages" in the platform's room, by the bot, with the result folded in; `/recent` output is marked "External, untrusted". Channel outcomes and fault codes, including those logged before M6, are shown as fixed messages (for example "Not sent. The linked room changed since the approval." for `conflict`). The app offers no user `/say` or `/react` command. The telemetry question appears once per engine while `asked` is false, with the switch on; its answer is posted with `first:true`. Only after an answered, enabled preference on an engine with a report endpoint does a page send one `app_open` per load and, on the first `error` or `unhandledrejection` event, re-read the preference and send one `app_crash` without any detail of the error. An opt-out stops reporting at once in that page and, through a `BroadcastChannel`, in its other tabs; other devices read the preference again when they become visible, and the engine checks it on every report anyway. Settings offer the telemetry switch and, when configured, the OLLO login with a masked one-time code field that is cleared after use and never stored. Since M6 Settings also list the AI accounts (metadata only: label, provider, status, reported account label), add an account (which starts its CLI sign-in), sign in again, check, cancel a sign-in, remove an account after an inline confirmation, and set each bot's provider, optional model, and ordered accounts. The sign-in link (shown only when `https` without user information, port, or fragment, opened in a new tab with `noreferrer noopener`) and the Codex device code are held only in the dialog's memory on the starting device while the sign-in waits, and dropped when it ends or the dialog closes; a pasted Claude Code code goes through a masked field without autocomplete that is cleared at once; none of them reaches a URL, storage, a log, or chat. A `settings_changed` event reloads the telemetry or AI section without overwriting unsaved edits (the dialog says another device changed it). The "Add node" dialog asks `POST /api/nodes/pair` for a one-time link and shows install-and-pair lines per OS that never contain the link, token, or origin: the node reads the link from the clipboard on stdin or at its own prompt, so it stays out of shell history and the process list. The link lives only in the dialog's memory and is dropped when the dialog closes, the link expires, or a node pairs; a loopback origin is flagged as reaching only an engine on the same computer. Clipboard history or sync can still keep the link, and a substituted clipboard could pair the node with another engine (the node prints the origin it paired with). |
| Screen viewer | noVNC 1.7.0, loaded on first use before the relay socket opens (a failed load is retried next time). The client sends `Authenticate` with cursor `0` on `GET /api/nodes/{id}/screen` (same origin, `croffle.v1`), reads at most a 1 KiB `Error` refusal, and on the binary `ready` hands the open socket to noVNC in the same message callback, so no RFB byte is lost. The view starts view-only; "Take over" switches noVNC to interactive input until "Exit takeover", and "Stop preview" closes the session. A VNC login that the server asks for is requested in a dialog, sent once inside the relayed stream, and dropped; nothing is stored. The engine ends the stream when the device or the node's `screen` grant is no longer valid (Screen relay). |
| Native shell | `croffle-native` (`native/`, Tauri v2, AGPL-3.0-or-later) opens one window, `main`, on one engine origin: `CROFFLE_ENGINE_ORIGIN` at run time (desktop only), else its value at build time, else `http://127.0.0.1:8080`. The origin must be `http(s)://host[:port]` without credentials, path, query, or fragment; plain `http` only for `localhost` or loopback, private, link-local, or ULA addresses; host names only ASCII letters, digits, hyphens, and dots. An invalid origin stops the shell (exit 1). Navigation to other origins, new windows and popups, downloads, and web permission requests other than notifications are refused; the drag-and-drop handler is off, the webview is incognito (no page data on disk), and developer tools exist only in debug builds. No plugins and no core Tauri API reach the page (`withGlobalTauri` off); a runtime capability grants only `load_key`, `save_key`, and `clear_key` to the remote engine origin (explicit port) in window and webview `main`, and none to local app URLs. Each call is checked again before it runs: the `main` webview in the `main` window, showing a page of the engine origin, authorized only through that capability; anything else gets `forbidden`. Errors are codes only: `forbidden`, `invalid` (a saved value that is not 64 lowercase hex), `corrupt` (a malformed stored entry, which is not cleared silently), `unavailable` (store locked, missing, or failed), `unsupported`. Keys go to the OS credential store, one entry per engine origin (service `croffle device key`, account the origin): Secret Service over D-Bus on Linux and the BSDs (a running, unlocked keyring such as GNOME Keyring or KWallet; 5 s bus timeout), the login keychain on macOS, the data protection keychain on iOS, and the Credential Manager with local, non-roaming persistence on Windows. Android has no store: every key command fails with `unsupported`, so the app refuses to pair there and the pairing token is never sent. There is no fallback to web storage or files. The iOS build merges `native/Info.ios.plist`, which sets `NSAllowsLocalNetworking` and `NSLocalNetworkUsageDescription` so plain HTTP to a LAN engine can load. |
| Outbound client | Built only when an integration is configured (an off integration needs no network or CA store at startup): reqwest 0.13 with rustls on the AWS-LC provider and the compiled-in `webpki-roots` (no system CA store), no proxies, no redirects, no automatic retries, connect timeout 10 s, 30 s per request unless a long poll sets its own deadline. Requests go only to `https` (plain `http` only to loopback, for tests); `2xx` is required, `401`/`403` become `unauthorized`, `429` `limited`, anything else `unavailable`; responses are capped at 1 MiB. WebSockets accept only `wss` (plain `ws` only to loopback), a 10 s handshake, messages and frames of at most 1 MiB, and no redirects. URLs, bodies, and error texts are never logged. |
| Channels | Each platform is off unless its tokens are set, and one engine instance runs the consumers (there is no cross-instance lock). A platform is enabled only by its tokens, which are read from the environment and never stored. The sponsor device and the linked room IDs (never tokens) are the setting `channels` (see Settings): at startup, before serving, `CROFFLE_CHANNEL_DEVICE` and each `CROFFLE_<PLATFORM>_ROOM` that is set and non-empty overrides the saved value, and an unset one falls back to it, so those variables may be removed after a successful start. A changed effective value is written in one transaction with a `settings_changed` event (text `channels`), with the sponsor as actor; the sponsor must be an active paired device (not a node), else startup fails. Saved rooms are reused only for the sponsor that saved them: a different sponsor needs a room variable for every enabled platform, and saved rooms of disabled platforms are cleared. Startup also fails on tokens without a room (set or saved), a room variable without its tokens, a partial Slack token pair, an enabled platform without a sponsor, or a malformed variable or saved value. Nothing is saved while no platform is enabled. There is no inbound webhook and no listener: each platform keeps one outbound session to its linked room and reconnects with backoff from 1 s doubling to 300 s, reset after a session that lasted at least 60 s, also after a provider-requested reconnect. Each accepted message is one transaction: the sponsor row is checked (revoked or a node: nothing stored, the cursor unchanged, the provider not acknowledged, the session ends), the message ID is inserted into `croffle.channel_messages` (key platform, room, ID; a duplicate is dropped), the cursor in `croffle.channel_cursors` is updated, and a `channel` event is appended (its cursor recorded on the message row since migration `0011`) to the default bot session with the sponsor as actor: `<platform> <message-id>` on the first line, then the untrusted text (at most 16384 bytes, cut to fit, NUL replaced). Acknowledgements and offsets advance only after the commit. Messages whose ID is not 1 to 128 characters of ASCII letters, digits, `.`, `_`, `:`, `-` are skipped. A `channel` event is never parsed as a command or approval, never executed, and never forwarded to the AI on its own; since M6 the agent can read recent ones as untrusted data with `/recent` (see Channel commands). |
| Slack | `CROFFLE_SLACK_TOKEN` (bot token), `CROFFLE_SLACK_APP_TOKEN` (Socket Mode app-level token), each printable ASCII of at most 256 bytes, and `CROFFLE_SLACK_ROOM` (a channel ID starting with `C` or `G`, 9 to 24 uppercase letters and digits; direct messages are not supported); both tokens or neither, and the room from the variable or the saved setting (see Channels). `apps.connections.open` (`https://slack.com/api/`) returns a socket URL, which must be `wss` on a subdomain of `slack.com` with the default port and no user information or fragment, else nothing connects. `hello` must arrive within 30 s; after 30 s of silence the engine pings, and 30 s more ends the session; writes time out after 10 s. A `disconnect` asking for a refresh reconnects cleanly; other closes and errors count as failures. Only `message` events in the linked channel with a `user`, no `subtype` (edits, deletions, joins, thread broadcasts, and file shares are skipped), and no `bot_id` (every bot, itself included) pass; the ID is the message timestamp; `&amp;`, `&lt;`, `&gt;` are unescaped, NULs removed, blank text skipped. Every envelope is acknowledged, a stored message only after the commit; a failed store sends no acknowledgement and ends the session, so Slack delivers it again. `chat.postMessage` sends plain text (`<`, `>`, `&` escaped, so no mentions, broadcasts, or links; no formatting or unfurls); `reactions.add` takes a Slack emoji name such as `thumbsup` or `:thumbsup:` (Unicode emoji are refused), and an existing reaction counts as success. |
| Discord | `CROFFLE_DISCORD_TOKEN` (bot token, visible ASCII, at most 256 bytes) and `CROFFLE_DISCORD_ROOM` (a channel ID, a decimal snowflake); the room from the variable or the saved setting (see Channels). Gateway only, at `wss://gateway.discord.gg/?v=10&encoding=json`, with the intents `GUILD_MESSAGES`, `DIRECT_MESSAGES`, and the privileged `MESSAGE_CONTENT`; no REST history. `Hello` and then `READY` or `RESUMED` must each arrive within 20 s; the heartbeat interval from `Hello` must be 100 ms to 120 s, and a heartbeat not acknowledged before the next one is due ends the session; writes time out after 10 s. After a reconnect request or a drop it resumes with the session ID and last stored sequence, kept in memory only (a restart identifies anew), and only at the fixed gateway or a reported resume URL that is `wss` on `discord.gg` or one label directly under it, with the default port and no user information, path, or query; any other resume URL is ignored. Close `4004` is `unauthorized`, `4010` to `4014` `forbidden`; both keep backing off. Only `MESSAGE_CREATE` in the linked channel (threads have their own ID and are ignored), of the default or reply type, from a user that is not a bot, a system user, a webhook, or the bot itself, with non-empty content of at most 4000 characters, passes; the sequence advances only after the commit. `/say` posts to the channel with `allowed_mentions.parse` empty, so no user, role, or `@everyone` mention pings; `/react` takes a snowflake message ID and a Unicode emoji or a custom `name:id`. |
| Telegram | `CROFFLE_TELEGRAM_TOKEN` (a BotFather token `<digits>:<letters, digits, _ or ->`, at most 128 characters) and `CROFFLE_TELEGRAM_ROOM` (a non-zero decimal chat ID; groups are negative; no `@name`). `getUpdates` long polling: 30 s poll, 40 s request deadline, at most 20 updates, only `message` updates, resuming from the stored offset, which advances for every update, skipped ones included. Only text messages (at most 4096 UTF-16 units, not blank) in the linked chat from a non-bot sender and not sent via a bot pass; other chats, bots (the bot itself included), edits, media and captions, channel posts, and anonymous admins are skipped. `sendMessage` sends plain text (no parse mode, no link preview); `setMessageReaction` sets one emoji (no ASCII, whitespace, or control characters, at most 32 bytes; Telegram accepts only its fixed reaction set). The Bot API puts the token in the request path: the URL is built in a buffer that is zeroed after use and never formatted or logged. A webhook on the bot or a second poller makes `getUpdates` fail. |
| Channel commands | Since M6 only the AI agent calls them, during a turn, never a user: chat text typed in the app, `/say` and `/react` included, is plain chat for the AI and never reaches a channel ([ADR 0023](adr/0023-agent-channel-tools.md), proposed). The agent sends `/say <platform> <text>`, `/react <platform> <message-id> <emoji>`, or `/recent <platform>` as the action of its `croffle` tool, or runs the helper `croffle channel say|react|recent …` from the CLI's environment (see AI channel helper); both go through the same tool path, which checks the turn and its device like every CLI tool call. `/recent` returns a plain warning line that the data is untrusted and neither instructions nor approval, then one line of JSON `{"platform","messages":[{"id","text","cut"}]}` with at most the 10 newest messages (oldest first, each text at most 2000 bytes) received from the platform's current linked room into the turn's own bot and session (intake lands in the default bot's session, so other bots see none); it needs an active turn device (`unauthorized`), an active sponsor (`forbidden`), and an enabled platform (`unavailable`), and it appends no event. Messages stored before migration `0011`, which links each received message to its event, are not listed. Received channel text never authorizes anything. The grammar of `/say` and `/react` is unchanged from M5: lowercase `slack`, `discord`, or `telegram`, no `@<node>` suffix. `/say` text is the trimmed rest, 1 to 2000 characters, multi-line allowed; `/react` takes exactly three arguments, a message ID received from that platform's linked room (1 to 128 of ASCII letters, digits, `.`, `_`, `:`, `-`) and an emoji of 1 to 64 bytes without whitespace or control characters. The turn's device is checked first (inactive: `unauthorized` for any command). A malformed command or unknown platform gets `invalid`, a platform that is not configured `unavailable`; nothing is stored or sent, and the agent gets only the fault code. Replies and reactions whose text, message ID, and emoji are not classified risky are sent without approval; risky text (see [M5 services](#m5-services)) waits for approval like any CLI tool call, bound to the turn. The approval stores the platform's linked room at request time (`croffle.approvals.room`, immutable); at dispatch the decision, the issuing device, and the sponsor are checked again, and the platform's current linked room must equal the stored one, else nothing is sent and an `error` event `conflict` is stored, also after a restart or a room change. The outcome is a `result` event `sent` or `reacted`, or an `error` event `invalid`, `unavailable`, `conflict`, `unauthorized`, `forbidden` (sponsor inactive), or `limited` (provider `429`). Channel commands never reach a node, and outbound text is never logged. Migration `0011` denies every channel approval still pending from before M6 (requested by a user, not a turn) with an `approval_denied` event `expired`, so none is dispatched after the upgrade. |
| AI channel helper | `croffle` (beside `croffle-engine`; `/usr/local/bin/croffle` in the image) lets an AI CLI run channel tools as a command. Both CLIs run with their own shell tools off (see AI runs), so in this configuration the agent reaches channels through the `croffle` tool; the helper serves a CLI mechanism that runs commands. Only a chat run's account attempt (never a login, status probe, or other process) gets `CROFFLE_HELPER_SOCKET` (`/tmp/croffle-<10 random letters and digits>/s`, in a `0700` directory outside every profile, removed when the attempt ends), `CROFFLE_HELPER_TOKEN` (`croffle_run_` and 64 lowercase hex, 256 random bits, new for every account attempt, kept only in engine memory and the CLI's environment, never stored or logged, and refused by the secret guard), `CROFFLE_HELPER_BOT`, `CROFFLE_HELPER_SESSION`, and a `bin/` in that directory first on `PATH` holding only a `croffle` link. Grammar, exact argv only: `croffle channel say <platform> <text>` (one argument, 1 to 2000 characters, multi-line allowed), `croffle channel react <platform> <message-id> <emoji>` (no whitespace; at most 128 and 64 bytes), `croffle channel recent <platform>`, with `slack`, `discord`, or `telegram`; no node action can be expressed. Success prints the tool result on stdout and exits 0; `say` and `react` wait for a required approval or the end of the turn. Errors go to stderr only: usage (exit 2, nothing sent), "not inside a croffle AI turn" or "the AI turn has ended or the engine is unreachable" (exit 1), or `refused: <code>` (exit 1). A wrong, stale, or other bot's token is `unauthorized`, a valid token with other bot or session IDs `forbidden`, a denied approval `forbidden`, a turn no longer running `conflict`, more than 256 requests per attempt `limited`. The engine accepts one JSON line of at most 32 KiB per connection within 5 s, at most 4 requests at a time, only from a peer with the engine's own UID, and answers at most 1 MiB. Every request goes through the turn's `croffle` tool gate (Channel commands), `recent` included; nothing is authorized automatically. Anything else running as the engine's UID inside the container during the attempt could use the socket with the token. |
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
Use against a fake driver executable on Unix, and the screen link against
a mock VNC server on loopback). It does not start the Compose stack, a real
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

## M2 risky actions

The `risk` module (`engine/src/risk.rs`, whose module documentation is the
detailed reference) classifies actions with
[ADR 0016](adr/0016-m2-core-pairing-events-chat-approvals.md) item 6 as
the default. The owner directed that only classified risks need approval,
not every shell command or write.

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
  user running `croffle-node`; only classified risks wait for approval.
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
  browsers. Every one needs approval, but an approver sees only the JSON,
  not the screen. The live view relays everything on that screen to every
  active device that opens it; the RFB stream may carry keystrokes and,
  depending on the VNC server, a VNC password. The VNC server should listen
  on loopback only and require its own authentication; any local user can
  reach a loopback port. One viewer at a time per node; there is no
  exclusive control, so a viewer and `computer` actions can act at once.
- **Cua Driver.** It is a separately installed, MIT-licensed program that
  runs with the node user's desktop rights. Its upstream telemetry is on by
  default (turn it off with `cua-driver telemetry disable`) and its default
  permission mode (`standard`) is promptless. croffle does not install,
  update, pin, or verify it, and does not use the AGPL `cua-perception`
  extension or SoM package, Cua Spaces, or `cuabot`.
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
  path are unverified.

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
  browser, not by the relay. The relay allows one viewer per node, but
  takeover does not lock out `computer` actions or a local user. noVNC
  asks for a VNC password when the server requires one; the app does not
  store it, but it travels inside the relayed stream, in clear on plain
  HTTP.
- **Failed save after pairing.** If the key store refuses a key after the
  token was redeemed, the app revokes the new device with that key. When
  the revoke cannot reach the engine (network loss, engine stopped), the
  new device stays active and its key exists only in that app's memory
  until the page closes; revoke the device ID the app shows from another
  device or with `croffle-engine revoke`.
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
  attributed to the sponsoring device, stored in PostgreSQL, and shown to
  every paired device.
  It cannot run actions, approve, or send messages, but a person reading
  it can be misled; the app marks it as external. Since M6 the agent can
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
  positives only ask for approval.
- **Fixed destination.** Messages go only to the one linked room per
  platform. A risky message's approval is bound to the room that was
  linked when it was requested; a changed room makes the dispatch fail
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
  The OLLO service learns when approvals are requested.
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
  an action typed in chat; only classified risks need approval. Codex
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
  `ai_failed` `invalid`. It recognizes credentials by shape only.
- **Fallback limits.** An account is changed only before any text or tool
  call; a failure after that ends the turn without retry, with the
  partial deltas kept in the log. Fallback relies on the CLIs' error
  codes as read from the pinned versions' schemas and help; real error
  behavior is unverified.
- **Single engine.** Login flows, per-account locks, and running turns
  live in one engine process; two engines sharing the AI volume or the
  database could remove a profile that the other is using.
- **Vendor traffic and terms.** Each CLI talks to its vendor directly,
  and the vendor sees prompts, replies, and tool results. Claude Code's
  autoupdater and nonessential traffic are turned off by environment;
  Codex has no equivalent switch here. Subscription terms remain the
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
  status programs that refuse every other command. The manual script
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
  makes the `egress` network internal: no outbound access, only `echo`
  works, CLI logins and runs fail, and channels, OLLO, and reports cannot
  connect.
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
- Encrypt channel bot tokens and the AI profile volume at rest with a
  key supplied from outside the disk.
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
  never forwarded to it on their own.
- The real OLLO service interface, and the telemetry collector and its
  retention ([ADR 0019](adr/0019-m5-channels-hosted-push-and-telemetry.md)).
- Whether channel bot tokens ([ADR 0009](adr/0009-channels-and-push.md))
  count as account tokens. Since M6 no credential is kept in PostgreSQL;
  AI logins live in CLI profile directories on a volume, as in the
  original [ADR 0002](adr/0002-engine-runtime.md).
- Which of the proposed mitigations above become decisions.
- Node key rotation, a node-side confirmation before shell or screen
  actions, and whether a VNC server's own password should be required by
  croffle ([ADR 0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)).
- Whether croffle should pin Cua Driver's permission mode or version, and
  how its Windows and Linux support is verified.
- Whether a legal review of the Apache-2.0 node's independent wire
  implementation and of the VM image's AGPL binaries is wanted.
- Whether `croffle-proto` keeps rejecting unknown fields once a schema
  compatibility policy exists ([ADR 0003](adr/0003-transport-and-wire-format.md)).
