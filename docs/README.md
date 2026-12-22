# Documentation index

croffle is pre-alpha. The milestone M1 skeleton (engine health check with a
local-network address policy, protobuf pipeline, web shell, local Compose
stack, quality runner), the M2 engine core (pairing, shared event log,
chat, approvals), the M3 self-hosted node (outbound node link, scoped
shell, file, and Computer Use actions, screen relay), and the M4 app (the
engine-served web client for pairing, chat, approvals, node approval,
screen viewing, and device management, plus a Tauri shell), and the M5
services (optional Slack, Discord, and Telegram channels, a proposed
optional OLLO login and push interface, and telemetry with a first-use
choice, all tested only against local mocks), and the M6 AI rework
(Codex and Claude Code driven through their own CLIs with in-app login,
several accounts per provider, per-bot provider and account fallback
stored in the database, streamed replies in the event log, one
settings table, channel tools for the AI agent instead of user commands,
and node onboarding without required variables; tested only against
fake CLIs), and the M7 sign-in from chat (a "Connect AI" card, one
sign-in dialog, an always-visible AI status, a one-time switch of the
default provider on the first sign-in, and login fixes for the pinned
CLIs; the real logins were started and cancelled by a check script, but
completing a real sign-in is unverified) are the only code;
everything else described here is planned, not implemented. Start with
[CONTEXT.md](../CONTEXT.md).

## Documents

| Document | Purpose |
|---|---|
| [CONTEXT.md](../CONTEXT.md) | Product scope, current status, decided and open items, glossary. |
| [AGENTS.md](../AGENTS.md) | Working rules for agents and contributors, including commit rules. |
| [quality.md](quality.md) | Shared quality contract and gate commands (proposed). |
| [security.md](security.md) | Threat-model notes, security rules, and M1 to M7 boundaries (living skeleton). |
| [ai-engines.md](ai-engines.md) | Operating the Codex and Claude Code CLIs: signing in from chat, accounts, upgrade, the sign-in start check, and the manual real-CLI check. |
| [SECURITY.md](../SECURITY.md) | How to report a vulnerability. |
| [adr/0000-template.md](adr/0000-template.md) | Template for new decision records. |

## Decision records

`accepted` means the project owner agreed on the direction. It does not mean
the decision is implemented. `proposed` means the record is a proposal that
the project owner has not accepted yet; it is not a requirement.

| Number | Title | Status |
|---|---|---|
| [0001](adr/0001-product-scope-and-architecture.md) | Product scope and architecture | accepted |
| [0002](adr/0002-engine-runtime.md) | Engine runtime | accepted; the 2026-12-19 refinement (sealed credentials, opt-in CLI build) superseded by 0021 (proposed, owner-directed) |
| [0003](adr/0003-transport-and-wire-format.md) | Transport and wire format | accepted; delta coalescing drafted in 0021 (proposed) |
| [0004](adr/0004-database.md) | Database | accepted |
| [0005](adr/0005-client-app-and-ui-stack.md) | Client app and UI stack | accepted |
| [0006](adr/0006-reverse-proxy-and-tls.md) | Reverse proxy and TLS | accepted; TLS requirement for local use replaced by 0015 (proposed) |
| [0007](adr/0007-pairing-and-authentication.md) | Pairing and authentication | accepted; persistent device keys clarified by the owner (2026-12-19) |
| [0008](adr/0008-screen-control-and-viewing.md) | Screen control and viewing | accepted |
| [0009](adr/0009-channels-and-push.md) | Channels and push notifications | accepted; M5 implementation defaults in 0019 (proposed) |
| [0010](adr/0010-licensing-and-contributions.md) | Licensing and contributions | accepted; AI CLIs in the operator's private image by default noted from 0021 (proposed, owner-directed) |
| [0011](adr/0011-telemetry-and-crash-reports.md) | Telemetry and crash reports | accepted; M5 implementation defaults in 0019 (proposed) |
| [0012](adr/0012-security-principles.md) | Security principles | accepted; AI credentials in CLI profile directories (0021, owner-directed) are not encrypted at rest, open |
| [0013](adr/0013-design-system.md) | Design system | proposed; visual direction (thin lines) superseded by 0024 (proposed, owner-directed) |
| [0014](adr/0014-m1-workspace-and-tooling.md) | M1 workspace layout and tooling | proposed |
| [0015](adr/0015-local-network-transport-and-ingress.md) | Local network transport and ingress policy | proposed |
| [0016](adr/0016-m2-core-pairing-events-chat-approvals.md) | M2 core: pairing, shared event log, chat, and approvals | proposed; pairing request shape superseded by 0020 (proposed); AI adapters, credential import, and unstored deltas superseded by 0021 (proposed, owner-directed) |
| [0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md) | M3 self-hosted nodes, Computer Use, and the licensing boundary | proposed; node trust and transport defaults approved by the owner; onboarding defaults in 0022 (proposed) |
| [0018](adr/0018-m4-app-client-shell-and-device-credentials.md) | M4 app: engine-served web client, native shell, and device credentials | proposed; persistent device key storage directed by the owner; Android fail-closed key store approved by the owner; reply streaming replaced by 0021 (proposed) |
| [0019](adr/0019-m5-channels-hosted-push-and-telemetry.md) | M5 services: channel ingress, optional OLLO push, and telemetry | proposed; channel transport, command policy, room binding, OLLO login, and telemetry defaults directed by the owner; egress override and settings storage superseded by 0021 (proposed); user-sent channel commands superseded by 0023 (proposed) |
| [0020](adr/0020-pairing-request-expected-kind.md) | Pairing requests name the expected kind | proposed |
| [0021](adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) | M6 AI engines: CLI login, multiple accounts, streaming, and default egress | proposed; CLIs by default without redistribution, default egress, CLI login without import, no tokens in the database, multiple accounts with fallback, streaming, and one settings table directed by the owner; unreachable channel commands in item 11 superseded by 0023 (proposed); writers of `ai.default`, the login flow, and cancelled sign-ins amended by 0025 (proposed) |
| [0022](adr/0022-node-onboarding.md) | Node onboarding: default state path, in-app node links, and clipboard pairing | proposed; default state path, token off the command line, and in-app one-liners directed by the owner |
| [0023](adr/0023-agent-channel-tools.md) | Agent channel tools: say, react, and recent for the AI agent, not the user | proposed; owner-directed 2026-12-20 that channel actions are agent commands (removes the user `/say`/`/react` path); helper CLI, `/recent`, and gating details are drafted defaults |
| [0024](adr/0024-tonal-chat-app-design.md) | Tonal chat-app visual direction | proposed; tonal, borderless chat-app direction owner-directed 2026-12-20; roles, radii, and live-only times drafted |
| [0025](adr/0025-m7-ai-sign-in-from-chat.md) | M7: AI sign-in from chat and the first-login default | proposed; Connect AI in chat, one-tap sign-in, inline mobile-friendly dialog, first-login switch from Echo without overriding explicit choices, always-visible status, first-run hint, and a real login start check owner-directed 2026-12-20; switch conditions, cancel cleanup, rename route, and allowlist details drafted |
| [0037](adr/0037-send-during-a-reply-and-paged-history.md) | Send during a reply and paged chat history | proposed; sending in the middle of a reply, chat history loaded in pages by scrolling up, and a composer that messages below it do not move owner-directed 2026-12-20; the in-memory first-in, first-out queue per session and its limit, the `user` event stored at once, the `ai_started` link, Stop on the running reply only, no resume after a restart, the latest 100 events on a fresh socket, `POST /api/chat/history` with pages of 40, the client's bounded window, and composer feedback above the field drafted; amends 0016 item 5 and 0021 items 8 and 9 |

| [0076](adr/0076-channel-connections-owned-by-one-bot.md) | Channel connections: one platform bot is one croffle bot | proposed; one Discord or Slack bot owned by one croffle bot that receives its events, other bots posting through it when allowed, platform actions as internal agent commands explained by a skill, one-off webhooks as channels, easy per-provider settings (mention or keyword triggers, channel or thread, every mention or automatic follow-ups), and bots writing first owner-directed 2026-12-22; receive-only and mention-only defaults, closed allowlists, the isolated tool-less reply run, commands and grants, sealed secrets, webhook signatures, `CROFFLE_PUBLIC_HOOKS`, limits, storage, and routes drafted; supersedes 0019 items 2, 3, and 5 and 0023 items 2 and 5 for these connections only, amends 0026, 0039, and 0053; not run against real Discord, Slack, or a real webhook sender |

## Adding an ADR

1. Copy [adr/0000-template.md](adr/0000-template.md) to
   `adr/NNNN-short-title.md`, using the next free number.
2. Fill in every section. Set the status to `proposed`.
3. Add a row to the table above and, if it affects scope or terms, update
   [CONTEXT.md](../CONTEXT.md).
4. The status changes to `accepted` only when the project owner accepts it.
   A decision that replaces an earlier one is a new ADR that names the ADR it
   supersedes; the old ADR is marked superseded, not deleted.
