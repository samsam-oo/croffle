# 0019 — M5 services: channel ingress, optional OLLO push, and telemetry

- Status: proposed
- Amended in part by [0421](0421-channel-reload.md) (proposed):
  applying saved room and sponsor changes while running.
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the project owner directed the channel transport
  and command policy (items 2 to 5): no inbound webhooks and no history
  polling; Slack Socket Mode, the Discord Gateway, and Telegram long
  polling with bounded reconnects and deadlines; plain replies and
  reactions to the linked room allowed by default, approval only for
  risky text; unknown targets fail closed; incoming channel text never
  causes an action, a message, or an AI instruction.
- Note: on 2026-12-20 the project owner approved as defaults the optional
  OLLO login (item 6: a one-time code exchanged with an explicitly
  configured HTTPS origin, a memory-only session, a generic approval push
  without content, no hosted default and no production call) and
  telemetry (item 7: on by default but nothing sent before the first
  explicit answer, one engine-wide choice for usage and crash counts,
  instant opt-out, a fixed version and the categories `app_open` and
  `app_crash` only, no stack, message, ID, or durable queue, and nothing
  sent without a configured endpoint).
- Note: on 2026-12-20 the project owner confirmed one linked room per
  platform, with a risky approval bound to that room when it is requested
  and verified again at dispatch, even after a restart or a room change
  (item 4).
- These directions do not accept this ADR as a whole; the remaining
  details are implementation defaults drafted for M5.
- Note (2026-12-20): since M6
  ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md),
  proposed) the engine has outbound network access in the default
  Compose stack (owner-directed) and `deploy/compose.egress.yaml` no
  longer exists (item 1); the telemetry preference (item 7) and plain
  channel options such as the sponsor device and linked rooms (item 5)
  are keys in one `croffle.settings` table (owner-directed), with
  tokens still only in the environment. The text below is unchanged.
- Note (2026-12-20): the owner directed that `/say` and `/react` are
  commands for the AI agent, not typed by the user. The proposed
  [0023](0023-agent-channel-tools.md) supersedes item 4's device-sent
  commands and item 8's "channel commands use the existing WebSocket",
  and, for the agent's pull-only `/recent`, item 3's "never sent to the
  AI"; channel text still never acts, is never forwarded on its own,
  and never authorizes anything. Room binding and risk approval stay.
  This realizes [0009](0009-channels-and-push.md)'s "exposed to bots as
  command-style adapters". The text below is unchanged.
- Amended in part by: [0046](0046-automatic-approval-by-default.md)
  (proposed), only where item 4 asks for approval for risky text and
  item 6 pushes for each approval request: both hold with
  `CROFFLE_APPROVAL_MODE=manual`; in the default `auto` mode risky text
  is sent like other text (the room checks stay), and no approval
  request, so no push, is made. The rest of this ADR stands.
- Superseded in part by:
  [0076](0076-channel-connections-owned-by-one-bot.md) (proposed), only
  for the channel connections it adds: they may have several rooms,
  answer allowed people, keep their tokens in sealed files, and include
  generic incoming webhooks (items 2, 3, and 5). The rooms set through
  the environment here are unchanged.
- Superseded in part by:
  [0087](0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)
  (proposed, owner-directed), only where item 3 has the app show channel
  events: they are still stored, but no longer sent to the app.
- Superseded in part by:
  [0107](0107-phone-notifications-without-an-account.md) (proposed,
  owner-directed): the OLLO login and push of item 6, their routes in item
  8, and their mock in item 9 are removed, with `CROFFLE_OLLO_URL`. The
  text below is unchanged.

## Context

[0009](0009-channels-and-push.md) decided Slack, Discord, and Telegram
channels with minimal libraries, receiving first, plus a closed
OLLO-hosted push server behind the optional OLLO login of
[0007](0007-pairing-and-authentication.md).
[0011](0011-telemetry-and-crash-reports.md) decided telemetry and crash
reports on by default with an explicit first-start question. M1 to M4
([0016](0016-m2-core-pairing-events-chat-approvals.md),
[0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md),
[0018](0018-m4-app-client-shell-and-device-credentials.md)) built one
bot roster and event log per engine, in which every paired device sees
each bot's conversation, plus risk-classified approvals, nodes, and the
app, with no outbound network use by default.

Channel messages come from outside the paired devices and are untrusted.
The OLLO push service and a telemetry collector do not exist in this
repository, and no real provider, OLLO, or collector endpoint may be
called or named here.

## Decision

Defaults for M5 until the owner accepts or replaces them.

1. **Unset by default, one outbound client.** Every channel token, the
   OLLO origin, and the report endpoint are unset by default, so no
   integration opens a connection or needs a CA store until its
   environment variables are set. (The telemetry preference itself
   starts on; see item 7.) When one is configured, the engine uses one
   shared HTTP client (reqwest 0.13 with rustls on
   the AWS-LC provider and the Mozilla roots bundled at build time): no
   proxies, no redirects, no automatic retries, connect and request
   timeouts, and responses capped at 1 MiB. WebSocket sessions accept
   only `wss` (plain `ws` only to loopback in tests), with messages and
   frames capped at 1 MiB and a 10 s connect timeout. Invalid
   configuration stops startup. Provider tokens come only from the
   environment; URLs, tokens, response bodies, provider errors, and
   message text are never logged. Network access in Compose needs the
   existing `deploy/compose.egress.yaml`.
2. **Channel ingress without webhooks.** Each platform links exactly one
   room: Slack through Socket Mode (`apps.connections.open` with an
   app-level token, then events over a WebSocket, an envelope carrying a
   stored message acknowledged only after the commit), Discord through the
   Gateway (identify, heartbeat with acknowledgement checks, resume after
   a reconnect, state kept in memory), and Telegram through long polling
   of `getUpdates` with a stored offset. There is no inbound webhook, no
   public listener, and no history polling. Messages from other rooms,
   from bots, and from the bot itself are dropped. Each session has
   deadlines, including for a stalled peer, and every reconnect backs off
   within fixed bounds. Session URLs a provider returns are checked
   against that provider's hosts before any credential is sent. Only one
   engine instance may run the channel consumers.
3. **Channel events are data.** An accepted message is appended to the
   shared default bot session as an event of its own kind `channel`
   with the platform, the provider's message ID, and the plain text,
   attributed to the sponsoring device `CROFFLE_CHANNEL_DEVICE`, an
   active paired device that every enabled channel requires and that is
   checked again on every receipt. Storing the event, deduplicating by
   platform, room, and message ID, and advancing the stored cursor
   happen in one transaction. A channel event is never sent to the AI,
   never parsed as a command or an approval, and never executes
   anything; the app shows it as untrusted external text, apart from
   device chat.
4. **Explicit outbound commands.** Only an active paired device in the
   app sends to a channel, with `/say <platform> <text>` (1 to 2000
   characters) or `/react <platform> <message-id> <emoji>` (a message ID
   received from that platform's linked room) over the authenticated
   WebSocket; `<platform>` is `slack`, `discord`, or `telegram`. The
   engine routes them only to the platform's linked room. A malformed
   command or unknown platform is rejected as `invalid` and an
   unconfigured platform as `unavailable`; nothing is stored, sent, or
   forwarded to the AI, and channel commands never reach a node. The
   central risk classifier allows every reply and reaction that does not
   look sensitive, and asks for approval only for risky text, message
   IDs, or emoji (owner-directed): control characters, credential words,
   key markers, URLs with credentials, secret-named variables, credential
   file paths, runs of 64 or more hex digits (the shape of croffle's own
   keys and tokens), and long mixed-case token-like strings. A risky
   command stores the platform's linked room with its approval when the
   approval is requested; at dispatch the engine checks the decision, the
   issuing device, the sponsoring device, and that the linked room still
   equals the stored one, otherwise it sends nothing and records
   `conflict`, so reconfiguring the room or restarting the engine cannot
   redirect a pending approval (owner-confirmed). The outcome is a
   `result` event (`sent` or `reacted`) or an `error` event with a fault
   code; no AI reply follows.
5. **Channel configuration.** `CROFFLE_SLACK_TOKEN` (bot token),
   `CROFFLE_SLACK_APP_TOKEN` (Socket Mode app token), and
   `CROFFLE_SLACK_ROOM`; `CROFFLE_DISCORD_TOKEN` and
   `CROFFLE_DISCORD_ROOM`; `CROFFLE_TELEGRAM_TOKEN` and
   `CROFFLE_TELEGRAM_ROOM`, plus `CROFFLE_CHANNEL_DEVICE` when any
   platform is enabled. All absent or empty disables a platform; a
   partial or malformed set stops startup. Tokens are not stored in the
   database.
6. **Proposed OLLO interface, not a real service.** `CROFFLE_OLLO_URL`
   names an HTTPS origin explicitly; there is no default and no real
   host in this repository. A device posts an operator-entered one-time
   code to `POST /api/hosted/login`; the engine exchanges it at
   `POST <origin>/v1/engine/login` for a session token kept only in
   memory and bound to that device. While logged in, each new
   `approval_requested` event that is still pending makes one
   `POST <origin>/v1/engine/push` with the body
   `{"kind":"approval_requested"}` and the bearer token, nothing else.
   No backfill and no retries. Logout drops the session at once and
   then tells the service once. Restarting the engine, revoking the
   device, or a `401`/`403` from the service ends the session. The
   request and response shapes are a proposal for a service that does
   not exist yet.
7. **Telemetry.** One engine-wide preference, on by default and not
   yet asked. The app asks on first paired use, with the switch on, and
   offers the same switch later in settings; any active device can
   change it. Until the first answer nothing is sent. Only the app
   reports, through `POST /api/telemetry/report` with `app_open` or
   `app_crash`; the engine sends `{"kind","version"}` (its version) to
   `CROFFLE_REPORT_URL` once, with no device or user identifier, client
   address, content, error message, or stack, and no queue or retry.
   The preference is read again for every report, so an opt-out takes
   effect immediately, also for stale tabs and devices. Without
   `CROFFLE_REPORT_URL` nothing is ever sent.
8. **Routes.** The only new routes are `GET /api/telemetry`,
   `POST /api/telemetry`, `POST /api/telemetry/report`, `GET
   /api/hosted`, `POST /api/hosted/login`, and `POST /api/hosted/logout`,
   behind the existing device authentication, `Origin`, and strict JSON
   rules. Channel commands use the existing WebSocket.
9. **Tests offline.** Every test runs on loopback with mock providers,
   mock WebSocket servers, a mock OLLO service, and a mock collector; no
   test reaches a real provider or uses a real token.

## Alternatives considered

- Webhooks for Slack, Discord, or Telegram: rejected by the owner; they
  need a public inbound endpoint.
- Polling channel history: replaced by the owner with Socket Mode, the
  Gateway, and long polling.
- Requiring approval for every outbound channel message: replaced by the
  owner; ordinary replies and reactions to the linked room are allowed.
- Room or destination in the command syntax: not chosen; one linked room
  per platform keeps arbitrary destinations out of chat.
- Forwarding channel messages to the AI: not chosen; untrusted text would
  become instructions.
- Official platform SDKs: not chosen, following
  [0009](0009-channels-and-push.md).
- Sending reports from the engine on its own, or queueing them: not
  chosen; a report needs a device action and an answered, enabled
  preference.
- Persisting the OLLO session: not chosen; a restart logs out.

## Consequences

- An enabled channel gives anyone who can post in the linked room a way
  to put text into the default bot's conversation. It is stored in PostgreSQL
  like other chat and shown to every device, but it cannot act.
- Risk classification of outbound text is a heuristic; a secret it does
  not recognize can be sent to the linked room without approval.
- Channel tokens live in the environment in clear; whether they count as
  account tokens under [0012](0012-security-principles.md) stays open.
- Channel consumers assume a single engine instance; two instances would
  both receive and could both acknowledge.
- The OLLO interface and the telemetry collector are mocks; their real
  endpoints, retention, and terms do not exist yet.
- Not verified: any real Slack, Discord, Telegram, OLLO, or collector
  call, a deployment with egress, and push delivery to a phone.

## Open questions

- Whether this ADR is accepted.
- Whether channel tokens are sealed at rest
  ([0009](0009-channels-and-push.md),
  [0012](0012-security-principles.md)).
- The real OLLO login and push interface, and what a push shows on the
  phone.
- The telemetry collector, its retention, and whether usage and crash
  reports get separate switches ([0011](0011-telemetry-and-crash-reports.md)).
- Whether channel messages may ever reach a bot, and with which
  prompt-injection defenses.
- More than one room per platform, attachments, edits, and threads.
