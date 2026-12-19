# Security notes and threat model

- Status: living skeleton
- Date: 2026-12-19

Nothing here is implemented. This document records the assets, trust
boundaries, decided rules, and proposed mitigations. Only the rules under
[Rules](#rules) are decided; they come from
[ADR 0012](adr/0012-security-principles.md),
[ADR 0007](adr/0007-pairing-and-authentication.md), and
[ADR 0011](adr/0011-telemetry-and-crash-reports.md). Everything under
[Proposed mitigations](#proposed-mitigations-not-decided) is a candidate, not
a requirement. This document will be extended as components are designed and
built. To report a vulnerability, see [SECURITY.md](../SECURITY.md).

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

## Proposed mitigations (not decided)

These are candidates written while drafting the ADRs. None of them is an
owner decision or a requirement.

- Validate every message crossing a trust boundary before use.
- Treat UI hiding as no authorization: the engine enforces permissions, and
  the node checks its granted scopes again.
- End a revoked device's or node's live connections immediately.
- Relay the VNC stream through the engine behind device authentication
  instead of exposing VNC on its own port.
- Gate both screen control and live viewing with the node's `screen` scope.
- Fail engine startup clearly when the at-rest encryption key is missing.
- Filter telemetry and crash reports through a field allowlist before data
  leaves the engine or node, with extra filtering for crash reports.
- Keep push notification payloads to the minimum content needed.
- Encrypt channel bot tokens and CLI auth state on volumes at rest like other
  account tokens.
- Check every change for leaked secrets or internal data during review, and
  add automated secret scanning.
- Add a threat-model note here for each new feature that touches nodes,
  accounts, or external input.

## Open items

- Definition of "risky actions" that require approval.
- Key rotation and recovery for the at-rest encryption key.
- Certificate provisioning with a single exposed port
  ([ADR 0006](adr/0006-reverse-proxy-and-tls.md)).
- Mitigations for prompt injection from untrusted content.
- Which stored credentials count as account tokens: CLI auth state on volumes
  ([ADR 0002](adr/0002-engine-runtime.md)), channel bot tokens
  ([ADR 0009](adr/0009-channels-and-push.md)), or both.
- Which of the proposed mitigations above become decisions.
