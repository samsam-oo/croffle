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
choice, all tested only against local mocks) are the only code;
everything else described here is planned, not implemented. Start with
[CONTEXT.md](../CONTEXT.md).

## Documents

| Document | Purpose |
|---|---|
| [CONTEXT.md](../CONTEXT.md) | Product scope, current status, decided and open items, glossary. |
| [AGENTS.md](../AGENTS.md) | Working rules for agents and contributors, including commit rules. |
| [quality.md](quality.md) | Shared quality contract and gate commands (proposed). |
| [security.md](security.md) | Threat-model notes, security rules, and M1 to M5 boundaries (living skeleton). |
| [SECURITY.md](../SECURITY.md) | How to report a vulnerability. |
| [adr/0000-template.md](adr/0000-template.md) | Template for new decision records. |

## Decision records

`accepted` means the project owner agreed on the direction. It does not mean
the decision is implemented. `proposed` means the record is a proposal that
the project owner has not accepted yet; it is not a requirement.

| Number | Title | Status |
|---|---|---|
| [0001](adr/0001-product-scope-and-architecture.md) | Product scope and architecture | accepted |
| [0002](adr/0002-engine-runtime.md) | Engine runtime | accepted; CLI credential storage and installation refined by 0016 (owner-approved) |
| [0003](adr/0003-transport-and-wire-format.md) | Transport and wire format | accepted |
| [0004](adr/0004-database.md) | Database | accepted |
| [0005](adr/0005-client-app-and-ui-stack.md) | Client app and UI stack | accepted |
| [0006](adr/0006-reverse-proxy-and-tls.md) | Reverse proxy and TLS | accepted; TLS requirement for local use replaced by 0015 (proposed) |
| [0007](adr/0007-pairing-and-authentication.md) | Pairing and authentication | accepted; persistent device keys clarified by the owner (2026-12-19) |
| [0008](adr/0008-screen-control-and-viewing.md) | Screen control and viewing | accepted |
| [0009](adr/0009-channels-and-push.md) | Channels and push notifications | accepted; M5 implementation defaults in 0019 (proposed) |
| [0010](adr/0010-licensing-and-contributions.md) | Licensing and contributions | accepted |
| [0011](adr/0011-telemetry-and-crash-reports.md) | Telemetry and crash reports | accepted; M5 implementation defaults in 0019 (proposed) |
| [0012](adr/0012-security-principles.md) | Security principles | accepted |
| [0013](adr/0013-design-system.md) | Design system | proposed |
| [0014](adr/0014-m1-workspace-and-tooling.md) | M1 workspace layout and tooling | proposed |
| [0015](adr/0015-local-network-transport-and-ingress.md) | Local network transport and ingress policy | proposed |
| [0016](adr/0016-m2-core-pairing-events-chat-approvals.md) | M2 core: pairing, shared event log, chat, and approvals | proposed; sealed AI credentials and opt-in CLI build approved by the owner; pairing request shape superseded by 0020 (proposed) |
| [0017](adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md) | M3 self-hosted nodes, Computer Use, and the licensing boundary | proposed; node trust and transport defaults approved by the owner |
| [0018](adr/0018-m4-app-client-shell-and-device-credentials.md) | M4 app: engine-served web client, native shell, and device credentials | proposed; persistent device key storage directed by the owner; Android fail-closed key store approved by the owner |
| [0019](adr/0019-m5-channels-hosted-push-and-telemetry.md) | M5 services: channel ingress, optional OLLO push, and telemetry | proposed; channel transport, command policy, room binding, OLLO login, and telemetry defaults directed by the owner |
| [0020](adr/0020-pairing-request-expected-kind.md) | Pairing requests name the expected kind | proposed |

## Adding an ADR

1. Copy [adr/0000-template.md](adr/0000-template.md) to
   `adr/NNNN-short-title.md`, using the next free number.
2. Fill in every section. Set the status to `proposed`.
3. Add a row to the table above and, if it affects scope or terms, update
   [CONTEXT.md](../CONTEXT.md).
4. The status changes to `accepted` only when the project owner accepts it.
   A decision that replaces an earlier one is a new ADR that names the ADR it
   supersedes; the old ADR is marked superseded, not deleted.
