# 0134 — Sign in to MCP servers from the app window

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- Owner direction, 2026-12-24 (summarized from Korean): the card with which
  the AI asks to start a sign-in to an MCP server is badly designed, and its
  bare ID says nothing. The owner also pointed out that an app can run a
  local server of its own and pass the sign-in on.
- Drafted for this change and not approved by the owner: everything else
  below, namely what the card shows, the native commands, the header, the
  callback route, the checks, the time limits, and the wording.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Amends, in part:
  - [0068](0068-oauth-sign-in-for-mcp-servers.md) items 3 and 5: a sign-in
    started by the native shell has a callback URL on the user's own
    device; item 12: Settings offers the sign-in in the app window too. Its
    rejected alternative "a callback on the device" now holds for browsers
    only; the engine stays the OAuth client, and no page script sees the
    code;
  - [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6: the
    shell gets two more commands, `mcp_sign_in` and `cancel_mcp_sign_in`;
  - [0095](0095-composio-pages-from-the-app-window.md): signing in to an
    MCP server no longer needs a web browser with croffle open in it, which
    answers its open question on these pages. `open_composio` is unchanged;
  - [0104](0104-the-ai-manages-croffle-itself.md): only how the approval
    card of a sign-in start looks, and that in the app window one tap both
    approves it and opens the provider's page. Every request still asks.
- The texts of these ADRs are not rewritten beyond a note.
- Note (2026-12-24, after a user report about phones; drafted, not approved
  by the owner): in windows narrower than 48rem the buttons of item 1 are
  "Deny", "Approve", and an icon, "Request details", that opens the exact
  request in a sheet from the bottom. "Request" on a decided card, and the
  exact request on the other cards of
  [0104](0104-the-ai-manages-croffle-itself.md), open in such a sheet too.
  What a card shows without it, and what approving does, are unchanged.

## Context

A sign-in to an MCP server
([0068](0068-oauth-sign-in-for-mcp-servers.md)) ends with the provider
sending the browser back to a callback URL. The engine accepted only its own
`https` address or a loopback address for that. The usual home setup, an app
window and an engine at `http://<LAN_IP>:8080`, has neither, and the app
window could not open the provider's page either. The user was sent to
another browser and another address.

When a bot asked for the sign-in with `/manage`, the approval card showed a
general warning, the ID of the registered server, and the raw request. The
ID is the one the engine made when the server was added. It is right, but
nobody can tell from it which server is meant.

Forces:

- Providers accept `http` as a callback only for a loopback address, and
  native apps commonly use one with a port of their own choosing (RFC 8252).
- The shell trusts the engine's page with little on purpose. Over plain HTTP
  someone on the network can change that page
  ([0095](0095-composio-pages-from-the-app-window.md)).
- Tokens, the PKCE verifier, and discovery belong to the engine.

## Decision

1. **The card names what it signs in to.** The approval card of
   `change_mcp_oauth` with `op` `start` asks "Sign in to <server>?" with the
   name and address under which the server is registered, says that every bot
   with access shares the sign-in, and has "Details", "Deny", and "Approve &
   sign in". "Details" shows the exact request, with the registered server's
   ID. A client ID or scope in the request and a warning about hidden
   characters show without it. In the app window the card, like the sign-in
   in Settings, also carries the usual note when the engine is reached over
   plain HTTP. The app reads the name from the engine's list by exact
   ID. If it is not there, the card says so in general words and shows the
   ID; it never guesses a name or takes one from the bot. The cards of other
   requests do not change.

2. **The app takes the callback, the engine does the rest.** In the native
   shell, the sign-in returns to a small listener of the app on the same
   device. It hands the provider's answer to the engine that started the
   sign-in. The engine remains the OAuth client: it does discovery,
   registration, PKCE, the code exchange, and storage as before, and the app
   never gets a token. This is no general proxy: the listener serves one
   sign-in, on `127.0.0.1` only, and forwards one callback to one fixed
   route.

3. **Two native commands.** Both have the guard of the other commands: only
   the main window showing the open engine's origin may call them.

   | Command | Takes | Does |
   |---|---|---|
   | `mcp_sign_in` | `{"request":{"id","approval_id"?,"client_id"?,"scope"?}}` | starts the sign-in and opens the provider's page in the system's browser, on iOS in the system's Safari view over the app |
   | `cancel_mcp_sign_in` | `{"id"}` | closes the app's listener for that server |

   With `approval_id`, a positive decimal number as text, only `id` may be
   sent with it: the call approves that one request with
   `POST /api/manage`. Without it, the call is `POST /api/mcp/oauth` with
   `op` `start`. The command answers nothing on success and only a code on
   failure: `forbidden`, `unauthorized`, `invalid`, `limited`, `conflict`,
   `unavailable`, or `not_found`, or `open_failed` when the sign-in started
   but the browser did not open. The page neither passes in nor gets back an
   address, a code, a cookie, or a token.

4. **A port, never an address.** The app first binds a free port on
   `127.0.0.1`, then starts the sign-in with the header
   `X-Croffle-Mcp-Port: <port>` (decimal, 1024 to 65535). Only from this
   header does the engine derive
   `http://127.0.0.1:<port>/api/mcp/oauth/callback`; host and path are fixed.
   The bot cannot set it, and it is no field of a `/manage` request. A start
   with this header that carries `Origin` or `Sec-Fetch-Site`, as a browser
   sends them, is refused, so that no web page can start one.

5. **The app checks before it opens.** It opens the address from the engine
   only if it is a well-formed `https` address with a `state`, PKCE `S256`, and
   exactly the callback URL of its own listener, and if the engine set the
   flow's cookie. It cannot check that the page is the right provider's. A
   local test provider over `http` works only from a browser.

6. **One callback, one route back.** The listener takes one `GET` on the
   callback path with the expected `Host` and `state` and refuses everything
   else. The app then sends `POST /api/mcp/oauth/callback` to the engine,
   without a query, with
   - the body `{"query":"<raw query without ?>"}` as JSON,
   - the same `X-Croffle-Mcp-Port`,
   - the key of the device that started the sign-in, and
   - the flow's cookie, which only the app has kept.

   The engine refuses a request with `Origin` or `Sec-Fetch-Site`, and needs
   the starting device, the cookie, the port, the `state`, and everything
   else that 0068 item 5 asks for. It answers `{"ok":true}` only after a
   successful exchange. The app follows no redirect and uses no proxy here,
   and logs none of these values. It then sends the browser on to a fixed
   local page, `/connected` or `/failed`, so that neither code nor `state`
   stays in the address. That page is served once, for at most 10 seconds.

7. **The two kinds do not mix.** A sign-in started by the app cannot be
   finished through the `GET` callback of a browser, nor one from a browser
   through the `POST`, even if both use a loopback address.

8. **It ends with its reason.** The listener closes after its callback and
   the page that follows, on cancel, when a new sign-in for the server
   replaces it, when the app leaves that engine, when it saves or forgets a
   device key, and otherwise after 10 minutes. An answer that comes later
   goes to no engine. The page learns the outcome as before, by asking the
   engine.

9. **Browsers and older app windows stay as they are.** A browser uses the
   engine's callback URL under the rules of 0068. A shell with these
   commands marks the page with `data-croffle-mcp="true"` before its scripts
   run, except on Android, which cannot store a device key. Without that
   mark, an app window says to update the app or to use a
   web browser, in Settings and in the card. There "Approve & sign in" is
   disabled, so that the approval is not used up for nothing, while "Deny"
   still works; the request can be approved in a browser instead. The app
   therefore has to be built and installed again once.

10. **A person signs in.** The provider's page opens only after a person
    presses the button in the card or in Settings. The bot can ask, but not
    approve, choose the port, or see the address
    ([0104](0104-the-ai-manages-croffle-itself.md) items 4 and 5).

## Alternatives considered

- Keeping the message that points to a web browser: not chosen; on a plain
  HTTP LAN address that browser could not sign in either.
- A callback to the engine's LAN address: not chosen; most providers refuse
  `http` outside loopback, and the code would arrive over the LAN without
  the device key and the app's cookie.
- A general local proxy to the engine: not chosen; any program on the device
  could then use it to reach the engine.
- A custom scheme such as `croffle://`: not chosen; another app can claim
  it, and many providers accept only `https` and loopback addresses.
- The app as the OAuth client: not chosen; tokens would be on the device and
  would have to move to the engine that uses them.
- Showing the provider's page in the app's own web view: not chosen for the
  reasons in [0095](0095-composio-pages-from-the-app-window.md); there would
  be no address bar to check. The Safari view on iOS is the system's, and
  the app cannot read what is in it.
- Opening the Safari app on iOS: not chosen; iOS suspends croffle soon after
  another app comes to the front, and its listener would not answer.
- Apple's `ASWebAuthenticationSession` for iPhone: not evaluated in depth.
  It returns to a custom scheme or an `https` address, not to a loopback
  port.

## Consequences

- An app window can sign in although the engine is reached over plain HTTP
  on the LAN, without a second browser and a second address.
- **Plain HTTP stays unprotected.** Between app and engine the device key,
  the flow's cookie, and the provider's code cross the network in clear, as
  the device key does on every request. The loopback address protects only
  the way from the browser to the app. Someone on that network can also
  change the page or the address that the engine returns, so that a wrong
  sign-in page opens. The verifier and the tokens do not cross this
  connection. HTTPS is still the advice.
- The shell has one more thing that script on the engine's page can trigger:
  it cannot tell a press from a script. Changed script could open a
  provider's page unasked. It cannot choose the address or read the answer.
- A program on the same device can reach the listener while it is open. It
  would need the `state` to have anything forwarded.
- An own client ID needs a provider that accepts a loopback callback with
  any port, since the port changes every time. Without one the engine
  registers each sign-in with its exact address.
- After `open_failed` the approval is used up. The sign-in can be cancelled
  and started again in Settings, or the bot asks again.
- **iPhone is uncertain.** The Safari view keeps croffle in front, and the
  user closes it by hand at the end. Switching to another app or locking the
  phone can still suspend croffle, and a suspended app does not answer its
  listener. None of this was tried on a real iPhone.
- Android has no key store
  ([0018](0018-m4-app-client-shell-and-device-credentials.md)), so its app
  cannot pair and cannot sign in.
- Not verified: a real provider or authorization server, and an installed
  app on macOS, Windows, Linux, or iOS.

## Open questions

- Whether this ADR is accepted.
- Whether the callback reaches the app on a real iPhone, also after an
  interruption, and what to use there if it does not.
- Whether common providers accept a loopback address with a changing port
  for an own client ID.
- Whether the same way should serve other sign-ins that return to croffle.
- See also [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
