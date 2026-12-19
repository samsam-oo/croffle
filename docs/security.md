# Security notes and threat model

- Status: living skeleton
- Date: 2026-12-19

Nothing here is implemented. This document records the assets, trust
boundaries, and rules that the design must respect, based on
[ADR 0012](adr/0012-security-principles.md),
[ADR 0007](adr/0007-pairing-and-authentication.md), and
[ADR 0011](adr/0011-telemetry-and-crash-reports.md). It will be extended as
components are designed and built. To report a vulnerability, see
[SECURITY.md](../SECURITY.md).

## Assets

| Asset | Why it matters |
|---|---|
| LLM account tokens (Claude, Codex) | Grant access to paid accounts; stored by the engine. |
| Pairing tokens | Allow a new device or node to join the engine. |
| Device keys | Long-lived credentials of paired devices and nodes. |
| Node access | Shell, file, and screen control of real computers. |
| Bot sessions and screens | May show private data, logged-in websites, and personal files. |
| Event log and chat history | Contain conversations, memory, and tool output. |
| Channel credentials | Bot tokens for Slack, Discord, and Telegram. |

## Trust boundaries and key threats

| Boundary | Key threats |
|---|---|
| App / browser ↔ engine | Stolen or brute-forced pairing tokens; replay of a used token; stolen device key; session hijacking; unauthenticated access to the exposed engine port; malicious input reaching the engine. |
| Node → engine (outbound connection) | Rogue node pairing with an engine; impersonation of an approved node; a node exceeding its approved scopes; a compromised engine abusing node access. |
| Engine ↔ LLM CLIs | Leakage of account tokens from volumes or logs; prompt injection from web pages, files, or channel messages leading to unwanted actions on nodes. |
| Engine ↔ channels | Spoofed incoming events; leaked channel bot tokens; untrusted message content treated as instructions. |
| Engine ↔ OLLO push server | Sending message content or secrets in push payloads; misuse of the optional OLLO account link. |
| Telemetry and crash reports | Secrets, tokens, or user content included in reports. |
| Public repository | Secrets, internal addresses, or customer data committed to git history. |

## Rules

### Public repository hygiene

- No secrets, tokens, keys, `.env` files, internal host names, IP addresses,
  internal domains, or customer data in the repository. See
  [AGENTS.md](../AGENTS.md).
- Examples use clearly fake placeholders.

### Designed in from the start

- Authentication, input validation, and permission boundaries are part of
  the first design of every component, not added later.
- Every message crossing a trust boundary is validated before use.
- UI hiding is not authorization; the engine enforces permissions.

### Secrets at rest

- LLM account tokens are encrypted at rest.
- The encryption key comes from outside the disk: an environment variable or
  a key injected by the OLLO platform. It is never stored in the repository or
  in plain files next to the data.

### Pairing and devices

- Pairing tokens have at least 128 bits of randomness, are single-use, have a
  short TTL, are stored only as hashes, and pairing attempts are rate limited.
- After pairing, each device receives its own key. Devices can be revoked from
  the app.
- Nodes pair the same way and must be approved in the app with explicit
  per-node scopes (shell, files, screen).
- Permissions are open by default inside a paired engine; risky actions
  require approval. Which actions count as risky is still to be defined.

### Telemetry

- Telemetry and crash reports are on by default, and the user is asked at
  first start with an explicit opt-out.
- Reports never contain secrets, tokens, keys, or user content (chat
  messages, screen contents, files, command output).

## Open items

- Definition of "risky actions" that require approval.
- Key rotation and recovery for the at-rest encryption key.
- Certificate provisioning with a single exposed port
  ([ADR 0006](adr/0006-reverse-proxy-and-tls.md)).
- Mitigations for prompt injection from untrusted content.
