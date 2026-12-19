# 0011 — Telemetry and crash reports

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner

## Context

croffle runs on users' own machines and VMs, so problems are not visible to the maintainers unless reported. Usage telemetry and crash reports help find bugs and prioritize work. Bots handle private conversations, files, screens and account credentials, so any reporting must avoid collecting them, and users must be able to refuse.

## Decision

- Telemetry and crash reports are enabled by default.
- On first start the user is asked explicitly whether to keep them enabled, with an explicit opt-out.
- Reports never contain secrets (tokens, keys, credentials) or user content (messages, files, screen contents, command output).

## Alternatives considered

- Off by default (opt-in only): not chosen; enabled by default was decided. No reason was owner-stated.
- Enabled silently with no first-start question: not chosen; the owner decided the user is asked at first start.

## Consequences

- The first-start flow includes the telemetry question. Whether any report may be sent before it is answered is not decided.
- Keeping secrets and content out of reports needs some filtering. Candidate (not decided): an allowlist of fields, scrubbed before data leaves the engine or node.
- Crash reports are a likely leak path because stack traces and error messages can include content. Candidate (not decided): extra filtering for crash reports.
- Likely implication (not decided): the opt-out covers both telemetry and crash reports and is honored by every component.
- Related security principles: [0012](0012-security-principles.md).

## Open questions

- Exact fields collected in telemetry and crash reports.
- Collection endpoint.
- Retention period.
- Whether reports may be sent before the first-start question is answered.
- Whether the user can change the choice later, and whether telemetry and crash reports can be opted out of separately.
- How reports are filtered (for example a field allowlist) and which components enforce it.
