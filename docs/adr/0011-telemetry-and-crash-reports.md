# 0011 — Telemetry and crash reports

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner

## Context

croffle runs on users' own machines and VMs, so problems are not visible to the maintainers unless reported. Usage telemetry and crash reports help find bugs and prioritize work. Bots handle private conversations, files, screens and account credentials, so any reporting must avoid collecting them, and users must be able to refuse.

## Decision

- Telemetry and crash reports are enabled by default.
- On first start the user is asked explicitly whether to keep them enabled; opting out is possible at that point and later.
- Reports never contain secrets (tokens, keys, credentials) or user content (messages, files, screen contents, command output).

## Alternatives considered

- Off by default (opt-in only): not chosen; too little data to be useful early on.
- Enabled silently with no first-start question: rejected; users must make an explicit, informed choice.

## Consequences

- The first-start flow must include the telemetry question before any report is sent.
- Report payloads need an allowlist of fields; scrubbing must happen before data leaves the engine or node.
- Crash reports are the riskiest path because stack traces and error messages can include content; they need extra filtering.
- The opt-out must cover both telemetry and crash reports and be honored by every component.
- Related security principles: [0012](0012-security-principles.md).

## Open questions

- Exact fields collected in telemetry and crash reports.
- Collection endpoint.
- Retention period.
