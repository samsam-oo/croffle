# 0016 — M2 core: pairing, shared event log, chat, and approvals

- Status: proposed
- Date: 2026-12-19
- Deciders: project owner
- Note: on 2026-12-19 the project owner directed the shared conversation
  model (item 2), approval by any active device (item 6), and the
  risk-classified approval policy (item 6). The remaining items are
  implementation defaults drafted for M2; the ADR is not accepted.
- Note: on 2026-12-19 the project owner approved item 8's credential
  storage (sealed PostgreSQL rows, a key supplied from outside the disk,
  and credential files only in a RAM-backed directory during a run) and
  directed that the Codex and Claude Code CLIs are installed only through
  the opt-in Dockerfile build arguments `INSTALL_CODEX_CLI` and
  `INSTALL_CLAUDE_CLI`, for a private operator build; croffle does not
  redistribute images that contain them. Item 8 describes both.
- Note (2026-12-20): the request shape `{"token": "..."}` in item 1 is
  replaced by the proposed
  [0020](0020-pairing-request-expected-kind.md): the client names the
  expected kind, and a token of the other kind is refused without being
  spent. The rest of item 1 stands; the text below is unchanged.
- Note: item 7 describes M2. Since M3
  ([0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)),
  authorized actions go to a paired node instead of ending as "no node
  available".
- Note (2026-12-20): superseded by the proposed
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md), after the
  owner rejected the M2 AI design on 2026-12-20: item 8 entirely
  (sealed credentials, `CROFFLE_ACCOUNT_KEY`, the RAM-backed run
  directory, the opt-in CLI build, the egress override, and one
  engine-wide `CROFFLE_AI` adapter), `croffle-engine import` in item 3,
  "token deltas are not stored" in item 4, and the `Delta` frames in
  item 5. The owner's 2026-12-19 approval of sealed storage and the
  opt-in build is withdrawn by that direction. The text below is
  unchanged.
- Note (2026-12-22): `POST /api/bots` in item 5 also takes an optional
  `ai`, the new bot's account and model, by the proposed
  [0092](0092-default-model-in-settings-and-for-a-new-bot.md).
- Note: item 3 describes M2. Since M4
  ([0018](0018-m4-app-client-shell-and-device-credentials.md)), any active
  device can also list and revoke devices in the app; the operator CLI
  keeps both commands.
- Note (2026-12-20): the proposed
  [0037](0037-send-during-a-reply-and-paged-history.md) item 7 amends
  item 5 for a socket that authenticates with cursor 0: it receives the
  newest 100 events (plus running turns' starts and pending approvals
  older than those) instead of the whole log; older events come from
  `POST /api/chat/history`. The text below is unchanged.
- Note (2026-12-20): the proposed
  [0042](0042-device-list-details.md) amends items 2 and 3: a revoked
  device or node is deleted from `croffle.devices`, `actor_id` and the
  other columns that record a device name a number in the number-only
  `croffle.actors` table, which outlives the device, and
  `croffle-engine devices` lists active devices and nodes only. The
  text below is unchanged.
- Note (2026-12-20): the proposed
  [0046](0046-automatic-approval-by-default.md) amends item 6: it
  describes `CROFFLE_APPROVAL_MODE=manual`; in the default `auto` mode
  an action is parsed and checked but not classified, and runs like an
  allowed one, without a pending approval. The text below is unchanged.
- Amended in part by: [0047](0047-chat-explorer-and-group-chats.md)
  (proposed), only where item 2 has one session per bot: a bot has any
  number of chats, one of them its primary chat listed by
  `GET /api/bots`, and a group chat is one session shared by several
  bots. The roster and the event log stay one per engine, shared by
  every active device. The text below is unchanged.
- Superseded in part by [0163](0163-local-accounts-and-friends.md)
  (proposed): the roster, event stream and device authority of item 2
  are shared within one local account, not across the installation.

## Context

M1 ([0014](0014-m1-workspace-and-tooling.md)) left the engine with only a
health check. The first demo target is "chat with a bot in the app and run
a command on the VM" (proposed, [CONTEXT](../../CONTEXT.md#undecided-and-proposed)).
M2 builds the engine half: pairing and device keys
([0007](0007-pairing-and-authentication.md)), the append-only event log
with resumable cursors ([0003](0003-transport-and-wire-format.md),
[0004](0004-database.md)), chat through an LLM CLI
([0002](0002-engine-runtime.md)), and approval of risky actions. Nodes and
command execution are M3; in M2 no command runs anywhere.

## Decision

Defaults for M2 until the owner accepts or replaces them.

1. **Pairing.** The operator runs `croffle-engine pair <device|node>
   <base-url>`, which prints a one-time link `<origin>/#pair=<token>` on
   stdout only; plain `http` base URLs are accepted only for `localhost`
   and local-network IP literals. The token is 32 random bytes as 64
   lowercase hex characters, single-use, valid for 5 minutes, bound to its
   kind, and stored only as a SHA-256 hash. The fragment is never sent to
   the server; the client posts `{"token": "..."}` to `POST /api/pair` and
   receives `{"id", "key", "kind"}`. Every redemption attempt counts
   against fixed 60-second windows stored in PostgreSQL: at most 10 per
   source (an IPv4 address or an IPv6 /64) and 100 in total. Device keys
   are also 32 random bytes in hex, returned once, stored only as SHA-256
   hashes, and checked against the database on every request and before
   every socket action, so a revoked key fails at once. A paired node has
   no scopes and no capabilities until M3.
2. **One shared conversation per engine.** There is exactly one bot and
   session roster and one append-only event stream per engine. A default
   bot with a session is created once, under a transaction lock. Every
   active (paired, not revoked) device sees the same bots, sessions, and
   events. There are no per-device chat scopes. Each stored event carries
   `actor_id`, the device that caused it; the engine sets it from the
   authenticated device, and clients cannot choose it.
3. **Device management stays with the operator.** `croffle-engine devices`
   lists devices without secrets and `croffle-engine revoke <id>` revokes
   one; `croffle-engine import <codex|claude>` stores AI credentials from
   stdin. Operator commands use `DATABASE_URL` directly and never take
   secrets as arguments. Device keys and revocation are not exposed to
   other devices; in-app device management
   ([0007](0007-pairing-and-authentication.md)) is not part of M2.
4. **Event log.** Table `croffle.events` is append-only; a trigger refuses
   updates and deletes. Appends take a transaction-scoped advisory lock
   before allocating the cursor, so cursors commit in order across engine
   instances. Each event is validated against the wire schema before it is
   stored. Event kinds are extensible strings: `bot`, `session`, `user`,
   `assistant`, `approval_requested`, `approval_approved`,
   `approval_denied`, `error`, `result`. Token deltas are streamed to the
   sending socket and are not stored; the final assistant text is. Readers
   page by cursor (at most 100 events per page). Live delivery uses an
   in-process wake signal that carries no data, plus a database poll for
   events written by other instances.
5. **Client protocol.** `GET /ws` upgrades to a WebSocket with subprotocol
   `croffle.v1` and binary protobuf `Envelope` frames of at most 64 KiB; it
   takes no query string. A browser `Origin` must match the `Host` header;
   a missing `Origin` (non-browser client) is allowed. The first frame,
   within 10 seconds, must be `Authenticate` with the device key and the
   last seen cursor; keys never appear in URLs. The device is checked
   against the database before replay, before every delivery, and before
   every action; a revoked device gets `Error` and the socket closes.
   After authentication the engine replays events after the cursor, sends
   `Ready` with the device ID and cursor, then streams new events (wake
   signal plus a 2-second database poll). Clients send `SendChat`
   (answered with `Delta` frames, then the stored events; one reply at a
   time per connection, later ones wait), `Decide` for approvals, and
   `Ping`. Failures return `Error` with a fixed code only: `invalid`,
   `unauthorized`, `forbidden`, `limited`, `conflict`, or `unavailable`;
   malformed, non-canonical, text, or oversized frames close the socket.
   HTTP `GET`/`POST /api/bots` lists and creates bots with
   `Authorization: Bearer <key>` for devices only.
   There are no CORS headers, a browser `Origin` must equal the request
   origin on `POST /api/*` and `/ws`, and JSON bodies are
   `application/json`, at most 1 KiB, with unknown fields rejected.
6. **Risk-classified actions and approvals.** Chat text that starts with
   `/run <command>`, `/write <path>` followed by a newline and contents, or
   `/read <path>`, optionally with `@<node-id>` after the verb, is a node
   action; everything else, including malformed commands, is chat for the
   AI. One engine module (`risk`) classifies an action without side
   effects. There is no blanket approval for shell commands or writes:
   ordinary commands (for example `pwd`, `ls`, `echo`, `printf`, `cat`,
   pipelines and lists, running a project program), project-relative
   writes, and reads of non-credential files run without approval.
   Approval is required for deletion, reading or writing credentials and
   keys, writes outside the project, external transfers, privilege
   elevation, and dynamic or opaque execution (`eval`, command
   substitution, `sh -c`, inline interpreter code), in POSIX and Windows
   forms, and for any text the classifier is unsure of. Each segment of a
   pipeline or list is classified separately. A risky action becomes a
   pending approval and an `approval_requested` event. Any active device
   may approve or deny it; the first decision wins and later ones get
   `conflict`. The deciding device is recorded in the approval and its
   event. Device authorization is checked again before an action is
   dispatched; denied or raced actions are never dispatched.
7. **No local execution in M2.** The engine never runs action text or a
   shell itself. Until M3 routes actions to a node, an authorized action
   ends with a `result` event that states that no node is available.
8. **AI adapters.** `CROFFLE_AI` selects `echo` (default, used by tests),
   `codex`, or `claude`. Codex runs as `codex exec` with its shell tools
   disabled, a read-only sandbox, and the prompt on stdin; Claude Code runs
   with `--print` and tools disabled. One run at a time, without a shell
   or the operator environment, with at most 64 KiB in, 16 KiB out, and
   180 seconds. The CLIs are not in the default engine image. An operator
   adds them to a private local build with the build arguments
   `INSTALL_CODEX_CLI=1` and `INSTALL_CLAUDE_CLI=1` (each `0` or `1`,
   default `0`; owner-approved). The build downloads version-pinned
   releases from the vendors' official release locations and checks them:
   Codex by a SHA-256 digest pinned per architecture, Claude Code by its
   signed release manifest and the SHA-256 listed there. Such an image is
   for the operator's own use and is never pushed, published, or shared;
   the default build downloads no CLI. Reaching the AI providers at run
   time needs the separate Compose file `deploy/compose.egress.yaml`,
   which gives the engine outbound network access.
   `croffle-engine import <codex|claude>` reads up to 64 KiB from stdin and
   stores it in `croffle.accounts`, sealed with AES-256-GCM under
   `CROFFLE_ACCOUNT_KEY` (64 hex characters, from the environment) with a
   random nonce and the provider as associated data. Credentials are
   decrypted only for a run and reach a file only inside a RAM-backed
   directory (`CROFFLE_AI_RUNTIME_DIR`, default `/dev/shm`), with a
   separate empty working directory; the directory is removed afterwards.
   Tests use fake executables only.
9. **No content in errors or logs.** Errors carry a code only. Logs never
   contain keys, tokens, credentials, chat text, or action text.

## Alternatives considered

- One conversation per device: the earlier M2 plan; replaced by the owner
  with one shared conversation per engine.
- Approval only by the device that requested the action: replaced by the
  owner; any active device may decide.
- Approval for every shell command or write: rejected by the owner as too
  broad; only classified risks need approval.
- Running actions in the engine container until nodes exist: rejected; the
  engine has no local shell.
- Device key in the WebSocket URL or query string: rejected; URLs end up in
  logs and history.
- Storing every token delta: rejected by [0003](0003-transport-and-wire-format.md).

## Consequences

- Any paired, active device can read the whole conversation and approve
  any action. A stolen device key exposes everything until the operator
  revokes it, and on a plain-HTTP LAN keys travel in clear
  ([0015](0015-local-network-transport-and-ingress.md)).
- Revocation needs shell access to the engine host until in-app device
  management exists.
- Risk classification is a heuristic on the command line, not a sandbox.
  An allowed command can still run arbitrary code, for example a project
  script someone changed; granting a node shell scope is a deliberate trust
  grant. See [security.md](../security.md#m2-risky-actions).
- Unlike the original [0002](0002-engine-runtime.md) (since refined by the
  owner), the CLIs are not part of the default engine image and their
  credentials live sealed in PostgreSQL, not on volumes. The default
  Compose stack cannot reach AI providers; `echo` is the only adapter that
  works without an opt-in build and the egress Compose file. Claude Code
  is proprietary and Codex is Apache-2.0 with bundled third-party
  components; an image with either stays private to the operator.
- Subscription CLI logins keep their terms-of-service risk (open in
  [CONTEXT](../../CONTEXT.md#undecided-and-proposed)).
- Not part of M2: nodes, node scopes and routing, screen viewing, the web
  client for pairing and chat, channels, push, telemetry, and multi-account
  fallback.

## Open questions

- In-app device listing and revocation, and whether devices other than the
  operator may revoke.
- Node scopes, approval of nodes, and action routing (`/run@<node-id>` and
  equivalents) in M3.
- Event retention and key rotation for `CROFFLE_ACCOUNT_KEY`.
- How complete the risk classification must be before shell scope is
  offered to untrusted content such as web pages or channel messages.
