# 0007 — Pairing and authentication

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner

## Context

croffle runs a single engine for a single user ([0001](0001-product-scope-and-architecture.md)). A username/password system would add account management, password storage and recovery flows that a single-user deployment does not need. The engine port is exposed to the internet, so whatever replaces passwords must resist guessing and replay. Nodes also connect to the engine and need their own trust relationship, with limits on what the engine may do on each node.

## Decision

- Devices pair with the engine through a pairing link: the engine URL plus a random pairing token. There is no username or password.
- Pairing tokens:
  - carry at least 128 bits of randomness;
  - are single-use;
  - have a short time-to-live;
  - are stored only as a hash, never in plain form;
  - are rate limited on redemption attempts.
- After a successful pairing the engine issues a per-device key. Later requests authenticate with that key, not with the pairing token.
- Paired devices are listed in the app and can be revoked from it.
- Nodes pair the same way. A pending node is approved in the app, and the approval grants per-node scopes: `shell`, `files`, `screen`. The engine may only use the capabilities a node has been granted.
- Logging in with an OLLO account is optional. It is needed only for push notifications ([0009](0009-channels-and-push.md)) and OLLO cloud features; the engine works without it.
- Permissions are open by default. Only risky actions require explicit user approval.

## Alternatives considered

- Username and password: not chosen; pairing by URL plus token was decided instead. The reasoning in Context (no need for credential storage and recovery in a single-user engine) is not owner-stated.
- Mandatory OLLO account: not chosen; the OLLO account is optional and needed only for push and OLLO cloud features.
- Approval for every action: not chosen; permissions are open by default and only risky actions need approval. No further reason was owner-stated.

## Consequences

- The pairing token is the only secret needed to join; its entropy, single use, TTL and rate limiting are the primary defense and must not be weakened.
- Device keys become long-lived credentials, so revocation is their main control. Likely implication (not decided): revocation also ends live connections immediately.
- Node scopes limit what the engine may do on a node. Where they are enforced is not decided; a candidate is enforcement by the engine with a second check on the node, not just display in the UI.
- Open-by-default permissions mean the classification of "risky" actions carries real security weight.
- Further security principles are in [0012](0012-security-principles.md) and [../security.md](../security.md).

## Open questions

- Exact list of risky actions that require approval.
- Concrete pairing token TTL value and rate-limit thresholds.
- Whether revoking a device or node terminates its live connections immediately.
- Where node scopes are enforced (engine, node, or both).
