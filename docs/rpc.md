# App RPC inventory — coordinated 1.0.3 switch

Owner switch dated **2026-12-31**: ship the engine, served web client and
installed **macOS, Windows, iOS and Android 1.0.3 apps together**. There is
**no 1.0.2 compatibility, paired app REST fallback or `/ws` fallback**.
[ADR 0376](adr/0376-coordinated-app-rpc-cutover.md) records the implementation
contract; [ADR 0375](adr/0375-typed-rpc-and-rest-retirement.md) retains the
historical phase 1 route snapshot, not the active API inventory.

This is the coordinated source/contract inventory, not verification evidence.
The integrated implementation and real-device workflows remain unverified
here; see [required checks](quality.md#app-rpc-coordinated-103-cutover).

## Entry points and wire contract

| Entry point                          | Purpose                                                                                   |
| ------------------------------------ | ----------------------------------------------------------------------------------------- |
| `GET /rpc`, `croffle.rpc.v1`         | Binary canonical protobuf app calls and the single production event subscription.         |
| `GET /rpc/media`, `croffle.media.v1` | Typed opening request for existing bounded screen/browser/screenshot streams.             |
| `GET /node`                          | Unchanged outbound node link, separate credentials, scopes and Apache codec. Not app RPC. |

The schemas in [`rpc.proto`](../proto/croffle/v1/rpc.proto) and the codecs,
[`engine/src/rpc.rs`](../engine/src/rpc.rs) and direct domain dispatch in
[`engine/src/rpc/domain.rs`](../engine/src/rpc/domain.rs) define the
implementation, rather than endpoint-shaped labels in older feature docs.
`domain.rs` matches the closed enum and directly invokes existing
HTTP-shaped domain handlers; it performs no network request or HTTP route
matching. The adapter locally constructs axum `Request`/`Body` values with
reconstructed JSON or binary bodies, endpoint-specific metadata and the
admitted handshake context. Only validated method metadata becomes the
corresponding internal headers or typed target arguments. The four
query-bearing methods below reconstruct a validated URI query for existing
domain parsers, not a caller-provided dispatch URI. Callers cannot select
dispatch by path, URL or HTTP verb, or supply arbitrary headers.

Domain calls use structured protobuf values through `RpcInvoke`/
`RpcReply`, not separate protobuf argument/result messages for every domain
method. Existing domain handlers retain their method-specific validation
and response/status shapes. This differs from the distinct typed
read-mark/file/action messages listed below. JSON reconstruction/encoding
is local to the adapter; no JSON message is sent on the app RPC wire.

- Complete frames are at most 65,536 bytes. Authenticate first on ID 0
  within ten seconds; a device key selects its workspace. Node keys do not
  authenticate app calls. Keys never appear in URLs or the subprotocol.
- New-call IDs are nonzero, strictly increasing per socket. Initial
  deadlines are 1–180,000 ms; chunks/cancel reference the original ID.
  At most 16 calls, including one subscription, are active per connection;
  at most six partial uploads are retained per connection.
- Domain `RpcInvoke` uses a closed `RpcMethod`, `target` for a dynamic ID,
  `index` for an image index, `scopes` for node scope negotiation, `etag` for
  conditional reads and `mime` for raw image upload. Native MCP flow
  metadata alone uses `port` and `cookie`; it is not a general header API.
  Only `NodesList`, `NodeSetScopes` and `NodeSetName` take `scopes`; with
  another method they are `invalid`, except exactly 31 with `LinkedNodeGet`,
  `LinkedNodeInvite`, `BotsList` and `DeviceRevoke`, which the desktop app up
  to 1.0.4 sends and the engine ignores.
- `data` contains binary `RpcValue`, except raw image bytes for
  `ImageUpload`. No-input calls use empty data. `RpcValue` distinguishes
  null, boolean, signed integer, unsigned integer, finite real, text, array
  and ordered object fields. Nonnegative integers use unsigned values;
  negative integers use signed values. Preserve exact 64-bit integers;
  reject duplicate fields, invalid/nonfinite values and excessive depth or
  size. JSON strings in web/domain adapters are an internal conversion
  boundary, not wire JSON.
- `size` declares aggregate input. Up to 49,152 bytes is inline; larger
  input starts with empty data, then each server credit requests the next
  exact `min(49152, remaining)` chunk at that offset. Encoded arguments
  are at most 64 MiB, additionally bounded by each domain operation.
  Chunked invoke input has a 64 MiB budget per account and a process-wide
  128 MiB budget, held through domain completion. Inline input does not
  spend these budgets. Cancel/disconnect/timeout releases both reservations.
- `RpcReply` has numeric domain `status`, `etag`, `browser`, `mime`, native
  `cookie`, total `size`, `offset` and `data`. `browser` reports default
  browser availability for `NodesList`. Structured data is encoded
  `RpcValue`; successful image downloads and binary `NodeBotImport`
  responses use raw bytes with `mime`; unchanged 304 has empty data. Native
  cookies never expose browser HttpOnly proof to JavaScript.
  Every frame repeats consistent metadata. Output begins at offset zero,
  each frame has exactly `min(49152, remaining)` bytes, and a zero-size
  reply is one empty frame. Replies are at most 128 MiB with a process-wide
  256 MiB retained-reply budget. Sequential sends await internal writer
  acknowledgements, **not client credits or client acknowledgements**.
  Budget saturation fails `limited`; it does not authorize replay. Retained
  byte budgets do not bound total allocations, storage or all replicas.
- Return domain statuses and structured refusals unchanged. Protocol/codec
  faults are transport errors. Never log values. No automatic replay of
  an invoke, `SendChat` or `Decide`; a lost answer, timeout or cancel is not
  proof of no effect. Existing safe read-mark and token-deduplicated
  chat-file retry policies retain their original total deadline.
- The web client never gives up its subscription
  ([ADR 0410](adr/0410-a-connection-that-always-comes-back.md), proposed).
  Connecting with authentication has 10 seconds, catching up 30 seconds for each
  attempt and a ping echo 10 seconds; then it connects again after 1 to 30
  seconds. After an ID-0 `invalid` or another error it starts over after 30
  seconds. Only `unauthorized` and `forbidden` end it. The engine answers
  `unavailable`, not `unauthorized`, when authentication took 10 seconds. An app
  in the background opens no connection.

## Typed actions, files, log and media

Chat-file uploads share six permits per account and twelve per process,
held through validation and commit; cancel/disconnect/timeout releases them.
`DeviceRevoke` on the calling device signs it out. Revocation ends links
that device issued and pre-upgrade links of the account with unknown issuers,
not links issued by another device.

| Request/message                     | Reply or effect                                                                                                                                                                                                                                                                                                                                                                                    |
| ----------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `RpcSubscribe {after,recent,rooms}` | Visible durable event replay, then `RpcSubscribed {through,ready}` and live events on the subscription ID. With `after=0,recent=true`, start from the visible recent snapshot including pending approvals; without `recent`, 0 starts at the beginning. Resume after the last applied cursor. `rooms: true` also brings `post` and `post_note` events of friend and group chats, and `RoomSignal`. |
| `RpcChanged {methods}`              | Live resource invalidation on the subscription ID; read-side method identifiers, no values. Refresh affected views. Reconnect resynchronizes all watched resources; invalidations are not durable events. No second always-on log.                                                                                                                                                                 |
| `RoomSignal {json}` | With `rooms: true`: typing and read marks, plus local owner-only bot progress. Forget unfinished signals on reconnect. |
| `SendChat`, `Decide`                | Existing typed chat send/approval decision, answered by `RpcOk` or `Error`; no automatic replay.                                                                                                                                                                                                                                                                                                   |
| `RpcMarkRead`                       | Existing typed chat/room mark; monotone and idempotent, future positions conflict.                                                                                                                                                                                                                                                                                                                 |
| `RpcUpload` / `RpcChunk`            | Existing credited chat-file upload; `RpcCredit`, then `RpcUploaded`. Device-scoped durable token deduplication remains.                                                                                                                                                                                                                                                                            |
| `RpcListFiles`, `RpcDownload`       | Existing visible attachment listing and bounded original-byte range download.                                                                                                                                                                                                                                                                                                                      |
| `RpcCancel`                         | Best-effort silent cancellation, not rollback.                                                                                                                                                                                                                                                                                                                                                     |
| ID-0 ping                           | Connection ping echo; not a method or subscription checkpoint.                                                                                                                                                                                                                                                                                                                                     |
| `RpcMediaOpen` on `/rpc/media`      | Authenticated opening with key and one of `screen` (node), `browser` (bot, node; 0 selects default), `screenshots` (chat). Existing bounded interactive media follows, with the same permissions/revocation checks; old `/api/...` media upgrades are retired.                                                                                                                                     |

### Organize and automatic filing

`AutoOrganizeGet`/`AutoOrganizeSet` read/write `{"enabled":bool}` for the
workspace's combined first-message naming/filing setting, default on.
These remain active-device methods, not node methods. Off does not gate
manual `ChatTreeChange` `{"op":"organize"}`.

`ChatTreeGet` can additionally return
`"auto_organize_undo_ids":[<UNDO_ID>,…]`: **all** unexpired automatic
filing records, newest first, omitted when empty. IDs are ordinary JSON
numbers, workspace-scoped, and do not promise the record is still undoable.
A conflicting newer record does not suppress older IDs. Invoke the existing
`ChatTreeChange` `{"op":"undo_organize","id":<UNDO_ID>}` for either manual
or automatic undo. Undo is once within one hour, atomic, and returns the
existing `conflict` status for expired, consumed or changed results. It
restores prior parents and recorded order rather than assuming the root.
Required current/previous folders must still exist and be visible; undo
does not compare a saved previous-ancestry snapshot or preexisting ancestor
titles. Filing-time snapshot checks are stricter.

Automatic filing retains independent records and does not replace the
latest manual undo or sort the list. It can create a folder and move related
eligible chats in the same title-helper request. No new RPC enum method,
event body, table or automatic-undo UI is added; migration `0217` adds undo
columns. Discovery may include records that conflict after a manual move,
pin, hide or archive. See proposed
[0412](adr/0412-persona-aware-organize-and-automatic-filing.md) for
eligibility, helper disclosure and upgrade limits.

### Chat-specific details

`ChatQuotes` takes up to 40 post IDs of one friend or group chat as `posts`
instead of `cursors`; posts that are not in the chat are left out.

Alternatively use `{"session_id":123,"replies":["<ANSWER_POST_ID>"]}` with
1–40 distinct bot answer IDs. The result is `{"replies":[{"id":"<ANSWER_POST_ID>",
"reply_to":"<QUESTION_POST_ID>","adjacent":true,"excerpt":"Which trail?"}]}` in
room order. Only visible `reply` and `offer` posts with a surviving question
are returned. Suppress the quote if adjacent (a batch is one message);
otherwise use one line. `excerpt` is the latest question, whitespace
collapsed, at most 80 Unicode scalars. Refresh after edits and deletions.

For an active shared room the bot owner's `RoomSignal.json` adds these kinds.
All carry `room`, `author` (owner account ID), `question` (post ID) and `bot`
(owner-local number). Group by these four fields.

- `kind:"part"`: `at` is the UTF-8 byte offset and `text` the next fragment.
  Empty text starts or keeps alive the answering indicator. Discard a gapped
  stream; wait for the post. Expire after 15 seconds without a part.
- `kind:"work"`: `call` counts from 1 within the answer, `tool` is a fixed
  category such as `/doc`, `/web`, `/images` or `/tool`, and `status` is
  `running`, `ok` or `error`. No arguments or output.
- `kind:"gone"`: discard progress. On success the stored `post` whose
  `answers` names the question replaces all progress instead, including on
  a silent response. Neither other participants nor private Ask get these
  three kinds.

Friend and group chats are among the chats of `ChatTreeGet`, `ChatArchived` and
`ChatSearch` only on a connection whose last `RpcSubscribe` had `rooms: true`,
and only once this engine reads them from the log. There they have `room` and
`bot_id` 0, and their messages `author` and `author_bot` (0 for the person).
`ChatTreeChange` moves, pins, hides and archives them like other chats; a
connection without `rooms` gets `invalid` for them, and so does a rename, which
`PeopleChange` has. An `RpcMarkRead` for the chat also marks the room, and the
other way round.

`PeopleGet` takes an optional body `{"log":true}`. Rooms in the log then come
with empty `messages`, `sent_at` and `quotes`, and with `session` (the chat),
`last_seq`, `reads` (account to post number), `named`, `can` and `behind` (what
every server there supports, and the accounts of people whose server is older) and
`pending` (own posts without a number). `PeopleChange` has these operations for
them:

| `op`                | Fields          | Effect                                                                                                                                                             |
| ------------------- | --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `rename`            | `room`, `title` | Names the room for everyone, 1 to 120 characters. `409` with `{"error":"old_server","people":[…]}` and no change while the server of those people cannot store it. |
| `typing`            | `room`          | Tells the others by `RoomSignal`; repeats within 2.5 seconds are dropped. Not stored, no `RpcChanged`. `forbidden` in a private chat with a friend's bot.          |
| `resend`, `discard` | `room`, `id`    | For one of `pending` whose `state` is `not_sent`: sends it to the people there now, or drops it.                                                                   |
| `fetch`             | `room`          | Asks again for images and files of the room that did not come from another server.                                                                                 |

`send` also takes `image_ids` and `file_ids` of uploads, together at most 6 as
in `SendChat`, and with them `text` can be empty. It answers `409` with
`{"error":"old_server","people":[…]}` while `can` has no `files`. The `post` of
an event then names them in order under `files`, beside `image_count` and
`file_count` of the event; one message to several bots has them at its first
event only. `ImageDownload`, `RpcListFiles` and `RpcDownload` read them by that
event, and answer `conflict` while they are on their way.

A post is changed by these operations, which also answer `old_server` while
`can` has no `edits`. New emoji or bot-authored reactions additionally need
`reactions` on every participant server and the ordering host. Of one message
to several bots `post` may be any entry.

| `op`     | Fields                        | Effect                                                                                          |
| -------- | ----------------------------- | ----------------------------------------------------------------------------------------------- |
| `edit`   | `room`, `post`, `text`        | Another text for the caller's own message. `forbidden` for any other, and for what a bot wrote. |
| `delete` | `room`, `post`                | Deletes the caller's message, or an answer of their bot, for everyone and for good.             |
| `react`  | `room`, `post`, `emoji`, `on` | Adds (`on: true`) or takes back one validated emoji grapheme, up to 64 UTF-8 bytes. Without peer `reactions`, only human 👍 👎 ❤️ 😂 😮 😢 🎉 🙏 reactions are permitted. |

One actor can edit/react to one room post at most 64 times (`limited`);
deleting it always works. Reactions allow eight active emoji per actor, 128
distinct emoji and 512 total active actor/emoji pairs per post. On a deleted
post all but deleting answer `conflict`. `PostReaction.by` stays `string[]`:
a person is their 32 lowercase hex owner ID, a bot is
`<32hex-owner>:<positive-decimal-bot-id>`, derived from the reaction post's
`author` and `author_bot`. No caller chooses another actor. Unsupported
advanced reactions are refused, never skipped in numbered room history.
[ADR 0415](adr/0415-room-reactions.md) details validation and peer admission.

Private Ask exchanges with a friend's bot also use this room reaction
protocol, not `ChatReact`. The actually answering bot may react there; the
human bot owner remains excluded from seeing or acting in the exchange.
User reaction changes enter the next direct Ask turn as context and do not
start a turn themselves.

Subscribers with `rooms: true` get them as events `post_edit` (with the new
text), `post_delete` and `post_react`, whose `post.of` is the post. A `post`
always comes as it is at that moment: with the latest text, `edited`,
`reactions`, and in `changed` the number of the last change in it, so apply
only changes with a greater `room_seq`. A deleted one has `deleted` and no
text, files or quote. In `pending`, `kind` is `message`, `edit` or `delete`,
and `of` names the post of the last two.

`RpcSubscribed.through` advances over invisible events without disclosing
them and must not skip unapplied visible events. `Ready` carries snapshot
capabilities and the device identity. Channel-only history stays excluded.
Notification receipts keep their existing suppression behavior; an
invalidation is not a new user notification.

### Explicit chat mentions

Proposed [ADR 0418](adr/0418-explicit-chat-mentions-and-form-references.md)
adds no RPC method, protobuf field or migration. How the app offers, writes
and shows them is in [0444](adr/0444-choose-chats-with-a-number-sign.md).

- **Stored text:** `#[42:선택한 제목]`, anywhere, without a left boundary.
  ID is canonical positive decimal `i64` (`[1-9][0-9]*`, at most
  `9223372036854775807`), then literal `:`, a nonblank label of 1–120 decoded
  Unicode scalar values with no controls, then `]`. Encode label `%`, `[`,
  `]`, `@`, `#` only as uppercase `%25`, `%5B`, `%5D`, `%40`, `%23`; decode
  once and reject all other escapes or unescaped reserved characters.
  The raw closing `]` terminates the token. `#42`, headings, issue references
  and bot `@#42` are not this syntax; `@` inside a valid token never routes.
  Engine-generated display text uses `#선택한 제목` from the selected label,
  decoding its escapes once without a title lookup; cut previews do not expose
  a partial valid token. Stored messages keep the original token. This display
  projection adds no message or RPC field.
- **Picker:** reuse `ChatTreeGet.chats` after `RpcSubscribe` with `rooms:true`
  (friend/group logs otherwise are absent). Exclude self, hidden, archived
  including archived ancestors, channel-only and connected-app chats; include
  eligible visible private groups and shared-room logs. Store the picked title
  snapshot with the escaping above. No title lookup by label or new search
  method; the engine rechecks authorization independently.
- **Disclosure:** only ordinary paired-user private one-to-one destinations
  expand selected IDs, with at most four distinct IDs per message/form and a
  6 KiB provenance block. Group/friend destinations keep raw selected labels
  only: no replacement-title lookup or content. Connected-app/channel-only
  destinations, automatic/model input and unavailable sources never expand.
  Renamed current safe titles appear only in the private model context.
- **Forms:** the same reference path handles submitted `state:"answered"`
  strings in `text`, `textarea`, `location`, and allowed `other`, inline and
  on late delivery. Unchanged defaults, card prose, option labels/IDs, file
  names/content, photo IDs/ranges and structured values are not selections.
  Neither `@` nor `#` dispatches another bot from an answer. Resolved titles
  and excerpts are not added to stored answer summaries; raw submitted text
  keeps its existing lifetime.

The agent's existing `/history` gains a separate
`{"op":"read","chat_id":42,"before_cursor":123}` shape, not a paired app call.
The cursor is optional and older-exclusive. Only explicit IDs from this
turn's genuine user text, accepted steering or eligible answered form are
authorized, with visibility rechecked for every page. See
[response and exclusions](documents.md#explicit-chat-references) and
[privacy](security.md#explicit-chat-mentions).

### Private chat reactions

`ChatReact` takes exactly
`{"session_id":i64,"cursor":i64,"emoji":string,"on":bool}` through the domain
`RpcInvoke` (`RPC_METHOD_CHAT_REACT = 200`) and returns status 200 with
`{"ok":true}`. It acts as the paired user on a visible user or bot message
in that account's own private one-bot chat, not a private multiple-bot group
or a private Ask exchange with a friend's bot; it cannot target another
session, a room, a rewound message or an archived chat. Hidden chats remain
hidden. Reply aliases canonicalize to the displayed part's start:
`ai_started`, a split marker or a legacy delta start, not the whole-turn root.
An ending cursor reported by `/history` maps to the last displayed part.
Split parts remain independently targetable; user, imported and image-upload
messages keep their own cursors. Aliases share active limits and removals.
The bot tool uses the same backend as the current bot, not a caller-supplied
identity. Existing add/missing remove is a no-op with no new event. Private
reactions share emoji and active-capacity bounds with rooms but have no
64-change lifetime limit.

A change appends `chat_react`, with the session's `bot_id`, initiating device
`actor_id`, `session_id` and JSON `text`:
`{"of":i64,"emoji":string,"on":bool,"by":"user"|"bot"}`.
`of` is the canonical target message-part cursor, not a room post ID. This event
starts no turn. Only that canonical target event in recent snapshots, history
and replay has optional
`chat_reactions: {changed:i64,reactions:PostReaction[]}`; private `by` values
are `user`/`bot`, not owner IDs. On protobuf `Event`, this is optional message
`ChatReactions {int64 changed = 1; repeated PostReaction reactions = 2;}`
at `Event` field 14. `ChatHistory` uses those same snake_case domain names.
Apply a delta only when its event cursor exceeds the target's
`chat_reactions.changed`, so replayed older changes cannot undo a newer
projection. Keep raw delta cursors for pagination/resume without rendering
them as messages or treating them as activity/notifications; changes to an
out-of-page target still apply when that target loads.

Engine and clients must update together; reload web tabs. Unknown protobuf
fields can end older app connections; this is not an old-client fallback.
This is a contract, not a verification claim. See proposed [ADR 0414](adr/0414-private-chat-reactions.md).

## Active account links

- `AccountsChange` with `op: "pair"` (this account) or `"invite"` (owner
  or admin) accepts optional `reusable` (default false), `expiry` (`"5m"`
  by default, `"1h"`, `"1d"`, `"7d"`, `"never"` or `"date"`). Only `"date"`
  requires and accepts `expires_at_ms`: Unix milliseconds for the chosen
  local date at 23:59, strictly in the future and at most 366 days ahead.
  Returns `{token,link}`, `link` as listed below. Only this reply contains the bearer token.
- `LinksList` (223, no arguments) returns `{links:[link,...]}` newest first.
  A link has `id` (independent opaque 32-digit lowercase hex), `kind`
  (`"device"` or `"invite"`), `issued_by` (account ID of whoever made it;
  own account for a sign-in link), `created_at_ms`, `expires_at_ms` (null for
  never), `reusable` and `use_count`. Own account's sign-in links only,
  including ordinary operator device links. Owners and admins also see all
  usable invitations. No setup links, nodes, history, hashes or addresses.
  Refresh on `RpcChanged` for `LinksList` and on reconnect. Hide at expiry.
- `AccountsChange` with `{op:"cancel_link",kind,id}` returns `{}`. Same
  authority as issue. Bad choices or unknown IDs get `400`, missing
  authority `403`, full directory or issuance limits `429`. App issuance
  stops at 100 active device links per account or 100 invitations across
  managers; at most five non-expiring sign-in links per account.
- Bootstrap `POST /api/pair` accepts `claim_id` for `kind:"device"` only.
  Generate 16 random bytes as 32 lowercase hex digits for each logical
  pairing. Keep the same ID through explicit retries and profile submission.
  Required to spend a reusable link, not to get a `422` profile challenge.
  A missing required ID or a repeated successful claim gets `401`, not
  another key. An invalid ID gets `400`. A lost reply can still mean success.

## Domain method inventory

Names below are the `RpcMethod` names used in Rust. Protobuf uses the
`RPC_METHOD_` prefix and SCREAMING_SNAKE_CASE; generated TypeScript uses
that uppercase name without the prefix. `Unspecified` is not callable.
Get/Change suffixes name methods, not HTTP verbs. Existing domain action
unions and response shapes remain validated by their domain implementation;
this inventory does not invent new operation variants or permissions.

| Domain                                   | Active enum methods                                                                                                                                                                                            |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Accounts, social, federation             | `AccountsGet`, `AccountsChange`, `SocialGet`, `SocialChange`, `FederationGet`, `FederationChange`                                                                                                              |
| Bots, people                             | `BotsList`, `BotCreate`, `BotImport`, `BotDelete`, `BotProfile`, `PeopleGet`, `PeopleChange`, `PeoplePending`                                                                                                  |
| Nodes                                    | `NodesList`, `NodeInvite`, `LinkedNodeGet`, `LinkedNodeInvite`, `NodeSetScopes`, `NodeSetName`, `NodeBotImport`, `NodeMcpCatalog`, `NodeUpdateStatus`, `NodeUpdateStart`                                                                              |
| Devices                                  | `DevicesList`, `DeviceRevoke`, `LinksList`                                                                                                                                                                     |
| Coding workers                           | `AcpList`, `AcpDetail`, `AcpBody`, `AcpLink`, `AcpAnswer`, `AcpDecide`, `AcpInstruct`, `AcpStop` |
| Chat history/context                     | `ChatHistory`, `ChatContext`, `ChatCompact`, `ChatContextSettings`, `ChatSearch`, `ChatQuotes`                                                                                                                 |
| Chat changes                             | `ChatReact`, `ChatRewind`, `ChatRewindUndo`, `ChatFork`, `HiddenChatsGet`, `HiddenChatsChange`, `ChatTreeGet`, `ChatTreeChange`                                                                                             |
| Images                                   | `ImageUpload`, `ImageDownload`                                                                                                                                                                                 |
| Archive and automatic filing             | `AutoOrganizeGet`, `AutoOrganizeSet`, `ChatArchived`                                                                                                                                                           |
| Bot waits and full replies               | `BotWaitsList`, `BotWaitReply`                                                                                                                                                                                 |
| Telemetry                                | `TelemetryGet`, `TelemetrySet`, `TelemetryReport`                                                                                                                                                              |
| Inbox                                    | `InboxGet`, `InboxChange`, `AlertPolicyGet`, `AlertPolicySet`                                                                                                                                                  |
| Notifications                            | `NotificationsGet`, `NotificationsSet`, `WebNotificationsGet`, `WebNotificationsSet`, `NotificationBinding`, `NotificationPreview`, `NotificationTest`, `SecurityNotificationsGet`, `SecurityNotificationsSet` |
| AI accounts/settings                     | `AiGet`, `AiAccountCreate`, `AiAccountRename`, `AiSettingsSet`, `AiAccountRemove`, `AiModels`, `AiLogin`                                                                                                       |
| AI helper/images                         | `AiHelperGet`, `AiHelperSet`, `AiImagesGet`, `AiImagesSet`                                                                                                                                                     |
| AI policy/learning                       | `AiApprovalsGet`, `AiApprovalsSet`, `AiLearningGet`, `AiLearningSet`, `AiDreamsGet`, `AiDreamsChange`, `AiPermissionsGet`, `AiPermissionsSet`, `AiAskingGet`, `AiAskingSet`                                    |
| Remembered answers                       | `AiAskingAnswersList`, `AiAskingAnswerDelete`                                                                                                                                                                  |
| Turns/jobs/usage                         | `TurnCancel`, `JobsList`, `JobGet`, `JobStop`, `UsageGet`                                                                                                                                                      |
| Schedules, skills, management, documents | `SchedulesGet`, `SchedulesChange`, `Skills`, `Manage`, `Documents`                                                                                                                                             |
| MCP and sign-in                          | `McpGet`, `McpChange`, `McpOauthGet`, `McpOauthChange`, `McpOauthNativeComplete`                                                                                                                               |
| Integrations, Vault                      | `IntegrationsGet`, `IntegrationsChange`, `VaultGet`, `VaultChange`, `VaultRequestsGet`, `VaultRequestsChange`                                                                                                  |
| Questions/channels/connected apps        | `QuestionsGet`, `QuestionAnswer`, `ChannelsGet`, `ChannelsChange`, `ConnectedApps`, `ConnectedAppConsent`                                                                                                      |

`BotWaitsList`, `BotWaitReply`, `UsageGet` and `JobsList` use a `RpcValue`
record mapping existing query names to strings, not a query string or URL.
Absent optional fields stay absent. `target` selects the job for
`BotWaitReply`/`JobGet`/`JobStop`, and the device/node or image cursor where
that method requires one. Wait/reply access remains bound to the exact
source chat, source/report visibility and UTF-8 page offsets. Reading a
reply does not rerun delegation. `context_compacted` stays a durable log
event, not a new call or a polling channel.

`NotificationTest` takes `{"web":bool}`, sends one test push to the calling
device and answers `{"result":…}` with status 200
([ADR 0393](adr/0393-send-a-real-test-notification.md), proposed; values in
[security.md](security.md#notifications)). It may take up to 25 seconds. An
engine without a method closes the connection over it, so a client first looks
for `"test":true` in the answer of `NotificationsGet`. That answer also has
`"tested"`, the result of this device's last test, for 10 minutes: a phone app
loses its connection, and with it the answer, when the user leaves it to see the
test. It is absent while the test is on its way
([ADR 0411](adr/0411-alerts-in-an-open-phone-app.md), proposed).

### Questions and saved answers

`QuestionsGet.requests[].expires_at_ms` is Unix milliseconds or explicitly
`null` for no deadline. Refresh on `ask_requested` and `ask_resolved`;
use `request_id`, not the chat or current turn, to submit `QuestionAnswer`.
The separate `cards` collection for room offers is unchanged.

#### Card pictures and photo answers

Proposed [ADR 0435](adr/0435-images-in-question-cards-and-photo-answers.md)
records owner-approved H option A and the drafted contract.

- **Prompt pictures.** `questions[].images` is an array of
  `{"image":0,"gallery":1}` references; `gallery` is optional and defaults
  to 0. Options of `single_select`, `multi_select` and `image_select` accept
  numeric `image` and optional numeric `gallery`. Both are zero-based
  integers: `image` indexes within one gallery, `gallery:0` means the newest
  eligible gallery, `1` the previous, and so on. Only visible chat galleries
  sent by the same bot in the same chat and turn qualify, never channel-only
  galleries. The engine supplies
  `image_cursor` on each reference or image-bearing option, not the caller.
  The legacy question-level `image_cursor` remains on `image_select` when
  all image-bearing options share one gallery, regardless of the question's
  header pictures. Several galleries can be referenced and the card is
  not capped at six references; each gallery still has at most six images,
  and the full prompt remains bounded by 256 KiB. Read each picture with
  `ImageDownload`, `target` its resolved cursor and `index` its image.
- **Discovery.** Prompts containing any `photo` question appear only in the
  additive `QuestionsGet.photo_requests` array, with the same request
  envelope and nullable deadline. Ordinary `requests` and room `cards`
  retain their existing meaning. Older clients need not parse an unknown
  question type; they do not gain photo-answer controls.
- **Submit.** Photo questions remain allowed in channel-only sessions;
  illustrative gallery references do not. A `photo` question takes
  `{"state":"answered","image_ids":["<32 lowercase hex upload ID>",…]}`.
  There must be 1–6 IDs per answered photo question, distinct across the
  whole card, and at most six photos across all its questions.
  `skipped` and `delegated` states retain their ordinary rules.
  Use `ImageUpload` at submission time: raw PNG/JPEG, at most 4 MiB each
  and 8 MiB total per card, fully decoded with the same 8000-pixel-side and
  40-million-pixel limits as message images. IDs are valid for ten minutes,
  one use and the uploading active device only.
- **Commit/refuse.** Malformed or duplicate IDs, more than six photos and
  invalid question or answer shapes return status 400 with
  `{"error":"invalid"}`. Upload consumption, answer storage, card resolution
  and association with the `ask_resolved` event are atomic. After valid
  shape, missing, expired, already consumed or foreign uploads, or more than
  8 MiB of combined bytes, return status 400 with
  `{"error":"invalid_upload"}`. Both refusals leave the card open with no
  partial consumption. An exact same-device retry of a
  successful photo submission returns success, even after the full answer
  has been cleaned up; a different device or payload conflicts. This is
  safe deduplication, not permission to replay other uncertain writes.
- **Normalize/deliver.** Stored and model-visible photo answers replace IDs
  with `{"state":"answered","image_start":0,"image_count":2}`. Starts
  index the flattened answer-photo list in prompt-question order, preserving
  each answer's submitted image order and using contiguous ranges. Both
  providers receive all those images, inline or in the existing late-answer
  continuation, only to the originally asking bot. Prompt gallery images
  are not returned to the model; answer photos do not enter live screenshot
  or focus-capture streams.
- **History.** The database event's `image_count` is the actual photo count.
  On the wire and in history, top-level `Event.image_count` stays **0** for
  `ask_resolved`; its existing JSON `text` gains `image_count:number` only
  when answer photos exist. No new protobuf tag is added. This keeps older
  clients from treating a resolution as a normal image message. Read the
  retained photos with `ImageDownload`, `target` the resolution event
  cursor and `index` 0 through count minus one, authorized by that
  resolution's visibility. A visible question resolution from a hidden
  session grants access to its answer photos, not the hidden session's
  galleries. Bytes and upload IDs never enter the event text.

Photo bytes stay with the chat, unlike transient full text/file answers;
the count does not promise secret or metadata filtering. Read the
[privacy limits](security.md#questions-to-the-user) before sending.

Active paired devices only, just like `AiAskingSet` with `forget: true`:

- `AiAskingAnswersList` takes `{bot_id, limit?, before?}` (numeric bot ID,
  1–32 saves, default 20). Returns `{answers, total, next}` newest first.
  Each entry has `{id, topic, question, answer, saved_at_ms, session_id}`:
  opaque string ID, card and question titles, JSON value in human-readable
  terms or a mask, Unix milliseconds and numeric chat ID or `null` for an
  older save, deleted chat or channel. Pass non-null `next` as `before`.
- `AiAskingAnswerDelete` takes `{bot_id, id}` and returns `{ok:true}` even
  when the save is already gone or replaced. Save, delete and forget-all
  invalidate `AiAskingAnswersList`; reload from the first page.

## Node daemon updates

`NodeUpdateStatus` (220) and `NodeUpdateStart` (221) require a positive node
`target`. They use ordinary authenticated `/rpc`; no new HTTP endpoint. Settings
shows them ([0434](adr/0434-nodes-on-the-devices-page-and-a-page-for-each.md)).
Only an active, provisioned account with directory role `owner` or `admin`
may use them, and only for an active node in its own workspace. A linked
desktop node additionally belongs to its linked calling device. An ordinary
member is denied even for a node in its own workspace; an administrator does
not gain access to another workspace's nodes.

Status takes **empty input**, no scope metadata. It returns 200 with all fields:

| Field | Meaning |
| --- | --- |
| `version`, `platform` | Node's current canonical product version and platform; empty before a capable link reports. |
| `daemon`, `can_update`, `busy` | Booleans. Busy includes node-local work, engine in-flight tasks/streams, starting/running background commands, and unfinished ACP sessions including approval/question waits. |
| `state` | `idle`, `busy`, `downloading`, `verifying`, `restarting`, `done`, or `failed`. |
| `target`, `error` | Strings, empty when absent; failure does not imply earlier external work was undone. |
| `online`, `supported` | Booleans: current connection and update-status support on that connection. Old nodes remain usable but cannot update through this RPC. |
| `latest_version`, `available` | Latest official stable version and whether this current daemon has a newer complete platform artifact. |
| `release_error` | Empty or `release_unavailable`. A cached stale version is informational only after a lookup failure. |
| `manual_command` | `cargo install --path node --locked --force --bin croffle`, run manually from a locally reviewed, matching official release checkout. |
| `verification` | `github_https_sha256_no_signature`: no release signature exists for standalone nodes. |

An offline node or old node with no update report returns `state:idle`,
`can_update:false`, `available:false`; an updating node that disconnects keeps
its pending state until reconnect or a five-minute result timeout. Timeout
reports `failed` with an **unknown** result, not a proven rollback. The engine
does not persist this tracker across its own restart; the node supervisor
reports its actual result on reconnect.

Start takes exactly `{version:string,force:boolean}`; both fields are required.
`version` must be canonical stable `X.Y.Z` (each component at most nine digits),
equal to the latest official release and strictly newer than the node.
No URL, tag, repository or asset name is accepted from the caller.
Accepted dispatch returns **202 with the same status shape**, initially
`downloading`; it does not mean the download or installation has finished.
Offline/unsupported/non-daemon nodes, unavailable platform assets, duplicate
starts, wrong/latest-or-older versions and busy-without-force requests are
refused. `force:true` is an explicit user confirmation that running work may
be interrupted; it never permits an old or unverified binary.

Poll status after dispatch and refresh it when `RpcChanged` includes
`NodeUpdateStatus`. Refresh after app reconnect too. **Never automatically
replay Start** after response loss or reconnect. `done` is reported only when
a reconnecting/status-reporting node has the requested version; rollback
reports `failed` with its still-running old version and error. New tasks and
screen opens are refused during the update. The node rechecks busy state
locally before accepting, so a stale app snapshot is not authority.

The engine looks up only
`https://api.github.com/repos/samsam-oo/croffle/releases/latest`, shared across
workspaces, with a 15-minute cache, conditional ETag revalidation, bounded
one-MiB responses, single-flight requests and at least one-minute failure
backoff (up to an hour for server retry/rate-limit hints). Status looks it up for
a connected node that reports its version, also one that cannot update itself,
which then gets `latest_version` but never `available`. Offline and older nodes
do not trigger a lookup. There is no force-refresh input. Availability
requires uploaded, nonempty, bounded `croffle-node-{version}-{platform}` and
`.sha256` companions at exact official GitHub release download URLs.
Platforms are `linux-x86_64`, `linux-aarch64`, `macos-x86_64`, and
`macos-aarch64`; no Windows daemon replacement is advertised. Workflow-only
artifacts, app installers, app signatures and `SHA256SUMS` do not make a
standalone node available. The node derives URLs locally and verifies its
download itself. GitHub HTTPS plus a separately downloaded checksum detects
corruption, **not compromise of the release publisher**; this is not signature
verification.

For the manual command, first finish/stop work and stop a foreground node;
then build from the chosen release checkout and rerun its original launch
command with the same flags and environment. For an existing managed daemon,
restart it with `croffle daemon restart` after replacement, retaining its saved
settings. Do not substitute `croffle daemon install`: it captures the current
environment/scopes anew. Desktop-app-managed nodes should update through their
app's release path instead. No command is executed silently by the engine.

## Coding workers

Use `RpcInvoke` with an object body, no target or `op`. IDs are numbers.
`RpcChanged` invalidates `AcpList` and `AcpDetail`; refetch after reconnect.
Ignore unfamiliar invalidation methods. `acp_update` is the chat cause of
a bot turn, not a progress feed. Call these methods only after `JobsList`
answered `"acp":true`: an engine without them closes the connection.

- `AcpList {chat_id?,offset?}` → `{sessions,more}`. Omit chat for all.
  Up to 50, decisions first, then active, newest IDs first. Summary:
  `id,title,agent,bot_id,node,node_name,state,needs_user,created_at_ms,elapsed_ms,can_instruct,queued,chat_id,chats`
  (the chat it began in and the IDs of all linked ones).
- `AcpDetail {id,before?,limit?}` → `{session,steps,more}`. Summary plus
  `folder,task,result,linked_chats:[{id,title}],pending` (nullable
  `{kind,id,text}`; render the whole request before deciding). The latest
  40 steps by default, 1–100, chronological; pass the first step ID as
  exclusive `before` for older steps. Step fields:
  `id,kind,summary,file,added,removed,size,lines,cut,reason,created_at_ms`;
  `lines` is the number of lines of uncut output, else `null`.
  A `bot_answer` includes its reason. Diff/output bodies are not in summaries.
  Without `before` the answer adds `changed:{files,added,removed}` over all
  steps and the 4 latest changed `files`, each
  `{file,added,removed,edits,steps}` with the step IDs for `AcpBody`.
- `AcpDetail {id,files:<offset>}` → `{files,more}`, 100 per page. It takes
  neither `before` nor `limit`.
- `AcpBody {id,step}` → `{text,size,cut}`; size in bytes, text at most
  24 KiB, `cut` for omitted content. Treat all text as untrusted plain text.
- `AcpLink {id,chat_id}`, `AcpInstruct {id,text}`, `AcpStop {id}`,
  `AcpAnswer {id,request_id,text}` and `AcpDecide {id,request_id,allow}`
  → `{ok:true}`. Use `pending.id`; stale answers conflict.
  `AcpAnswer {id,request_id,delegate:true}` leaves this one question to the
  bot. Instruct queues up to eight messages or continues a recently completed
  session.
- States: `starting`, `running`, `bot_question`, `question` (user answer),
  `approval` (start or permission), `stopping`, `done`, `failed`, `stopped`.
  Failure results are codes, not provider messages. Only the bot starts a
  session, via `/acp` (nodes guide); linking does not change its identity.

## Retained HTTP and independent protocols

These exceptions retain their existing ingress, origin, credential, body,
query, rate and timeout checks. Remaining HTTP does not mean public access
or permission to substitute an app key for another credential.

| Surface                                                                                                                                    | Why it remains                                                                                                                                             |
| ------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET`/`HEAD /healthz`                                                                                                                      | Readiness and native discovery.                                                                                                                            |
| `GET /api/app-versions` (ordinary GET/HEAD route)                                                                                          | Pre-auth native version discovery; not paired app compatibility.                                                                                           |
| `POST /api/pair`                                                                                                                           | Token/kind/account-bound onboarding, including standalone and linked nodes.                                                                                |
| `POST /api/people/exchange`, `POST /api/federation/exchange`                                                                               | Peer-engine protocols and credentials; no browser origin.                                                                                                  |
| `GET /api/federation/link` (WebSocket)                                                                                                     | Live link from a peer engine that proves its domain; no browser origin or app key.                                                                         |
| `POST /hooks/{id}`                                                                                                                         | External signed incoming webhooks.                                                                                                                         |
| `POST /mcp`                                                                                                                                | External OAuth-authorized MCP Streamable HTTP JSON-RPC; not app/device RPC.                                                                                |
| `GET`/`HEAD /.well-known/oauth-protected-resource`, `/.well-known/oauth-protected-resource/mcp`, `/.well-known/oauth-authorization-server` | Standards-based OAuth discovery.                                                                                                                           |
| `POST /oauth/register`, `GET /oauth/authorize`, `POST /oauth/token`                                                                        | Outside OAuth clients/system browser. Authorization GET retains its checked query and refuses HEAD.                                                        |
| `GET /api/mcp/oauth/callback`                                                                                                              | External provider callback with checked code/state query; refuses HEAD. The paired native completion POST is removed in favor of `McpOauthNativeComplete`. |
| `GET`/`HEAD /mcp/oauth/connected`, `/mcp/oauth/failed`                                                                                     | Fixed non-secret callback result documents.                                                                                                                |
| Checked `/`, `/chats/...`, `/settings/...`, `/assets/{name}`                                                                               | App documents, deep links and allowlisted startup-loaded assets. No generic SPA/file or paired data fallback.                                              |

The native loopback HTTP GET callback remains on the user's device for the
system browser. Native code forwards completion over RPC with the original
port/cookie/state/device bindings. Browser flows instead use upgrade-bound
HttpOnly proof and the external redirect; JavaScript cannot read or supply
that proof as RPC data. A same-origin `/rpc` upgrade sets or reuses a
host-only `SameSite=Lax` session cookie with `Path=/`; HTTPS adds `Secure`
and a `__Host-` name. A random cookie-name suffix avoids clobbering proofs
during simultaneous first upgrades. The callback retains this shared proof
for other sockets/flows; each flow still has one-time state and a
ten-minute expiry. Browser RPC replies contain neither the proof nor
Set-Cookie. Native alone receives per-flow `reply.cookie`. Absence of
`Origin`/`Sec-Fetch-Site` is not a privilege bypass.

The outbound `/node` link, AI CLI stdio, browser-service control, external
MCP/provider/platform protocols, push delivery, telemetry collectors and
outgoing webhooks retain their own protocols. Updating an app transport is
not a migration of those peers.

## Security, operation and verification boundary

Use only the authenticated workspace/device, admitted `ClientAddr` and
trusted handshake origin/host/context. Caller data cannot nominate an
account or forge forwarded headers. Vault methods still require HTTPS or
an admitted local client, not merely a successful `/rpc` origin check.
Plain LAN `ws://` is not encryption; use trusted networks or `wss://`.
Object visibility, grants, suspension/revocation, native local-node consent,
key storage, encrypted secret files and output masking remain unchanged.

Accepted [ADR 0387](adr/0387-live-mcp-logins-follow-permission.md) also applies:
a granted fresh exact-origin live Login does not itself ask; MCP tools on
Manual and effective Ask items still ask. No new command-grant control,
saved-item default change or weakened origin/grant/masking check is part of
this cutover.

Follow [the upgrade guide](../README.md#app-103-coordinated-upgrade).
No build, test, formatter or leak check was run for this documentation
update. Route/method/caller completeness, full wait/reply readers, security
negative cases, coordinated installed-app updates, real devices,
macOS/Windows, public/proxy deployment, providers and adverse network
conditions require the coordinator's checks and real-environment evidence.
Do not infer success from the inventory or from earlier phase 1 results.
