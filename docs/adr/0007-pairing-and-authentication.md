# 0007 — Pairing and authentication

- Status: accepted
- Superseded in part by [0440](0440-active-account-links.md) (proposed):
  expiry and reuse of app-issued account links.
- Date: 2026-12-19
- Deciders: project owner
- Note: on 2026-12-19 the project owner clarified how paired devices keep
  their key: it must survive a browser or app restart. See
  [Owner clarification (2026-12-19)](#owner-clarification-2026-12-19-persistent-device-keys);
  the implementation defaults are in the proposed
  [0018](0018-m4-app-client-shell-and-device-credentials.md).
- Note (2026-12-20): the owner directed that the approval system stays
  but that risky actions are allowed by default without asking; the
  proposed [0046](0046-automatic-approval-by-default.md) drafts this as
  `CROFFLE_APPROVAL_MODE=auto` (default) or `manual`, where "only risky
  actions require explicit user approval" below holds only in manual
  mode. This ADR's text is unchanged.
- Superseded in part by:
  [0107](0107-phone-notifications-without-an-account.md) (proposed,
  owner-directed), only that push notifications need an OLLO account
  login: they need no account. The text below is unchanged.
- Note (2026-12-23): the proposed
  [0127](0127-notifications-on-mac-iphone-and-web.md) amends the Web
  storage rule below for the notification choice, not chat or events.
- Superseded in part by:
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md)
  (proposed, owner-directed), only that the Mac app keeps the device key in the
  Keychain: it uses private files. The text below is unchanged.
- Note (2026-12-26): [0159](0159-independent-accounts.md) (proposed)
  adds room invitations and membership credentials between engines. Neither
  is a pairing token or a device key. Only the owner's paired devices manage
  their account, disclosure rules and private answers. Pairing is unchanged.
- Superseded in part by [0163](0163-local-accounts-and-friends.md)
  (proposed): local usernames identify accounts to other people, not at
  sign-in. The owner and other users pair devices to their own accounts.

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

### Owner clarification (2026-12-19): persistent device keys

Directed by the project owner on 2026-12-19, before the first client that stores a device key:

- **Requirement.** A paired device keeps its device key across a browser or app restart; the user does not need a new pairing link after closing the browser or app.
- **Reason.** A key that lives only for one browser session (the earlier M4 plan used `sessionStorage`) is lost whenever the browser or app closes, and every restart would need a new pairing link from the operator.
- **Web.** The browser stores the device key encrypted with AES-GCM under a non-extractable Web Crypto key kept in IndexedDB, when the browser provides both. Otherwise it stores the device key alone in `localStorage`. Nothing else is persisted: no chat, events, transcripts, metadata, or pairing tokens, and no `sessionStorage`.
- **Native app.** The native shell stores the device key only in the operating system's keychain or credential store. If that store fails, the app fails closed and does not fall back to web storage.
- **Unchanged.** A device whose key is rejected as unauthorized (revoked or unknown) clears its stored key and returns to pairing. Devices are revoked from the app. Strict content security policy and no third-party scripts stay the rule, and the native shell grants no native privileges to other origins.
- **Risks accepted with this clarification:**
  - A non-extractable key stops script from exporting the key material, not from using it. Any script running in the engine's origin (an injected script, a compromised or malicious page asset, a browser extension with access to the page) can ask the browser to decrypt and read the device key. There is no protection against same-origin script.
  - The `localStorage` fallback keeps the device key in clear in the browser profile, readable by same-origin script and by anyone who can read the profile on disk.
  - On plain HTTP on the local network ([0015](0015-local-network-transport-and-ingress.md)) anyone on the path can read the key in transit and can change the served page, including adding script that reads the stored key. Browsers also treat such an origin as an insecure context and do not offer Web Crypto there, so the `localStorage` fallback applies.
  - Stored credentials are bound to the exact origin, including scheme, host, and port. Reaching the same engine under another address, port, or scheme is a new origin: the device must pair again, and the key stored under the old origin stays valid until it is revoked.
  - A key that survives restarts stays usable on that browser profile or device until it is revoked, so revocation remains the main control.

## Alternatives considered

- Username and password: not chosen; pairing by URL plus token was decided instead. The reasoning in Context (no need for credential storage and recovery in a single-user engine) is not owner-stated.
- Mandatory OLLO account: not chosen; the OLLO account is optional and needed only for push and OLLO cloud features.
- Approval for every action: not chosen; permissions are open by default and only risky actions need approval. No further reason was owner-stated.
- Keeping the device key only for the browser session (`sessionStorage`): replaced by the owner on 2026-12-19; the key must survive a restart.
- Falling back to web storage in the native app when the keychain fails: rejected by the owner on 2026-12-19; the native app fails closed.

## Consequences

- The pairing token is the only secret needed to join; its entropy, single use, TTL and rate limiting are the primary defense and must not be weakened.
- Device keys become long-lived credentials, so revocation is their main control. Likely implication (not decided): revocation also ends live connections immediately.
- Since the owner clarification of 2026-12-19, device keys also persist on the device itself, so a stolen or shared browser profile or device carries a working key until it is revoked.
- Node scopes limit what the engine may do on a node. Where they are enforced is not decided; a candidate is enforcement by the engine with a second check on the node, not just display in the UI.
- Open-by-default permissions mean the classification of "risky" actions carries real security weight.
- Further security principles are in [0012](0012-security-principles.md) and [../security.md](../security.md).

## Open questions

- Exact list of risky actions that require approval.
- Concrete pairing token TTL value and rate-limit thresholds.
- Whether revoking a device or node terminates its live connections immediately.
- Where node scopes are enforced (engine, node, or both).
- Whether stored device keys should expire or be rotated, and whether a device needs local unlock (for example an OS prompt) before its key is used.
