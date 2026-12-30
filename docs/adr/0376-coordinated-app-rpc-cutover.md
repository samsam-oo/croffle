# 0376 — Coordinated 1.0.3 app RPC cutover

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (cutover direction accepted; implementation details proposed)
- Owner direction, 2026-12-31: remove installed apps' REST routes too; migrate native and web callers with the engine, ship 1.0.3 together, and provide **no 1.0.2 compatibility or fallback**.
- Amends [0375](0375-typed-rpc-and-rest-retirement.md): its phase 1 implementation and route snapshot remain historical. This record replaces the deferred phase 2 rollout, not unrelated earlier decisions or external protocols.

## Context

Phase 1 moved read marks and chat files to `/rpc`, but retained the main
`/ws` log and paired HTTP handlers. Integration also adds bot-wait reply
readers, chosen-bot skills, archive discovery, security notifications and
auto-organize settings. Migrating only the central web request helper would
leave native Rust callers and media behind.

The owner explicitly rejected an old-app compatibility window on 2026-12-31.
The engine, served web client and installed 1.0.3 apps form one coordinated
switch. Keeping `/api/app-versions` does not imply that a 1.0.2 app can keep
using the paired API.

## Decision

The rollout direction above is owner-directed. The following wire and
implementation details remain proposed, separate from acceptance or proof
that the coordinated implementation passes its checks.

1. **One app control and log transport.** Keep `GET /rpc`, subprotocol
   `croffle.rpc.v1`, with authenticated binary canonical protobuf. Move the
   production log, `SendChat` and `Decide` onto it; remove `/ws` and paired
   app REST routes, including those used by native Rust. Dispatch in
   [`engine/src/rpc/domain.rs`](../../engine/src/rpc/domain.rs) selects
   existing HTTP-shaped domain handlers directly by enum, without a network
   request or HTTP route matching. It locally constructs axum `Request`/
   `Body` values, endpoint-specific metadata, reconstructed JSON or binary
   bodies and validated URI queries from admitted handshake context and
   checked method arguments. Callers cannot select dispatch paths/verbs or
   supply arbitrary headers. There are no JSON wire messages or REST retry paths. The
   [active inventory](../rpc.md) records the concrete methods and retained
   HTTP surfaces.
2. **Finite domain dispatch.** Add `RpcInvoke`/`RpcReply` selected by the
   closed `RpcMethod` enum, not caller-provided route names. Domain arguments
   and results use structured protobuf `RpcValue`, not a distinct protobuf
   request/reply message for each domain method; existing domain handlers
   validate their method-specific shapes. JSON reconstruction is the local
   adapter boundary, not the wire format. Preserve exact signed/unsigned
   64-bit integers, object order, validation, domain
   statuses, structured refusals, visibility and permissions. Existing typed
   read marks and credited chat-file methods remain distinct.
3. **Keep resource and failure boundaries.** The frame bound remains
   65,536 bytes; call IDs increase strictly and initial deadlines are
   1–180,000 ms. Domain arguments are at most 64 MiB encoded and replies
   128 MiB, additionally subject to existing method-specific limits.
   Transfers use at most 49,152 bytes per chunk with credited input,
   sequential output, bounded writers and cancellation/disconnect cleanup.
   Do not automatically retry an invoke, send or decision after dispatch.
   Timeout, Stop and cancellation cannot prove rollback. Existing safe
   read-mark/file retry policies do not authorize replay of other writes.
4. **One visible log, plus invalidation.** `RpcSubscribe.recent` with
   `after = 0` selects the visible recent snapshot, including pending
   approvals; ordinary `after = 0` without `recent` still means replay from
   the beginning. `RpcSubscribed` carries the snapshot `Ready` and `through`
   checkpoint. Live `RpcChanged` carries read-side method identifiers only,
   on the subscription ID, not secret values. Refresh the affected views;
   reconnect also resynchronizes resource views because invalidations are
   not durable history. Preserve event order, hidden-event filtering,
   applied-cursor checkpoints, notification receipts and stale-socket guards.
5. **Separate bounded media.** `GET /rpc/media`, subprotocol
   `croffle.media.v1`, starts with a typed `RpcMediaOpen` selecting a node
   screen, a default/node bot browser, or chat screenshots. It replaces the
   old `/api/...` media upgrade routes, then uses the existing bounded
   interactive stream protocol. It is not a second app event log. Preserve
   device, scope, bot, view/control and revocation checks.
6. **Preserve transport-specific security.** Dispatch with the authenticated
   acting device/workspace, ingress-admitted address and trusted handshake
   context, never caller-supplied forwarded headers. Vault still requires
   HTTPS or an admitted local client. Same-origin browser MCP OAuth sets
   or reuses a random host-only HttpOnly `SameSite=Lax` session proof on
   upgrade, `Path=/`, with `Secure` and a `__Host-` name on HTTPS. Random
   cookie-name suffixes avoid simultaneous first-upgrade clobbering. The
   callback retains the shared proof for other sockets/flows; one-time
   state and ten-minute flow expiry remain. Keep proof and Set-Cookie out
   of browser RPC replies/JavaScript. Native start/approval/completion
   retains its per-flow cookie, loopback port, state and starting-device
   binding, with `reply.cookie` native-only. Missing
   `Origin`/`Sec-Fetch-Site` is not a privilege bypass. No broadened native
   navigation/IPC, key storage, node-start consent or permissions.
7. **Keep the earlier protocol exceptions.** Pairing `POST /api/pair`,
   pre-auth version discovery `GET /api/app-versions`, health, peer-engine
   exchanges, outside OAuth/MCP/webhooks, checked app documents/assets and
   outbound `/node` remain their existing protocols. External provider and
   service protocols are not first-party app REST to tunnel through `/rpc`.
8. **Apply the independent live-MCP permission amendment.** Accepted
   [0387](0387-live-mcp-logins-follow-permission.md) supersedes only 0380's
   unconditional live-Login prompt. With a granted connection and fresh,
   unambiguous exact-origin HTTPS match, live 1Password/Dashlane use does not
   itself ask. MCP tools on Manual or an effective Ask item still asks;
   explicit ask-each-time choices, if present, remain authoritative. Saved
   defaults, freshness, grant/revocation, masking and all other checks stay.
   No new command-consent UI is authorized.

## Alternatives considered

- Keep paired REST for installed 1.0.2 apps: explicitly rejected by the owner.
- Rename HTTP calls or forward arbitrary paths over a WebSocket: does not
  establish a finite RPC contract or preserve trusted ingress boundaries.
- Put interactive media in the app log: not the chosen implementation;
  existing bounded media streams retain their separate lifecycle.
- Remove all HTTP: breaks bootstrap and outside/peer protocols. The narrow
  exceptions above remain, without preserving paired app routes.
- Retry arbitrary writes on reconnect: response loss does not establish
  whether a write committed.

## Consequences

Update the engine and served web assets together with installed **macOS,
Windows, iOS and Android 1.0.3 apps**, including rebuilt native Rust callers.
Reload existing web tabs. A 1.0.2 app has no paired REST or `/ws` fallback;
updating only the engine or page is not the supported rollout. Version
numbers here describe the owner's coordinated target, not a published
release, a security-support promise or proof of a minimum-version check.
Standalone node `/node` and pairing protocols remain separate; any other
feature's required node/browser upgrades still apply.

Implementation ownership spans schema/codecs, direct domain dispatch,
transport/log/push, media, OAuth, native, web adapters and real transport test
helpers. See [quality](../quality.md#app-rpc-coordinated-103-cutover) for
required verification. **No checks were run for this documentation update.**
Integrated builds/tests, route absence, complete native/web workflows,
real devices, macOS/Windows behavior, proxies/public networks, provider
OAuth/MCP and reconnect/slow-network behavior remain unverified by this
record. Source inventory and written contracts are not passing evidence.

## Open questions

Owner acceptance of the remaining wire/limit defaults, future incompatible
protocol negotiation, event/receipt retention and upload-receipt growth.
There is no open 1.0.2 compatibility decision: the owner rejected it. The
retained bootstrap/peer protocols are not migrated by this switch. No new
visual design is approved. See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
