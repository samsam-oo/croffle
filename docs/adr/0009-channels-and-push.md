# 0009 — Channels and push notifications

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner
- Superseded in part by:
  [0107](0107-phone-notifications-without-an-account.md) (proposed,
  owner-directed), only the last point of the Decision: push goes through
  a notification gateway without accounts that has nothing to do with
  OLLO. The channels are unchanged, and so is the text below.

## Context

Besides the app, users want to talk to their bots from chat platforms they already use. The engine owns channels ([0001](0001-product-scope-and-architecture.md)). Each platform has its own SDK, event model and feature set. Separately, mobile users need push notifications, which require platform credentials (APNs, FCM).

## Decision

- Supported channels: Slack, Discord and Telegram.
- Receiving events (incoming messages and related events) reliably is the first priority for every channel.
- Channel integrations use minimal libraries rather than full SDKs where practical.
- Platform features beyond plain messages, such as reactions, are exposed to bots as command-style adapters.
- Push notifications (APNs/FCM) are sent by a closed, OLLO-hosted push server. That server is not open source. Using it requires the optional OLLO account login ([0007](0007-pairing-and-authentication.md)).

## Alternatives considered

- Full official SDKs per platform: not chosen; minimal libraries were decided instead. A likely reason (not owner-stated) is the larger dependency surface and weight than event reception needs.
- Shipping push credentials or a push server with the engine: not chosen; push goes through the closed OLLO-hosted server. A likely reason (not owner-stated) is that APNs/FCM credentials cannot be distributed in an open-source self-hosted product.

## Consequences

- Each channel needs its own small adapter for event intake; event delivery and reconnection must be handled per platform.
- Likely implication (not decided): command-style adapters share one shape across channels, keeping the bot-facing interface stable while platforms differ.
- Self-hosted users without an OLLO account get no mobile push; channels and the app still work.
- Recommendation (not decided): notification payloads sent to the push server carry as little content as possible.
- Channel bot tokens are credentials. Whether they count as account tokens under the at-rest encryption rule of [0012](0012-security-principles.md) is not decided.

## Open questions

- Which channel ships first, and the exact command-style adapter set.
- What data the engine sends to the push server.
- Whether command-style adapters share one uniform shape across channels.
- Whether channel bot tokens are encrypted at rest like account tokens ([0012](0012-security-principles.md)).
