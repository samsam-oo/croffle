# 0084 — Integration and channel credentials over plain HTTP

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized): Settings → Integrations and
  Settings → Channels must not refuse credentials because the app is open
  over plain HTTP from another device.
- Drafted for this change and not approved by the owner: the note beside
  the fields, removing the `secure` field, and the wording below.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Supersedes, in part, only where credentials may be entered:
  - [0070](0070-optional-integration-providers.md) item 10: the API key
    "is accepted only from an origin that 0068 item 3 allows for sign-in";
  - [0076](0076-channel-connections-owned-by-one-bot.md) item 10: secrets
    are "accepted only over HTTPS or on `localhost` or a loopback
    address".
- [0078](0078-one-engine-secret-key.md) item 9 repeats that rule for API
  keys and channel secrets; there this ADR applies instead. For signing in
  to MCP servers it stands.
- The texts of these ADRs are not rewritten beyond a note.
- Builds on: [0015](0015-local-network-transport-and-ingress.md) (plain
  HTTP on a trusted local network by default).

## Context

By default croffle is served over plain HTTP, and the shipped HTTPS
profile covers only `localhost` on the engine's computer
([0015](0015-local-network-transport-and-ingress.md)). Someone who uses
croffle from another device on their network could pair, chat, approve,
and change every other setting, but not connect Composio, Discord, or
Slack without setting up TLS first.

The restriction kept these credentials off the network. It did not make
such a setup safe: the device key already travels in clear there.

## Decision

1. **Same access as other settings.** Integration API keys and channel
   tokens, signing secrets, and outgoing webhook URLs can be entered and
   replaced, and integration sign-ins started, on every connection the
   engine admits for a paired device. There is no variable to set and no
   extra confirmation.

2. **A note, not a block.** When the browser reports an insecure context
   on `http://`, the credential fields show a short note that HTTP sends
   credentials unencrypted. There is none over HTTPS or on `localhost`.

3. **No `secure` field.** `GET /api/integrations` and `GET /api/channels`,
   and the channel changes that answer the same, no longer report it.

4. **HTTPS stays the recommendation,** and stays required by policy for
   any deployment reachable from the internet. The operator provides it;
   the engine does not check it when a credential is entered.

5. **Everything else stays:** device authentication, the `Origin` and
   address checks, the bind address, sealed storage, the checks on
   provider sign-in links, and TLS for the engine's own connections to
   providers. Also unchanged are public incoming webhooks (HTTPS through
   the engine's proxy), OAuth sign-in to MCP servers
   ([0068](0068-oauth-sign-in-for-mcp-servers.md) item 3), and connected
   apps ([0077](0077-external-ai-apps-connect-to-a-bot.md)).

## Alternatives considered

- Keeping the restriction: rejected by the owner.
- An environment variable or a confirmation to allow it: not chosen; the
  owner asked for the same behavior as other settings.
- A warning without a condition: not chosen; it would be wrong over HTTPS
  and on `localhost`.

## Consequences

- Anyone who can read the traffic between the device and the engine can
  copy a credential as it is entered. It then works outside croffle: a
  Composio project key reaches every account in that project, and a bot
  token acts as that bot. Revoking the device does not help; the
  credential has to be replaced at the provider.
- Anyone who can change that traffic can also alter the page, remove the
  note, or swap a sign-in link for another page or account.
- Encryption at rest does not protect a credential on its way to the
  engine.
- With `CROFFLE_ALLOW_PUBLIC=1` and no TLS in front, credentials would
  cross the internet in clear. The engine no longer refuses them there.
- See [security.md](../security.md#local-network-transport).

## Open questions

- Whether this ADR is accepted.
- An easier way to HTTPS for other devices on the local network; see
  [0006](0006-reverse-proxy-and-tls.md) and
  [0015](0015-local-network-transport-and-ingress.md).
