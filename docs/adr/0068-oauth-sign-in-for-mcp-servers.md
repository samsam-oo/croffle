# 0068 — OAuth sign-in for MCP servers

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the owner asked, in Korean, for authentication
  tokens to be supported for the MCP servers of
  [0062](0062-mcp-servers-assigned-to-bots.md), based on OAuth. The
  owner's hard rule of
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) is kept:
  no token reaches PostgreSQL in any form, sealed or not. Everything
  else below (the flow, discovery, public clients only, the key, the
  file storage, the route, the status values, the limits, and the page)
  is drafted for this change and not approved by the owner.
- Amends, in part: [0062](0062-mcp-servers-assigned-to-bots.md)
  items 1 ("no authentication"), 7 (what HTTP 401 does), 9 (the
  approval text and rechecks), and 10 (the help text), and its open
  question on authentication. Its text is not rewritten.
- Builds on: [0012](0012-security-principles.md) (tokens encrypted at
  rest under a key from outside the disk),
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) (no secret
  in PostgreSQL; logins on the `ai-profiles` volume), and
  [0007](0007-pairing-and-authentication.md) (device keys).
- Note (2026-12-22): in the current web page the separate status line of
  item 12 is gone for a working sign-in: the row's "Sign-in" button
  itself reads "Signing in…" or "Signed in" when that applies. "Sign-in
  expired. Reconnect needed." and "Sign-in did not finish" still show
  under the server's URL. The text below is unchanged.
- Note (2026-12-24): in windows narrower than 48rem the sign-in of item 12
  opens in the server's sheet
  ([0062](0062-mcp-servers-assigned-to-bots.md), its note of the same day),
  with the client ID, scopes, and callback URL under "Advanced". The flow
  and the text below are unchanged.
- Note (2026-12-24, later that day): in wider windows too the sign-in of
  item 12 is no longer in the row but in the server's dialog, under
  "Sign-in"; the row only shows its status
  ([0062](0062-mcp-servers-assigned-to-bots.md), its second note of that
  day). The flow and the text below are unchanged.
- Superseded in part by: [0078](0078-one-engine-secret-key.md)
  (proposed; the owner approved its direction on 2026-12-22):
  `CROFFLE_MCP_OAUTH_KEY` of item 2 is replaced by `CROFFLE_SECRET_KEY`,
  the engine generates a key when none is set and does not start without a
  valid one, and the files of item 6 are encrypted with a key derived from
  it. The text below is unchanged.
- Note: servers called by a node
  ([0099](0099-mcp-servers-called-from-a-node.md), proposed) cannot be
  signed in. The text below holds unchanged for servers the engine calls.
- Amended in part by:
  [0134](0134-mcp-sign-in-from-the-app-window.md) (proposed): the native
  app window can start a sign-in too, also over plain HTTP. Its callback
  returns to the app on the same device, which passes it to the engine
  (items 3, 5, and 12, and the rejected callback on the device). Sign-ins
  from a browser are unchanged. The text below is unchanged.
- Amended in part by:
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  (proposed): access tokens may have any visible ASCII characters but spaces,
  and the log names a failed exchange by HTTP status and fault code. The text
  below is unchanged.

## Context

[0062](0062-mcp-servers-assigned-to-bots.md) lets any active device
register remote MCP servers and assign them to bots, but only servers
that need no credentials can be used. Many MCP servers require an
OAuth access token, and the MCP authorization specification
(`2025-11-25`) defines how a client finds the server's authorization
server and signs in.

Forces: [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
keeps every secret out of PostgreSQL, while
[0012](0012-security-principles.md) wants tokens encrypted at rest
under a key from outside the disk; the engine is reached on a local
network, often over plain HTTP, and an OAuth redirect back to it
carries a one-time code; any active device may change settings; a
server's metadata and token endpoints are third-party URLs that must
not become a way to reach private services
([0062](0062-mcp-servers-assigned-to-bots.md) item 6); and a token
must never reach a model, a CLI, an event, or a log.

## Decision

1. **Optional, per registration, shared by its bots.** A registration
   of [0062](0062-mcp-servers-assigned-to-bots.md) may be signed in with
   OAuth; one that is not keeps working exactly as before, without any
   credential. A sign-in belongs to the registration, not to a bot, a
   device, or a person: every bot the server is assigned to (all bots,
   later ones included, with `bot_ids` `null`) calls it with the same
   sign-in, and no other server ever gets its token. The only way to
   sign in is the OAuth authorization code flow with PKCE (`S256`) in
   the user's browser, started in Settings. There are no pasted tokens,
   API keys, custom headers, or client secrets, and no group or
   permission specific to OAuth: any active device that may manage MCP
   servers may start, cancel, or disconnect a sign-in.

2. **The key.** The optional engine variable `CROFFLE_MCP_OAUTH_KEY`
   is exactly 64 hexadecimal characters (32 bytes, for example from
   `openssl rand -hex 32`), generated and supplied by the operator
   through the engine's environment, never stored by croffle, and never
   logged. Unset or malformed, sign-in is off (`enabled` `false`), the
   engine still starts, and servers without a sign-in work as before;
   a server that has a sign-in is then never used anonymously: its
   calls fail `unavailable`. The key is read once per engine process,
   so a change needs a restart. There is no key rotation: with another
   key existing sign-ins cannot be read and each server must be signed
   in again.

3. **Callback URL.** The engine derives its callback URL from the
   request that reads the status or starts a sign-in:
   `<scheme>://<Host>/api/mcp/oauth/callback`, with the host lowercased
   and the default port dropped. The scheme is `https` only when Caddy,
   proven by `CROFFLE_PROXY_KEY`, sends `X-Forwarded-Proto: https`;
   otherwise it is `http`, allowed only when `Host` is `localhost` or a
   loopback IP. Any other origin has no callback URL (`redirect_uri`
   `null`), and sign-in is refused there (`forbidden`).
   `X-Forwarded-Host` is never trusted. A callback must arrive at
   exactly the URL its sign-in started with.

4. **Discovery and the client.** Following the MCP authorization
   specification, the engine first sends one GET without credentials
   to the server's URL (the body is never read). A `401` whose
   `WWW-Authenticate: Bearer` names `resource_metadata` gives the
   protected resource metadata URL (RFC 9728), used alone, and may give
   a `scope`. Otherwise it tries
   `/.well-known/oauth-protected-resource<path>` (skipped for the path
   `/`), then `/.well-known/oauth-protected-resource` on the server's
   origin. The metadata's `resource` must be on the server's origin
   with a path equal to the server's path or a whole-segment prefix of
   it; it is sent as the RFC 8707 `resource` in the authorization,
   token, and refresh requests. The first of its
   `authorization_servers` is the issuer, whose metadata is read from
   the RFC 8414 location, then the OpenID Connect locations (for an
   issuer with a path `/t`: `/.well-known/oauth-authorization-server/t`,
   `/.well-known/openid-configuration/t`, then
   `/t/.well-known/openid-configuration`); a `4xx` other than `429`
   moves to the next location, and a document that is found but invalid
   ends discovery. The document's `issuer` must equal the issuer URL;
   `code_challenge_methods_supported` must list `S256` and
   `response_types_supported` must list `code`, and the grant types and
   token endpoint authentication methods, when listed, must include
   `authorization_code` and `none`. With a client ID typed in Settings
   that ID is used as a
   public client; without one the engine registers itself through the
   server's dynamic client registration (RFC 7591) as `croffle` with
   the callback URL, the `authorization_code` and `refresh_token`
   grants, `code` responses, the token endpoint authentication method
   `none`, and the scope; a returned `client_secret` is discarded, and
   a server with neither is `invalid`. The scope is the one typed in
   Settings, else the `401` challenge's, else the resource's
   `scopes_supported`, else none (at most 1024 bytes of RFC 6749 scope
   tokens).

5. **Starting and finishing.** `POST /api/mcp/oauth`
   `{"op":"start","id","client_id"?,"scope"?}` runs discovery and
   answers `{"url"}`, the authorization URL, which the app opens in a
   new browser tab. The body is at most 4 KiB; an unknown server ID is
   `invalid`, a start without the key `unavailable`, and a start from
   an origin without a callback URL `forbidden`; discovery faults pass
   through (`invalid`, `forbidden`, `limited`, `unavailable`), and the
   provider's error texts are dropped. The engine keeps one sign-in in
   progress per
   server: a new start replaces the earlier one, and `cancel`, a
   disconnect, or the server's removal ends it, so its callback fails.
   The PKCE verifier, a random `state`, and the other flow details stay
   only in the engine's memory for 10 minutes; the database keeps only
   the SHA-256 of `state`, the starting device, and the expiry; an
   engine restart loses the flow. The start also sets one cookie,
   `croffle_mcp_oauth_<id>`, 32 random bytes, `HttpOnly`,
   `SameSite=Lax`, `Path=/api/mcp/oauth/callback`, `Max-Age=600`, and
   `Secure` over `https`, of which only a SHA-256 is kept. The callback
   `GET /api/mcp/oauth/callback?state=…&code=…` (or `error=…`) needs no
   device key, but needs the matching state, cookie, and callback URL,
   the RFC 9207 `iss` when the issuer announces it (and the right one
   whenever present), an active starting device, and the server still
   registered with the same URL. It exchanges the code once and answers
   with a `303` redirect to the fixed page `/mcp/oauth/connected` or,
   for every other outcome, `/mcp/oauth/failed`, so neither code nor
   state stays in the address bar. Those static pages say to close the
   tab and are sent with `no-store`, `no-referrer`, and a
   `default-src 'none'` content security policy. A wrong state or
   cookie leaves the flow waiting; a refusal or denial by the provider
   ends it. A failed sign-in keeps the earlier one. A saved sign-in
   appends the `settings_changed` event `mcp` with the starting device
   as actor. At most 64 sign-ins may be in progress per engine
   (`limited`). A start is bounded by 60 s (its discovery and
   registration by 45 s, the first GET by 10 s), the callback by 60 s,
   and each request to the provider by 15 s and a 128 KiB answer.

6. **Stored only encrypted, and never in PostgreSQL.** A sign-in's
   access token, refresh token, expiry, token endpoint, client ID, and
   resource are one file on the `ai-profiles` volume:
   `<CROFFLE_AI_HOME>/mcp-oauth/<generation>`, the directory `0700`
   and the file `0600`, written to a private temporary file and renamed
   into place. The file is AES-256-GCM (aws-lc-rs) under
   `CROFFLE_MCP_OAUTH_KEY` with a fresh random 96-bit nonce, and its
   associated data binds it to the server's ID and URL and the
   generation, so a file cannot be moved to another server. Plaintext
   exists only in memory that is cleared after use. Migration `0033`
   adds only metadata: `croffle.mcp_oauth_grants` (server ID, the
   generation, `connected` or `reconnect`, and the update time) and
   `croffle.mcp_oauth_pending` (server ID, the SHA-256 of `state`, the
   starting device, and the expiry). The generation, 64 random hex
   characters, is new at every sign-in and stays across refreshes. No
   token, code, `state`, verifier, or cookie is stored in any column,
   event, or log, in line with
   [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md).

7. **Using and refreshing the token.** On every request of an MCP
   session to the registered URL (the handshake, the operation, any
   stream resume, and the closing `DELETE`) the engine sends
   `Authorization: Bearer <access token>`, and only there: never to
   another URL, through a redirect or a proxy, to a CLI, to the model,
   in an event, or in a log. A token is loaded only after the turn,
   device, and assignment checks. Sixty seconds before it expires the
   engine refreshes it once per server at a time at the token endpoint
   it saved (no new discovery), with the client ID and the `resource`;
   a new refresh token replaces the old one, and an omitted one keeps
   it. When a refresh fails for a passing reason the current token is
   used until it expires, then calls are `unavailable`. An HTTP `401`
   to a request with a token is `unauthorized` and is never retried or
   replayed: the engine marks exactly that token expired, so the next
   request refreshes or, without a refresh token, needs a new sign-in.
   A `403`, `insufficient_scope` included, stays `unauthorized` as for
   any server and keeps the token. Text in a server's answer that
   contains the exact access token is replaced by
   `[withheld: credential-shaped text]`.

8. **Approvals follow the sign-in.** A `/mcp call` reads the
   sign-in's generation before any approval. With a sign-in, a manual
   approval's text adds the line `auth: OAuth (the connected account)`;
   without one it is unchanged. If the sign-in was added, replaced, or
   removed since then, the call is `forbidden`; this is checked before
   connecting, again after a refresh before the handshake, and right
   before `tools/list` or `tools/call`, together with the checks of
   [0062](0062-mcp-servers-assigned-to-bots.md) item 9.

9. **Status.** `GET /api/mcp/oauth` (an active device key, node keys
   `forbidden`) answers
   `{"enabled","redirect_uri","servers":[{"id","status","pending","outcome"}]}`
   for every registered server: `enabled` says the key is set,
   `redirect_uri` is the callback URL or `null`, `status` is `none`
   (anonymous), `connected`, or `reconnect` (a sign-in exists but cannot
   be used: the provider refused the refresh, the token expired or was
   rejected without a refresh token, or the file is missing or cannot
   be opened with the key), and `pending` and `outcome` (`connected`,
   `failed`, or `null`, for 10 minutes after a flow ends) are shown
   only to the device that started the flow. A server in `reconnect` is
   never used without its sign-in: its calls fail `unauthorized` until
   it is signed in again or disconnected.

10. **Disconnect, reconnect, and removal.**
    `{"op":"cancel","id"}` ends a sign-in in progress;
    `{"op":"disconnect","id"}` deletes the server's sign-in metadata
    and any flow in one transaction and its file after the commit, so
    the server is anonymous again, and appends the `settings_changed`
    event `mcp` when a sign-in was removed; both answer `{"ok":true}`,
    also when there was nothing to end. Signing in again replaces a
    sign-in only once the new one succeeds. Removing a server deletes
    its sign-in and flow in the same transaction as the registry change.
    A file left behind by a crash is never used, since no row names it;
    it is deleted the first time the status is read at least 15 minutes
    later. croffle
    does not call the provider's revocation endpoint (RFC 7009):
    tokens it forgets stay valid at the provider until they expire or
    the user revokes the access there. Revoking a device ends the flows
    it started but not the sign-ins it made.

11. **Endpoints.** The server's URL and every URL taken from its
    metadata (resource metadata, issuer metadata, registration, token,
    and authorization endpoints) follow the rules of
    [0062](0062-mcp-servers-assigned-to-bots.md) item 6: no query,
    fragment, user information, or credential-shaped text, at most
    1024 bytes, `https` with every resolved address public and pinned,
    no redirects or proxies. An exact URL listed in
    `CROFFLE_MCP_ENDPOINTS` may also be `https` on any unicast address,
    or `http` with the host `localhost` or a loopback IP literal
    resolving to loopback only, for local tests with a mock provider;
    each such URL must be listed exactly. A sign-in on a server URL that
    is not `https` is used only under that same rule. The engine never
    contacts the authorization endpoint itself.

12. **Settings → Connections → MCP servers.** Each server gets a
    "Sign-in" button and a status line ("Signing in…", "Signed in",
    "Sign-in expired. Reconnect needed.", or "Sign-in did not finish";
    nothing without a sign-in). Its panel explains that one sign-in
    serves every bot with access and offers an optional "Client ID"
    (public clients only, no client secret; empty to register croffle
    with the provider), optional "Scopes", the "Callback URL" to allow
    at the provider when using an own client ID, and "Start sign-in";
    the provider's page opens in a new tab through "Continue to
    <host>", with "Cancel sign-in" and "Start again", and the page
    follows the flow by itself until it ends. A signed-in server offers
    "Sign in again" and "Disconnect", which asks first. Without the key,
    from an origin without a callback URL, or in the native app window,
    the panel says why sign-in is unavailable. Other devices refresh on
    the `settings_changed` event `mcp`.

## Alternatives considered

- Sealed tokens in PostgreSQL under the key: not chosen; it would break
  the owner's hard rule of
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md), which
  stays.
- Pasting an access token or an API key, or a custom header per
  server: not chosen; the owner asked for OAuth, a pasted secret would
  pass through the app and the request body, and it could not be
  refreshed.
- Confidential clients with a client secret typed in Settings: not
  chosen; it would be another long-lived secret entered on a device.
  The MCP authorization specification requires PKCE and describes
  dynamic registration, so a public client can sign in without one.
- One sign-in per bot or per device: not chosen; assignment already
  decides which bots may use a server, and one sign-in per server keeps
  that the only boundary.
- Letting the CLIs do MCP OAuth themselves: not chosen for the same
  reasons as their MCP configuration in
  [0062](0062-mcp-servers-assigned-to-bots.md).
- A callback on the device (a loopback redirect to the app) instead of
  the engine: not chosen; the engine is the OAuth client and holds the
  verifier, and the code must reach it without passing through a page
  script.
- Calling the provider's revocation endpoint on disconnect: not chosen
  for now; disconnect must work also when the provider cannot be
  reached, and a provider need not offer revocation.

## Consequences

- MCP servers that require OAuth can be used once a device signs in,
  and every bot with access then acts with that account's rights at
  the server: the boundary between bots is still only the assignment
  and each bot's "Commands and files" approval.
- An operator who wants sign-in must generate, keep, and back up a key
  outside the engine's volume; losing or changing it means signing in
  to every server again. A copy of the `ai-profiles` volume alone does
  not reveal tokens, but one together with the key does.
- Sign-in needs the app on `https` through Caddy (for example the
  `https` profile) or on `http://localhost`; a plain-HTTP address on
  the LAN cannot sign in.
- A local mock provider needs each of its URLs listed exactly in
  `CROFFLE_MCP_ENDPOINTS`.
- Disconnect forgets the tokens only on the engine; the access stays
  granted at the provider until it expires or is revoked there.
- A failed call after a `401` is not retried, so the agent or the user
  sees one `unauthorized` and the next call refreshes.
- Not yet verified: a real authorization server or MCP server that
  needs OAuth, dynamic client registration with a real provider, a real
  Codex or Claude Code turn calling a signed-in server, and the page on
  a phone.

## Open questions

- Whether this ADR is accepted, and whether the flow, discovery,
  storage, limits, and layout stay as drafted.
- Key rotation without signing in again, and whether a missing or
  malformed key should stop the engine instead.
- Revoking tokens at the provider on disconnect, and confidential
  clients or other grant types if a server needs them.
- Showing which account a server is signed in as, and per-bot sign-ins
  if ever wanted.
