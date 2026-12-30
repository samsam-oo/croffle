# 0375 — Typed RPC and retirement of the app REST API

- Status: proposed
- Phase 2 rollout amended by [0376](0376-coordinated-app-rpc-cutover.md):
  owner-directed 2026-12-31 coordinated engine/web/native 1.0.3 switch, no
  1.0.2 compatibility. This record's phase 1 implementation, route snapshot
  and then-open questions remain historical, not the active inventory.
  See [current methods and retained protocols](../rpc.md).
- Date: 2026-12-31
- Deciders: project owner (protocol details pending review)
- Owner direction, 2026-12-31: “모든 통신을 rpc 기반으로 변경 (rest api 제거, 실시간 및 안정성 확보)” — move communication to RPC, remove the REST API, and provide real-time updates and reliability.
- Drafted, not individually accepted: the endpoint, schema, method names,
  limits, retry rules, migration stages and HTTP exceptions below. The owner
  direction is not acceptance of this ADR or of a new visual design.
- Extends [0003](0003-transport-and-wire-format.md); proposes replacing the
  app HTTP APIs described across earlier ADRs, including
  [0016](0016-m2-core-pairing-events-chat-approvals.md),
  [0018](0018-m4-app-client-shell-and-device-credentials.md),
  [0287](0287-chats-read-on-one-device-are-read-on-all.md) and
  [0318](0318-files-in-chat.md). Those records remain historical; their
  routes are not deleted in phase 1.

## Context

The app already has a binary protobuf WebSocket event log at `/ws`, but most
reads and changes use JSON HTTP routes, with separate polling. The node
already has an outbound RPC link at `/node`. Calling both “RPC” does not
make the app's remaining HTTP calls, polling or reconnect behavior disappear.

This work has two deliberately separate phases. Phase 1 adds a typed
foundation and migrates **read marks and chat files** end to end. Phase 2
requires a separate coordinator instruction after integration with the other
feedback groups: inventory again, migrate every remaining first-party call,
replace polling with push, and only then remove app REST handlers. No REST
route is removed in phase 1, and the production app still uses `/ws` for its
log. The separately usable RPC subscription is not another live connection
started on every page alongside that log.

The inventory below is the router snapshot for this phase, not a promise
that concurrent groups will add no routes. Its sources are
[`engine/src/http.rs`](../../engine/src/http.rs),
[`connect.rs`](../../engine/src/connect.rs),
[`mcp/oauth.rs`](../../engine/src/mcp/oauth.rs) and
[`web.rs`](../../engine/src/web.rs). It includes dynamic paths, explicit
non-REST protocols, browser documents and bootstrap endpoints, not just
`/api/*`. Test-only mock servers are not product routes.

## Decision

The following are proposed implementation defaults, not owner-accepted
requirements.

### 1. Separate, versioned app RPC connection

- `GET /rpc` upgrades to WebSocket with required subprotocol
  `croffle.rpc.v1`. It shares engine ingress, same-origin checking and the
  no-query guard. The Vite development proxy also forwards `/rpc` upgrades.
  Keys never go in URLs or the subprotocol. There is no new CORS permission,
  cookie authentication or native privilege.
- Messages are binary canonical protobuf, not JSON, in
  [`proto/croffle/v1/rpc.proto`](../../proto/croffle/v1/rpc.proto), package
  `croffle.v1`. The Rust codec exposes `decode_rpc`, `encode_rpc` and
  `MAX_RPC_BYTES`. A complete frame, including protobuf overhead, is at most
  65,536 bytes. Unknown fields, duplicate/noncanonical encodings, missing
  payloads and invalid reused nested messages are rejected. Text frames are
  not RPC. Structural decoding does not replace method authorization or
  semantic validation.
- `RpcFrame` has `uint32 id = 1`, `uint32 timeout_ms = 2`, then a typed
  `oneof payload`; there is no arbitrary method string, JSON body, URL
  forwarding or generic HTTP bridge. Existing `Authenticate`, `Ping`,
  `Error` and `Event` messages are reused. The remaining payloads are
  `RpcReady`, `RpcCancel`, `RpcSubscribe`, `RpcSubscribed`, `RpcMarkRead`,
  `RpcOk`, `RpcUpload`, `RpcChunk`, `RpcCredit`, `RpcUploaded`,
  `RpcListFiles`, `RpcFiles`, `RpcDownload` and `RpcData`.
- ID 0 is connection-only: authenticate, ready, ping echo and connection-level
  error. A connection-level error need not be terminal for the client:
  `limited`, `unavailable` and `timeout` reconnect through the same bounded
  safe-retry path. Authentication/revocation failures and `invalid` protocol
  errors remain terminal; they do not trigger that reconnect path.
  Authentication is the first frame, within 10 seconds, with device key and
  `Authenticate.cursor = 0`; the subscription owns its replay cursor.
  `RpcReady.device_id` identifies the active device, not an account chosen
  by the caller. A node key does not authenticate an app connection.
- New calls use strictly increasing nonzero IDs on each socket, never
  reused. Upload chunks and cancel reference the original ID. The socket
  must be replaced before IDs are exhausted. Replies carry the matching ID;
  frames from an obsolete socket cannot complete a current call.
- New calls, including subscribe until its initial catch-up completes, set
  `timeout_ms` in `1..=180000`; other frames set it to 0. Errors contain
  only existing public `Fault` codes, with `timeout` for a deadline, not
  database errors, paths or request contents. `RpcCancel` is best effort
  and silent. A timeout or cancel is not proof that a write did not commit;
  late results are ignored.
- At most 16 calls per connection, including one subscription, are active.
  At most six are partial uploads; 12 upload permits per engine process
  bound accumulation across connections and accounts to 132 MiB of original
  and extracted payload bytes, not total process memory or storage. Replicas
  each have their own semaphore. Bounded writes and chunk credits prevent
  unbounded producer queues. A stalled or disconnected consumer cannot retain partial work
  indefinitely. Limits are not permission checks.

### 2. Authentication, scope and revocation

The first authentication selects the account workspace through the existing
account routing and validates an active device in it. A request cannot name
another account or make a node key a device key. Calls and subscription
deliveries recheck that device; the connection also checks revocation on its
periodic wake. Terminal authentication/revocation failures end the socket.
Domain handlers keep their own object visibility, account, device and
transaction checks; passing the handshake alone grants no access to another
workspace, channel-only history or another device's staged upload.

The same admitted-address and trusted-proxy policy applies before upgrade.
`ws://` on a trusted LAN remains plaintext, with the same interception and
same-origin script risks as HTTP; protobuf is not encryption. Public use
needs `wss://`. See [security boundaries](../security.md#app-rpc).

A later migration of Vault or OAuth methods must explicitly preserve their
extra transport and flow checks. A generic `/rpc` origin check must not
bypass the current `/api/vault` local-address-or-HTTPS restriction, a native
callback's port/cookie/state binding, or external app OAuth permissions.
Those methods are not exposed on phase 1 RPC.

### 3. Resumable events without a second production log

`RpcSubscribe.after` is exclusive, 0 means the beginning of the visible log,
and a cursor ahead of the workspace log is `conflict`. Catch-up reads the
durable log in order and sends only events visible to this device. It then
answers `RpcSubscribed.through`, advancing over hidden events too, before
continuing live `Event` frames on that subscription's ID. The initial call
deadline ends at `subscribed`; the subscription stays live until cancelled,
revoked or disconnected. It is not `/ws`'s cursor-0 newest-page snapshot.

Reconnect authenticates again, creates a new subscription and resumes after
the last applied cursor. The client applies a cursor once, ignores stale
socket frames and does not treat replay as a new user notification. Cursor
ordering and the existing single event writer prevent a commit-order gap;
replay, not an in-memory notification queue, recovers missed wakeups. A
client must advance a checkpoint only after applying the events it covers.
A `through` checkpoint must never skip unapplied visible events.

The phase 1 transport exports this subscription API for independent use.
Moving the main app log and roster/settings/shared-room polling to it is
phase 2, not a phase 1 claim of push for every live view.

### 4. Phase 1 methods

| Request | Reply and behavior | Retry boundary |
|---|---|---|
| `RpcMarkRead {chat, cursor, room, count}` | `RpcOk`; exactly one valid `(chat,cursor)` or `(room,count)` pair, the unused pair zero/empty. Reuses monotone account marks and `chat_read` events; future cursors/room counts are `conflict`, unlike REST's existing clamping. | Safe to repeat the same mark; never moves backwards or duplicates an unchanged mark's event. |
| `RpcUpload {token, name, kind, size, text_size, truncated}` followed by `RpcChunk {offset,data}` | `RpcCredit {offset}` controls input; terminal `RpcUploaded {id}` is the staged attachment ID used by existing `SendChat.file_ids`. | Restart from byte 0 with the same token and identical inputs after reconnect, within the original total deadline. |
| `RpcListFiles {cursor}` | `RpcFiles {files}` with each file's `name`, `kind`, original `size` and `truncated`; existing visible-event and original-event attachment rules. | Read-only, safe to retry. |
| `RpcDownload {cursor,index,offset}` | `RpcData {offset,size,data}`; `size` is the full original's size, not the range length. | Read-only ranges, safe to retry. |

An upload token is 16 random bytes made with `crypto.getRandomValues`, also
available on supported LAN HTTP clients; there is no insecure random
fallback. Original bytes are followed by extracted UTF-8 text, without
base64. Text and CSV have no separate extracted part. The engine keeps the
existing file kinds, signatures, filename rules, nonblank UTF-8 text limits,
1 MiB text/CSV or extracted-text bound, 10 MiB PDF/workbook original bound,
24 staged uploads per device, ten-minute attachment lifetime and six combined
image/file attachments per message. The engine does not parse PDF or Office
files or establish that extracted text matches an original.

Only after acceptance does the server send initial credit 0. For each credit
the client sends exactly `min(49152, remaining)` bytes at that offset. The
next credit advances it; the final response is `RpcUploaded`, not another
credit. Metadata, chunk sizes and offsets are checked, as well as frame size.
Partial state and its resource permit are released on cancel/disconnect.
Nothing appends attachment bytes, filenames or extracted text to the event
log or transport logs.

Durable transactional deduplication is scoped to device plus token and a
fingerprint of the complete request. Identical completed retries return the
same upload ID, including a retry after the original response was lost;
different inputs with that token are `conflict`. Migration
[`0181_rpc_uploads.sql`](../../engine/migrations/0181_rpc_uploads.sql) stores
the device ID, 16-byte token, 32-byte fingerprint and 32-character upload ID,
not file content. Receipts survive file expiry and attachment and remain
until device revocation cascades their deletion; retrying never recreates
a consumed or expired upload. The old ID can therefore be returned without
being attachable again. Upload state is not a cross-device identifier or a
permanent reusable attachment.

The 24-staged-file limit and the upload semaphores do **not** bound lifetime
receipt count or database/index overhead: every distinct completed upload
adds a durable row. A retention or quota change needs review because deleting
a receipt can permit a late retry to create a second upload. There is no
automatic receipt pruning in phase 1. The SQLx migration runner accepts
numbering gaps; reserved feedback migration ranges need not be filled with
dummy migrations.

A download is one unary range at a time, with exactly
`min(49152, remaining)` original bytes from the requested offset. The client
assembles them into an inert download, not an HTML page on the engine origin.
Existing native download restrictions remain. Images keep their existing
transport in this phase.

The app retries only these safe operations, inside the original total
deadline across reconnects. Transient ID-0 `limited`, `unavailable` and
`timeout` errors use that same reconnect/retry path, not a fresh total
deadline. Cancel, authentication/revocation failures and invalid protocol
errors do not trigger retries. There is no generic retry of arbitrary future
writes, nor REST fallback for the migrated calls. A send-chat, OAuth start, invitation or
command must acquire its own idempotency design before automatic retry.

### 5. Route inventory and concrete replacement plan

Legend: **G** means `GET` and axum's implicit `HEAD` for an ordinary read;
**P** means `POST`; **W** means `GET` WebSocket upgrade (implicit `HEAD`
reaches the route but cannot upgrade). Explicit `GET` below excludes `HEAD`.
No other verb is supported; known routes reject other methods and unknown
paths remain 404. In particular there are no current `PUT`, `PATCH` or
`DELETE` app routes. Parameters in braces are dynamic segments, not a list of
current database objects. Queries remain forbidden except the specific
query-bearing routes noted below.

**P1** is the phase 1 protobuf method above; the HTTP handler remains.
**P2** names a concrete proposed typed method family, **not a method already
in `rpc.proto`**. Each existing `op`/`action` union becomes checked typed
variants under that family, preserving domain limits, permissions, returned
fields and transaction semantics; it is not an opaque JSON tunnel. `Get` and
`Change` below denote distinct typed requests, not HTTP verbs. Large payloads
need paging/chunking rather than raising the frame bound to fit today's JSON
body limit.

#### First-party app domain APIs

| Current path | Verbs | RPC replacement / stage |
|---|---|---|
| `/api/accounts` | G, P | P2 `AccountsGet`, `AccountsChange` (profile, members and roles retain their privilege checks). |
| `/api/social` | G, P | P2 `SocialGet`, `SocialChange`. |
| `/api/federation` | G, P | P2 `FederationGet`, `FederationChange`; owner/admin policy checks remain. |
| `/api/bots` | G, P | P2 `BotsList`, `BotCreate`. |
| `/api/bots/import` | P | P2 `BotImport`, chunked inputs; no blind replay of creation. |
| `/api/bots/delete` | P | P2 `BotDelete`. |
| `/api/bots/profile` | P | P2 `BotProfile` typed query/edit variants. |
| `/api/people` | G, P | P2 `PeopleGet`, `PeopleChange`; legacy-room app polling becomes a scoped subscription. |
| `/api/people/pending` | G | P2 `PeoplePending`; push pending changes. |
| `/api/nodes` | G | P2 `NodesList` plus grant/presence subscription. |
| `/api/nodes/pair` | P | P2 `NodeInvite`; no automatic mint-on-retry. |
| `/api/nodes/linked` | G, P | P2 `LinkedNodeGet`, `LinkedNodeInvite`. |
| `/api/nodes/{id}/scopes` | P | P2 `NodeSetScopes {id,...}`; preserve expected-grant compare-and-set. |
| `/api/nodes/{id}/name` | P | P2 `NodeSetName {id,...}`. |
| `/api/nodes/{id}/bot-import` | P | P2 `NodeBotImport {id,...}` discovery/read variants, chunked results. |
| `/api/mcp/nodes/{id}` | G | P2 `NodeMcpCatalog {id}`. |
| `/api/devices` | G | P2 `DevicesList` plus change subscription; no key material returned. |
| `/api/devices/{id}/revoke` | P | P2 `DeviceRevoke {id}`; close all affected transports. |
| `/api/chat/history` | P | P2 `ChatHistory` with exclusive cursor and bounded pages. |
| `/api/chat/context` | P | P2 `ChatContext`. |
| `/api/chat/compact` | P | P2 `ChatCompact`; a call cancel is not cancellation of a started turn. |
| `/api/chat/context/settings` | P | P2 `ChatContextSettings`. |
| `/api/chat/read` | P | **P1 `RpcMarkRead` → `RpcOk`.** |
| `/api/chat/search` | P | P2 `ChatSearch`, paged results. |
| `/api/chat/quotes` | P | P2 `ChatQuotes`. |
| `/api/chat/rewind` | P | P2 `ChatRewind`. |
| `/api/chat/rewind/undo` | P | P2 `ChatRewindUndo`. |
| `/api/chat/fork` | P | P2 `ChatFork`. |
| `/api/chat/hidden` | G, P | P2 `HiddenChatsGet`, `HiddenChatsChange`. |
| `/api/chat/images` | P | P2 `ImageUpload`, binary credited chunks and upload deduplication. |
| `/api/chat/images/{cursor}/{index}` | G | P2 `ImageDownload {cursor,index,offset}`, bounded binary ranges. |
| `/api/chat/files` | P | **P1 `RpcUpload` / `RpcChunk` → `RpcCredit` / `RpcUploaded`.** |
| `/api/chat/files/{cursor}` | G | **P1 `RpcListFiles` → `RpcFiles`.** |
| `/api/chat/files/{cursor}/{index}` | G | **P1 `RpcDownload` → `RpcData`.** |
| `/api/chat/tree` | G, P | P2 `ChatTreeGet`, `ChatTreeChange` plus scoped change subscription. |
| `/api/telemetry` | G, P | P2 `TelemetryGet`, `TelemetrySet`. |
| `/api/telemetry/report` | P | P2 `TelemetryReport`; preserve opt-out and content exclusion. |
| `/api/inbox` | G, P | P2 `InboxGet`, `InboxChange` plus subscription. |
| `/api/inbox/alerts` | G, P | P2 `AlertPolicyGet`, `AlertPolicySet`. |
| `/api/notifications` | G, P | P2 `NotificationsGet`, `NotificationsSet`; native registration caller also migrates. |
| `/api/notifications/web` | G, P | P2 `WebNotificationsGet`, `WebNotificationsSet`. |
| `/api/notifications/binding` | G | P2 `NotificationBinding`. |
| `/api/notifications/preview` | P | P2 `NotificationPreview`; retain device/preview authorization. |
| `/api/ai` | G | P2 `AiGet` plus account-status/settings subscription. |
| `/api/ai/accounts` | P | P2 `AiAccountCreate`. |
| `/api/ai/rename` | P | P2 `AiAccountRename`. |
| `/api/ai/settings` | P | P2 `AiSettingsSet`, preserving ordered-step validation. |
| `/api/ai/helper` | G, P | P2 `AiHelperGet`, `AiHelperSet`. |
| `/api/ai/images` | G, P | P2 `AiImagesGet`, `AiImagesSet`. |
| `/api/ai/approvals` | G, P | P2 `AiApprovalsGet`, `AiApprovalsSet`. |
| `/api/ai/learning` | G, P | P2 `AiLearningGet`, `AiLearningSet`. |
| `/api/ai/dreams` | G, P | P2 `AiDreamsGet`, `AiDreamsChange`, paged evidence. |
| `/api/ai/permissions` | G, P | P2 `AiPermissionsGet`, `AiPermissionsSet`. |
| `/api/ai/asking` | G, P | P2 `AiAskingGet`, `AiAskingSet`. |
| `/api/ai/remove` | P | P2 `AiAccountRemove`; preserve profile cleanup. |
| `/api/ai/models` | P | P2 `AiModels`, bounded/paged per-account results. |
| `/api/ai/login` | P | P2 `AiLogin` typed start/status/code/cancel variants; private replies, no credentials in events. |
| `/api/ai/cancel` | P | P2 `TurnCancel`; distinct from cancelling an RPC wait. |
| `/api/jobs` | G | P2 `JobsList` with current query filters as typed fields; job changes pushed. |
| `/api/jobs/{id}` | G | P2 `JobGet {id}`, paged log bytes. |
| `/api/jobs/{id}/stop` | P | P2 `JobStop {id}`. |
| `/api/usage` | G | P2 `UsageGet`, existing query filters as typed fields and paged detail. |
| `/api/schedules` | G, P | P2 `SchedulesGet`, `SchedulesChange`. |
| `/api/skills` | P | P2 `Skills` typed list/read/change variants. |
| `/api/manage` | P | P2 `Manage` typed action/approval variants; preserve per-bot authority. |
| `/api/documents` | P | P2 `Documents` typed query/edit variants, paged/chunked text. |
| `/api/mcp` | G, P | P2 `McpGet`, `McpChange`. |
| `/api/mcp/oauth` | G, P | P2 `McpOAuthGet`, `McpOAuthChange`; flow protections survive transport migration. |
| `/api/integrations` | G, P | P2 `IntegrationsGet`, `IntegrationsChange`. |
| `/api/vault` | G, P | P2 `VaultGet`, `VaultChange`; method-specific HTTPS/local-client guard required. |
| `/api/vault/requests` | G, P | P2 `VaultRequestsGet`, `VaultRequestsChange`; same secure-input boundaries. |
| `/api/asking` | G, P | P2 `QuestionsGet`, `QuestionAnswer` / `QuestionCancel`. |
| `/api/channels` | G, P | P2 `ChannelsGet`, `ChannelsChange`; large histories paged. |
| `/api/connect` | P | P2 `ConnectedApps` typed management/inbox variants; external `/mcp` is separate. |
| `/api/connect/consent` | P | P2 `ConnectedAppConsent`; same pending request and device binding. |
| `/api/mcp/oauth/callback` | P | P2 `McpOAuthNativeComplete`; preserve callback port, cookie, state and starting-device binding. The GET form below remains HTTP. |

`/api/jobs` and `/api/usage` use the query-aware origin guard today; that is
not permission to add queries to `/rpc`. Ordinary G routes' implicit `HEAD`
is an implementation detail, not a separate RPC method to invent.

#### Existing and new streaming protocols

| Current path | Verbs | Replacement / exception |
|---|---|---|
| `/rpc` | W | Phase 1 app RPC; keep as the versioned upgrade entry point. |
| `/ws` | W | Phase 2 `RpcSubscribe` for the app log, plus typed `SendChat` and `DecideApproval` requests for its current actions. Production `/ws` remains throughout phase 1. |
| `/node` | W | Already RPC; keep the outbound node protobuf link and its independent Apache codec, not an app/device session. |
| `/api/nodes/{id}/screen` | W | P2 `ScreenOpen {node_id}` stream with explicit close, flow control and scoped binary RFB data; no new inbound node port. |
| `/api/nodes/{id}/browser/{bot}` | W | P2 `BrowserOpen {node_id,bot_id}` stream for browser frames/input. |
| `/api/browser/{bot}` | W | P2 `BrowserOpen {bot_id,default:true}` stream for the default browser. |
| `/api/sessions/{id}/screenshots` | W | P2 `ScreenshotsSubscribe {session_id}` with bounded binary images. |

These streams are not ordinary REST reads. Replacing their URLs still needs
an explicit bounded media-stream schema and the existing view/control,
scope, bot and revocation checks. Phase 1 file chunks are not a ready-made
RFB or browser-control implementation.

#### Bootstrap, external protocols and HTTP exceptions

“Remains HTTP” does not mean unguarded, plaintext on the public internet,
or callable with an app device key in place of its own credentials.

| Current path | Verbs | Treatment and reason |
|---|---|---|
| `/healthz` | G | Remains HTTP: container/proxy readiness and native server discovery need a small unauthenticated health probe. |
| `/api/app-versions` | G | Phase 1 HTTP bootstrap for native minimum versions. P2 candidate `EngineInfo` pre-auth RPC; keeping a public compatibility URL is an open decision, not an outsider-mandated permanent exception. |
| `/api/pair` | P | Phase 1 HTTP for web, native-linked node and standalone node onboarding. P2 candidate isolated pre-auth `Pair` with existing token/account/kind/rate-limit rules; phase 1 `/rpc` accepts device authentication only, never anonymous domain calls. Not a permanent REST exception decided here. |
| `/api/people/exchange` | P | Remains HTTP in phase 1 for legacy peer-engine interoperability; candidate separate peer `RoomExchange` RPC in phase 2, with negotiated rollout. Not app authentication and not yet approved as a permanent exception. |
| `/api/federation/exchange` | P | Same boundary for federated peers; candidate peer `FederationExchange` RPC. Existing peer verification, size and timeout checks remain meanwhile. |
| `/hooks/{id}` | P | Remains HTTP: outside senders deliver signed incoming webhooks to this URL; preserve signature, replay, body and rate checks, never accept a device key instead. |
| `/mcp` | P | Remains the external MCP Streamable HTTP JSON-RPC endpoint. OAuth-bound external grants, not app RPC/device authority. No GET event stream, HEAD or DELETE session endpoint. |
| `/.well-known/oauth-protected-resource` | G | Remains HTTP: OAuth protected-resource discovery. |
| `/.well-known/oauth-protected-resource/mcp` | G | Remains HTTP: resource-specific discovery. |
| `/.well-known/oauth-authorization-server` | G | Remains HTTP: authorization-server discovery. |
| `/oauth/register` | P | Remains HTTP: outside OAuth clients register here. |
| `/oauth/authorize` | GET | Remains HTTP with its OAuth query: the system browser visits it. HEAD is explicitly rejected so it cannot create consent work. |
| `/oauth/token` | P | Remains HTTP: outside OAuth clients exchange codes/tokens here. |
| `/api/mcp/oauth/callback` | GET | Remains HTTP with the provider's callback query; HEAD explicitly rejected so it cannot consume a flow. The authenticated native POST form migrates separately above. |
| `/mcp/oauth/connected` | G | Remains HTTP: fixed, non-secret result document after callback. |
| `/mcp/oauth/failed` | G | Remains HTTP: fixed failure document after callback. |

#### Static documents and assets

Every path below serves the engine's built document with **GET and HEAD**
only when web assets are configured. All remain HTTP: a browser must fetch
the app before it can open RPC, and copied links/reloads must still work.
These are document routes, never alternate unauthenticated data APIs. Dynamic
parameters are checked by `web.rs`; a registered route with an invalid shape
still returns 404.

| Current document path | Treatment |
|---|---|
| `/` | HTTP document; pairing fragments are client-side, never HTTP query credentials. |
| `/chats` | HTTP document. |
| `/chats/new` | HTTP document; only this document takes the checked `?bots=...` query. |
| `/chats/new-bot` | HTTP document. |
| `/chats/inbox` | HTTP document. |
| `/chats/people` | HTTP document. |
| `/chats/people/join` | HTTP document. |
| `/chats/shared/{room}` | HTTP document. |
| `/chats/{chat}` | HTTP document. |
| `/chats/{chat}/messages/{cursor}` | HTTP document. |
| `/chats/{chat}/screen/{node}` | HTTP document. |
| `/chats/{chat}/browser/{node}` | HTTP document; `node` can be `default`. |
| `/chats/{chat}/browser/{node}/bots/{bot}` | HTTP document. |
| `/settings` | HTTP document. |
| `/settings/{section}` | HTTP document, including the supported new-item addresses matched here or below. |
| `/settings/{section}/items/{item}` | HTTP document for the supported search items. |
| `/settings/bot-settings/{bot}` | HTTP document. |
| `/settings/bot-settings/{bot}/{view}` | HTTP document for supported bot views. |
| `/settings/channels/{channel}` | HTTP document; also `new`. |
| `/settings/channels/{channel}/{view}` | HTTP document for supported views, including new channel kinds. |
| `/settings/nodes/{node}` | HTTP document. |
| `/settings/nodes/{node}/scopes` | HTTP document. |
| `/settings/devices/{device}` | HTTP document. |
| `/settings/ai-accounts/{account}` | HTTP document; also `new`. |
| `/settings/ai-accounts/{account}/edit` | HTTP document. |
| `/settings/mcp/{server}` | HTTP document; also `new`. |
| `/settings/mcp/{server}/{view}` | HTTP document for supported views. |
| `/settings/integrations/{app}` | HTTP document. |
| `/settings/integrations/{app}/{view}` | HTTP document for supported views. |
| `/settings/skills/{skill}` | HTTP document; also `new`. |
| `/settings/schedules/{schedule}` | HTTP document; also `new`. |
| `/settings/schedules/{schedule}/edit` | HTTP document. |
| `/settings/schedules/bots/{bot}` | HTTP document. |
| `/assets/{name}` | HTTP asset, only a startup-loaded allowlisted regular file; includes `/assets/notifications.js`, the stable no-store push worker. |

Other document queries redirect to the same checked path without the query;
assets reject queries. There is no general static-file or SPA fallback, no
`GET /index.html`, no arbitrary nested asset path, and no extra product
`/chats/people/create` or `/chats/people/other` route merely because an old
source comment names one. The router's actual paths above are authoritative.

#### Incoming integration additions, not yet on this branch

The integration coordinator reports these bot-tools routes and chat-ui
callers for the later merge. They are **not part of the current-branch router
snapshot above**, not phase 1 RPC methods and not verified here. Reconcile
their final routing, HEAD behavior, response bounds and authorization when
the integration branch lands.

| Incoming path | Reported verb and query | Proposed phase 2 RPC replacement |
|---|---|---|
| `/api/bot-waits` | Paired `GET`; required `session_id=<chat>`, optional `limit=1..100` and `before=<handoff>:<position>`. | `BotWaitsList {session_id, limit, before_handoff, before_position}` with a typed optional pagination cursor; preserve paired-device/session visibility and bounded pages. |
| `/api/bot-waits/{job_id}/reply` | Paired `GET`; required `session_id=<chat>`, optional `offset=<UTF-8 byte>`. | `BotWaitReply {job_id, session_id, offset}` with bounded reply pages and validated UTF-8 byte offsets; preserve job/session authorization rather than trusting either supplied ID. |

Chat-ui is reported to consume both routes. Its incoming
`context_compacted` event uses the existing event log, not a new HTTP route.
Phase 2 carries that event through `RpcSubscribe` with the same ordered
replay/checkpoint rules and migrates the two new callers alongside the
existing chat-context methods. These first-party reads are not permanent
HTTP exceptions.

### 6. Node, native and remaining client cutover

- **Standalone and bundled node:** continue one outbound `/node` WebSocket,
  using `node/src/wire.rs`'s independent Apache-2.0 protobuf implementation.
  No dependency on AGPL `croffle-proto`, generated app types, or web code is
  introduced. MCP requests/results, cancellation, scope changes and screen
  data already use that link. `node/src/client.rs` still redeems its token at
  `POST /api/pair`; migrating this bootstrap is phase 2. It must retain
  expected-kind checking, stdin-only token input and local state protections.
- **Native webview:** loads the same trusted engine page and therefore the
  same web RPC transport. It does not acquire a second native key store or
  broader Tauri IPC/navigation rights. Engine switching or disconnect closes
  that key's shared RPC client; no stale response crosses an engine/pairing
  boundary. Existing OS key storage and local-node consent remain unchanged.
- **Native Rust callers remain:** `native/src/managed/engine.rs` uses
  `GET/POST /api/nodes/linked`, `GET /api/bots`, `GET /api/nodes`,
  `POST /api/nodes/{id}/scopes` and `POST /api/devices/{id}/revoke`.
  Phase 2 maps these to the typed node/bot/device methods above, without
  weakening expected-grant checks or starting a local node from an untrusted
  page. `native/src/mcp.rs` starts flows/approvals through
  `POST /api/mcp/oauth` or `POST /api/manage`, then forwards the native
  callback by `POST /api/mcp/oauth/callback`; all three first-party calls
  migrate together with their flow bindings. The native loopback **GET**
  callback path `/api/mcp/oauth/callback` stays HTTP because the external
  browser must reach it. `native/src/mobile_update.rs` still fetches
  `GET /api/app-versions`; `native/src/server.rs` still probes
  `GET /healthz` before loading the page.
- **Remaining web callers:** pairing/bootstrap, rosters and device/node
  polling, chat tree/history/search/context/send/approval/stop, images,
  friends/shared-room polling, Inbox/notifications, AI accounts/login/model
  settings, documents/skills/schedules/jobs/usage, Vault and integrations
  retain their current HTTP or `/ws` callers in phase 1. The inventory's P2
  methods cover these, not just the central HTTP helper; domain-local
  adapters, native quick actions and engine-switch teardown must be included
  in the later caller audit. Replace refresh polling with scoped push and
  bounded resynchronization, rather than leaving polling behind a renamed
  transport.
- **Outside connections:** Slack/Discord/Telegram protocols, outgoing
  webhooks, provider OAuth, MCP servers, push services, telemetry collectors,
  AI CLI stdio protocols and the browser service's local control protocol
  are their peers' contracts, not first-party app REST routes to tunnel
  through `/rpc`. Peer-engine private exchanges are the unresolved cutover
  above, not implicitly exempt forever.

## Alternatives considered

- Expanding `/ws`'s existing `Envelope` in place: not chosen for phase 1;
  its snapshot/action semantics and current app callers remain independent
  while the RPC foundation is introduced. Phase 2 still retires the old app
  stream rather than keeping two permanent redundant logs.
- JSON-RPC or an HTTP-path-over-WebSocket bridge: not chosen; the proposal
  keeps typed protobuf requests and explicit stream/resource limits.
- Deleting all HTTP now: not chosen; it would break bootstrap, standards-based
  OAuth/MCP/webhooks and unconverted first-party clients. Permanent HTTP
  exceptions are narrow and listed, not permission to retain an app REST API.
- Automatically replaying every write after a lost socket: not chosen;
  response loss cannot distinguish a committed write from an unstarted one.
- Sharing the app schema crate with the node: not chosen; it breaks the
  licensing boundary in [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md).

## Consequences

### Phase 1 implementation scope, separate from acceptance and verification

The phase 1 change comprises the protobuf/Rust codec, guarded engine RPC
module, read-mark and credited/deduplicated chat-file handlers with their
migration, the web transport, its domain adapters and migrated read/file
callers, and focused protocol/server/web tests. The main app's existing
`/ws` log remains the production stream; the resumable RPC subscription is
separately callable. Every old REST handler remains until phase 2, but the
migrated web calls have no REST fallback.

This lists the implementation slice, not evidence of passing checks or
real-device operation. Verification commands and required cases are in
[quality.md](../quality.md#app-rpc-coordinated-103-cutover); no check result is asserted here.
The native Rust and standalone-node bootstrap callers above are inventoried,
not converted in phase 1. No visual design is changed by this proposal.

### Deferred until phase 2 authorization

Re-inventory the integrated routes and every client, add the remaining typed
methods and their write idempotency policies, migrate the main log and all
live views, replace media transports with bounded RPC streams, migrate
native first-party HTTP calls and pairing, settle peer compatibility and
public-version bootstrap, then delete superseded handlers and transport
helpers. Retaining only standards/bootstrap exceptions must be demonstrated
by caller and route inventories, not by deleting a `/api` prefix.

Long-lived RPC needs resource budgets, observable coarse failures without
sensitive payload logging, coordinated schema deployment and slow-client
coverage. Canonical decoding deliberately rejects unknown additions, so a
future incompatible schema needs an explicit negotiated version rather
than assuming protobuf's usual unknown-field compatibility.

## Open questions

- Owner acceptance of the drafted wire contract, limits and retirement plan;
  only the direction to move to RPC/remove REST is owner-directed.
- Pre-auth bootstrap: isolate `Pair` and `EngineInfo` on a future RPC version,
  or retain narrowly named HTTP bootstrap endpoints? Default for phase 1:
  keep existing onboarding/version HTTP, no anonymous phase 1 RPC methods.
- Peer-engine exchange: negotiate a separate authenticated peer RPC protocol
  and deployment transition, or retain those interoperability HTTP routes?
  Default for phase 1: unchanged peer exchange, no app device authority.
- Replay retention, future protocol negotiation, lifetime upload-receipt
  growth and future methods' idempotency policies need review before
  extending the schema. Phase 1 upload receipts last until device revocation;
  this is not a promise of exactly-once arbitrary side effects or unlimited
  retained checkpoints.
- No new UI is approved here. Any visual change uncovered during later
  migration still needs owner confirmation.

These draft/open items are also tracked under
[Undecided and proposed](../../CONTEXT.md#undecided-and-proposed).
