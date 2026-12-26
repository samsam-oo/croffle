# 0197 — Apple previews on private IPs

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner
- Owner direction: support all private IPs, not one address per debug build.
  The address rules and native command details below are drafted.
- Supersedes [0194](0194-iphone-previews-on-a-development-lan.md). Amends
  [0130](0130-notification-previews-and-opening-the-chat.md) item 5 only for
  preview key handoff.

## Context

An iPhone or Mac can already connect to a private HTTP engine. Without a
preview key, Apple push shows a generic alert with no chat destination.

## Decision

After notification opt-in, every iOS and macOS push build shares the key
with the active HTTP engine on any port at an RFC 1918 IPv4 or IPv6 ULA
address. Treat IPv4-mapped IPv6 as IPv4. Keep HTTPS and trusted loopback,
including `localhost`. Add no DNS names, link-local addresses or public IPs.

For private HTTP, native code returns `http_preview: true` with `send_token`
on enable, sync and renewal. `notification_key` checks the active origin
independently. No change to engine admission, Android, Web Push or the gateway.

## Alternatives considered

The owner rejected limiting previews to one address per iOS debug build.

## Consequences

[Signed push setup](../../README.md#notifications-optional) still applies.
No rebuild per address is needed. Prefer HTTPS: anyone on the HTTP path can
read the key and chat or replace the page. A private address does not
authenticate the engine. See [Apple push risks](../security.md#apple-push).

## Open questions

None yet.
