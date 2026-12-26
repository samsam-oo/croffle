# 0194 — iPhone previews on a development LAN

- Status: superseded by 0197
- Date: 2026-12-27
- Deciders: project owner
- Owner request: make iPhone push previews work over HTTP on a trusted
  development LAN. The build setting, address limits and command contract
  below are drafted, not individually approved.
- Amends [0130](0130-notification-previews-and-opening-the-chat.md) item 5
  only for preview key provisioning in an iOS debug build.

## Context

A Mac can show a live local preview without a push key. On the same LAN,
using the [HTTP engine](0015-local-network-transport-and-ingress.md) on an
iPhone normally leaves only “Reply finished” with no chat destination.

## Decision

An iOS debug build may name one HTTP engine origin at build time with
`CROFFLE_DEV_HTTP_PREVIEW_ORIGIN`. Require a private IPv4 (RFC 1918) or
IPv6 unique-local literal and an exact match with the active engine,
including the effective port. An unset, invalid or mismatched value grants
nothing. HTTPS and trusted loopback keep their usual behavior.

Only for that exception, `ios_notifications` includes `http_preview: true`
with an active `send_token`. The page uses this signal on enable and sync,
including renewal. `notification_key` independently checks the active
origin; the page cannot grant access. No engine or gateway change.

## Alternatives considered

- Use HTTPS: preferred, but requires a certificate the iPhone trusts.
- Allow all LAN origins: would expose the key to other servers and networks.

## Consequences

HTTP lets an attacker on the network path read chat and the preview key
or replace the page. Matching an IP and port does not authenticate the
server, and the same address can belong to another machine on another LAN.
Push encryption cannot protect previews from someone who obtained the key.
See [setup](../../README.md#notifications-optional) and
[Apple push risks](../security.md#apple-push).

## Open questions

None yet.
