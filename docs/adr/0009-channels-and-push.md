# 0009 — Channels and push notifications

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner

## Context

Besides the app, users want to talk to their bots from chat platforms they already use. The engine owns channels ([0001](0001-product-scope-and-architecture.md)). Each platform has its own SDK, event model and feature set; full-featured SDKs are heavy and add dependency risk. Separately, mobile users need push notifications, which require platform credentials (APNs, FCM) that cannot be distributed inside an open-source, self-hosted engine.

## Decision

- Supported channels: Slack, Discord and Telegram.
- Receiving events (incoming messages and related events) reliably is the first priority for every channel.
- Channel integrations use minimal libraries rather than full SDKs where practical.
- Platform features beyond plain messages, such as reactions, are exposed to bots as command-style adapters with a uniform shape across channels.
- Push notifications (APNs/FCM) are sent by a closed, OLLO-hosted push server. That server is not open source. Using it requires the optional OLLO account login ([0007](0007-pairing-and-authentication.md)).

## Alternatives considered

- Full official SDKs per platform: not chosen; larger dependency surface and weight than needed for event reception.
- Shipping push credentials or a push server with the engine: rejected; APNs/FCM credentials cannot be distributed in an open-source self-hosted product.

## Consequences

- Each channel needs its own small adapter for event intake; event delivery and reconnection must be handled per platform.
- Command-style adapters keep the bot-facing interface stable while platforms differ.
- Self-hosted users without an OLLO account get no mobile push; channels and the app still work.
- Notification payloads sent to the push server should carry as little content as possible.
- Channel bot tokens are account secrets and follow [0012](0012-security-principles.md).

## Open questions

- Which channel ships first, and the exact command-style adapter set.
- What data the engine sends to the push server.
