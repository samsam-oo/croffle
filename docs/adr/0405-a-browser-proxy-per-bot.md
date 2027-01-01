# 0405 — A browser proxy per bot

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner
- Owner direction in chat, 2027-01-01 (summarized from Korean): let every bot
  have a different proxy for its browser, set in the app.
- Drafted details, not individually owner-approved: everything below, among it
  the formats, the relay for proxies with a sign-in and when a change applies.
- Extends [0079](0079-browser-for-bots-on-a-node.md).

## Context

Every bot has a browser process and profile of its own, on the default browser
service and on a node. All of them reached sites from the same address. The
environment of the browser is cleared, so `HTTP_PROXY` of the container or
computer never applied.

What Chromium 156 and agent-browser 0.45.0 do was measured with local test
proxies:

- Chromium takes `http`, `https` and `socks5` proxies. It takes no credentials
  for any of them, and `socks5` with a sign-in does not work at all.
- agent-browser can answer a proxy's request for a sign-in, but it answers
  **every** request with it: a page that asked for a password got the proxy's
  user name and password.
- With a proxy, Chromium no longer looks up names itself. Its own rule keeps
  loopback and link-local addresses away from the proxy, where croffle's
  existing rules refuse them, but `0.0.0.0` and `[::]` went to the proxy.
- WebRTC sent UDP directly, past the proxy. The command-line switches for it had
  no effect; the preference in the profile did.

## Decision

1. **One proxy per bot**, in Settings, Bot settings: an address with its port,
   and optionally a user name and password. Empty means a direct connection. It
   applies to the bot's browser wherever that runs, and to nothing else: not to
   the engine, AI accounts, channels, MCP servers or commands.
2. **Formats.** `http://`, `https://` and `socks5://`. A sign-in only for the
   first two; `socks5` with one is refused when saving. So are addresses of the
   computer itself: loopback, link-local and unspecified. A private LAN address
   is allowed, as it is for pages.
3. **The password** is sealed in a file like the keys of integrations, bound to
   the bot and to the proxy's address. No answer, event or log contains it. It
   has to be entered again when the address or user name changes, so that it
   never goes to another proxy. The engine sends it with each call to the browser
   service, over the private socket, or to the node, over its link.
4. **A relay for the sign-in.** For a proxy with a sign-in, the browser service or
   node listens on a loopback port and adds the sign-in to what Chromium sends.
   Neither Chromium nor agent-browser ever gets it.
5. **Never around the proxy.** With a proxy, Chromium can reach only the proxy's
   address: every other direct connection finds no address, and WebRTC is limited
   to what goes through the proxy. When the proxy fails, the page does not open. If
   the password cannot be read, nothing is sent to the browser. A browser
   service or node from before this change refuses the call.
6. **From the next start.** A change applies when the bot's browser starts the
   next time. A running one keeps its proxy until it closes, 10 minutes after its
   last use or after its live view ended, so that a bot does not lose its page in
   the middle of its work.
7. **No new table.** Three columns of `croffle.bot_records`, migration `0206`.

## Alternatives considered

- **agent-browser's proxy sign-in.** Rejected: it gives the password to sites.
- **Answering only the proxy's requests over Chromium's debugger.** Not chosen: it
  pauses every request of every page, frame and worker.
- **The relay for every proxy,** also for `socks5` with a sign-in. Not chosen: more
  code in the path of traffic that Chromium handles itself. It is the way to add
  that format if it is needed.
- **Restarting the browser at once.** Not chosen: the bot would lose its tabs and
  what it had filled in.

## Consequences

- The engine, web client and browser service have to be updated, and every node
  whose browser a bot with a proxy uses. Bots without a proxy go on working with
  older ones.
- The proxy's operator sees which sites the bot opens, and everything on plain
  `http` pages.
- A proxy reaches what its own network reaches. croffle cannot keep a name or a
  private address from leading there, just as it cannot for pages without one.
- The proxy's name is looked up once per start of the browser.
- Other programs on a node's computer can use the relay's port while the browser
  runs, as they can use Chromium's debugger port.
- Sites that need WebRTC over UDP do not work with a proxy.

## Open questions

- Whether a change should be able to restart a running browser.
- Whether `socks5` with a sign-in is needed.
