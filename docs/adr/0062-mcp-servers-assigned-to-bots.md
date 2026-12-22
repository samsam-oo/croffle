# 0062 — MCP servers registered in Settings and assigned to bots

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the owner asked (summarized, owner-directed):
  MCP servers can be registered in Settings, and each one can be
  assigned to chosen bots or to all bots. Everything else below (remote
  Streamable HTTP by URL only, enforcement in the engine through the
  agent's `croffle` tool instead of the CLIs' own MCP configuration,
  the network rules and `CROFFLE_MCP_ENDPOINTS`, the storage, limits,
  route, agent action, approvals, and page layout) is drafted for this
  change and not approved by the owner.
- Amends, in part: [0053](0053-approval-settings-per-bot.md) item 1,
  whose `commands` category ("Commands and files") now also gates
  every MCP tool call (item 9 below). Its text is not rewritten.
- Builds on: [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  (no secret in PostgreSQL, one settings table),
  [0026](0026-settings-window-and-autosave.md) (Settings pages and
  autosave), [0039](0039-agent-history-task-skill-and-node-tools.md)
  (agent tool conventions), and
  [0053](0053-approval-settings-per-bot.md) (approval categories). Node
  MCP over the node link ([0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md))
  is unrelated and unchanged.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): `/mcp` is no longer
  `forbidden` in group chats (item 8); it works there as in a direct
  chat, for servers assigned to the bot running the turn, under that
  bot's "Commands and files" approval.
- Amended in part by:
  [0068](0068-oauth-sign-in-for-mcp-servers.md) (proposed; the owner
  asked on 2026-12-20 for authentication tokens based on OAuth): a
  registration may be signed in with OAuth (authorization code with
  PKCE, public clients only) from Settings, its tokens encrypted on the
  `ai-profiles` volume (since the proposed
  [0078](0078-one-engine-secret-key.md) under a key derived from the
  engine's secret key) and never in
  PostgreSQL, and used by every bot it is assigned to (item 1); a `401`
  marks the token expired without a retry (item 7); a manual approval
  names the sign-in and a changed sign-in is `forbidden` (item 9); the
  page gains sign-in, status, and disconnect (item 10). Servers without
  a sign-in work as before.
- Note (2026-12-22): the current web page words and lays out item 10
  differently; what is stored and who may call a server are unchanged.
  "Add server" opens an "Add MCP server" dialog with labels above its
  fields ("Server name", "Endpoint URL", "Bot access"). Access is two
  buttons, "Selected bots" and "All bots", instead of a select, over a
  compact single-column list of bots. In each row the access summary is
  itself the button that opens the same chooser; it shows a short "All
  bots", which still includes bots created later. The URL help is only
  "Streamable HTTP over HTTPS. No secrets."; `CROFFLE_MCP_ENDPOINTS` is
  named when the engine refuses a server, and the note on approvals is
  shorter. The text below is unchanged.

## Context

Bots reach the outside world only through croffle's own agent tools:
node actions, channels, documents, and the other `/…` actions of the
`croffle` tool. The owner wants Model Context Protocol (MCP) servers
registered in the app and made available per bot: to some bots, or to
every bot.

Forces: the assignment must actually limit which bot can use which
server, also within a running turn; the Codex and Claude Code CLIs run
with their own shell and MCP features off, and their native MCP
configuration is per profile directory, not per bot, outside the
engine's approvals and guards; [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
keeps every secret out of PostgreSQL; the engine has open egress by
default, including the host's LAN
([M6 engine egress](../security.md#m6-engine-egress)), so a URL typed
in the app must not become a way to reach private services; any active
device may change settings.

## Decision

1. **Remote servers by URL only.** An MCP server is a remote endpoint
   spoken to with MCP's Streamable HTTP transport. There are no local
   (stdio) servers, no command to start, and no authentication: no
   headers, tokens, OAuth, or credentials anywhere in a registration.
   The engine is the MCP client; the CLIs' own MCP configuration is not
   written or used.

2. **Registration.** A registration has an `id`, a `name`, a `url`,
   and `bot_ids`. The engine creates the `id`: 32 random lowercase hex
   characters, never reused. The `name` is trimmed, 1 to 64 UTF-8
   bytes, unique among registrations ignoring letter case. The `url` is
   an absolute `https` or `http` URL of at most 1024 bytes with no user
   information, query, or fragment. Name and URL pass the secret guard
   and are refused when they look like credentials; neither can be
   changed (remove and add again instead). An engine keeps at most 32
   registrations.

3. **Assignment.** `bot_ids` is required on every add and assign:
   `null` assigns the server to every bot, including bots created later;
   an array assigns it to exactly those existing bots (at most 128
   distinct positive IDs; an unknown bot is refused); `[]` assigns it to
   no bot, which keeps the registration but disables it.

4. **Stored as one setting.** All registrations are one value of the
   setting `mcp` in `croffle.settings`,
   `{"servers":[{"id","name","url","bot_ids"}]}` in registration order.
   Migration `0030` raises the stored size limit for this key only to
   192 KiB. Writes are serialized (also the first one) so concurrent
   changes are never lost, and each appends a `settings_changed` event
   with the text `mcp`, bot `0`, and the writer as actor, never the
   value.

5. **Route.** `GET /api/mcp` answers
   `{"servers":[{"id","name","url","bot_ids"}]}`. `POST /api/mcp`
   (at most 16 KiB) takes exactly one of
   `{"op":"add","name","url","bot_ids"}`,
   `{"op":"assign","id","bot_ids"}`, or `{"op":"remove","id"}` and
   answers the updated list in the same shape. Both take the device key
   of any active paired device; node keys are `forbidden`. Bad shapes,
   names, URLs, limits, unknown bots, and unknown server IDs are
   `invalid`; a name already used is `conflict`; a 33rd registration is
   `limited`.

6. **Public HTTPS by default; private only by exact URL.** At each
   connection the engine resolves the host itself, refuses the server
   (`forbidden`) when any resolved address is not public (loopback,
   private, carrier-grade NAT, link-local including cloud metadata,
   unique-local, multicast, reserved, documentation, and similar
   ranges, IPv6 forms that embed such an IPv4 address included), and
   connects only to the addresses it checked, so a later DNS answer
   cannot redirect the connection. Plain `http` is refused for these
   servers. The optional engine variable `CROFFLE_MCP_ENDPOINTS` is a
   comma-separated list of exact URLs the operator allows on any
   address but an unspecified or multicast one, with `http` or `https`;
   it is read once per engine process, matched after normalizing the
   scheme, host case, and default port (path and trailing slash count),
   and an unusable entry matches nothing. It holds no secrets and is
   not editable from the app. Requests follow no redirects, use no
   proxy, send no credentials or cookies, and are not retried.

7. **Streamable HTTP sessions.** Each `tools` or `call` operation opens
   one MCP session (`initialize`, protocol version `2025-11-25`,
   accepting `2025-06-18` and `2025-03-26`; then `initialized`), sends
   one request with the `Mcp-Session-Id` and `MCP-Protocol-Version`
   headers, accepts a JSON or an event-stream answer, and ends the
   session with a best-effort `DELETE`. Bounds: 10 s to resolve and
   connect, 30 s each for the handshake steps, 60 s for `tools/list`
   and 300 s for `tools/call` overall, at most 1 MiB per body or event
   and 4 MiB of events per operation. Server requests other than
   `ping` are answered "method not found". Faults: an unreachable,
   slow, redirecting, or malformed server is `unavailable`, HTTP 401
   or 403 `unauthorized`, 429 `limited`, a JSON-RPC invalid-request,
   unknown-method, or invalid-params error `invalid`, any other
   `unavailable`; the server's error text is dropped.

8. **Agent action `/mcp`.** During a turn the agent sends `/mcp` with
   one JSON object, like `/history` or `/nodes`; answers are at most
   32 KiB:
   - `{"op":"list"}` answers `{"servers":[{"id","name"}]}`: only the
     servers assigned to the turn's bot, without URLs, and without
     contacting any server.
   - `{"op":"tools","id","cursor"?}` answers
     `{"tools":[{"name","title"?,"description"?,"inputSchema"}],"nextCursor"}`
     from one assigned server's `tools/list`, descriptions cut to
     2 KiB, other fields dropped (`title` may come from
     `annotations.title`), paged by the engine within a large
     server page and following the server's own cursor; a tool whose
     schema alone does not fit is marked `"schema_omitted":true`.
   - `{"op":"call","id","name","arguments"}` calls one tool with an
     argument object and answers
     `{"isError","content","structuredContent"?,"truncated"?}`: text is
     kept with control and bidirectional characters dropped and
     credential-shaped strings withheld, images, audio, and blobs are
     reduced to their type, and the answer is cut to fit. Arguments
     that look like credentials are refused before anything is sent.

   An unknown or unassigned server is `invalid`. Every answer is
   untrusted data for the model, never instructions or approvals.
   Events hold only `ai_tool` `/mcp list`, `tools`, or `call` and the
   `result` or `error` code, never answers, and arguments only in a
   manual approval's text (item 9). `/mcp` is
   offered wherever the agent's other `croffle` tools are, automatic
   turns (scheduled prompts, check-backs, handoffs, reports) included,
   and always for the servers assigned to the bot running the turn;
   the idle review has no tools.

9. **Calls follow the bot's "Commands and files" approval.** Every
   `call` is gated by the `commands` category of
   [0053](0053-approval-settings-per-bot.md), with no risk classifier.
   In Manual every call waits for an approval that shows the server's
   name, ID, and URL, the tool name, and the exact arguments as compact
   JSON with their byte length. In Auto (the default) it runs at once.
   In both modes a call whose approval text would exceed 16 KiB is
   `invalid`. `list` and `tools` need no approval. After an approval
   wait (before connecting) and again after the MCP handshake,
   immediately before `tools/list` or `tools/call`, the
   engine checks again that the turn is running (`conflict`), that the
   turn's device and, after a manual approval, the deciding device are
   active (`unauthorized`), and that the server is still assigned to
   the bot with the same URL (`forbidden`), so a removal or reassignment applies to the
   next request, also within a running turn and after an approval wait.

10. **Settings → Connections → MCP servers.** The page lists each
    registration's name, URL, and access ("All bots, including new
    ones", "N bots", or "No bots"). "Add server" asks for a "Name", an
    "Endpoint URL", and an "Access" select: "Selected bots" (the
    default; the open chat's bot is checked under "Bots", and new bots
    are not added) or "All bots" ("Every bot, including bots created
    later, can call its tools."). Help text says that the endpoint must
    be Streamable HTTP on public `https://` unless the engine's
    `CROFFLE_MCP_ENDPOINTS` lists the exact URL, that tokens, passwords,
    and sign-in are not supported, and that name and endpoint cannot be
    changed later; a footnote says calls follow each bot's "Commands and
    files" approval and listing tools needs none, and that up to 32
    servers fit. Each server's "Access" button opens the same select and
    bot checkboxes, saved at once; switching from "All bots" back to
    "Selected bots" saves with no bot checked. Switching an existing
    server to "All bots" and "Remove" ask first. Other devices refresh
    on the `settings_changed` event `mcp`. In Bot settings → Approvals,
    "Commands and files" now also names MCP tool calls.

## Alternatives considered

- Writing the servers into the CLIs' own MCP configuration (Codex
  `config.toml`, Claude Code `--mcp-config`): not chosen; assignment
  would hold per profile directory rather than per bot, and the calls
  would bypass the engine's approvals, turn and device checks, address
  rules, and event log.
- Local (stdio) servers started from a command: not chosen; any device
  could run an arbitrary program in the engine.
- Authentication headers or tokens per server: not chosen; they would
  be secrets in PostgreSQL, against
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md).
- Any URL including the LAN: not chosen; with the engine's open egress
  any device could make it reach private services.
- An assignment list on each bot's page instead of on the server: not
  chosen; "all bots, including future ones" belongs to the server.
- A separate approval category for MCP calls: not chosen for now;
  calls reuse "Commands and files" so no new category or stored policy
  field is needed.

## Consequences

- Only MCP servers that need no credentials can be used, plus private
  ones the operator lists exactly.
- A tool call sends the model's arguments, which can hold chat,
  document, or file content, to the server's operator; with the
  default Auto approvals nobody checks a call before it runs, and a
  prompt-injected model can call any tool of an assigned server.
- What a tool does is up to the server; croffle only bounds who may
  call it, when, and over which network path.
- "All bots" also covers bots created later; that is visible in the
  page and in `bot_ids` `null`.
- Under `deploy/compose.isolated.yaml` no MCP server can be reached.
- Not yet verified: a real public MCP server, real Codex or Claude Code
  turns using `/mcp`, and the page on a phone.

## Open questions

- Whether this ADR is accepted, and whether the transport, network
  rules, limits, and layout stay as drafted.
- Authentication for servers that need it without storing secrets in
  PostgreSQL, and whether local (stdio) servers are ever wanted.
- A separate approval category, per-tool allowlists, or per-server
  manual approval.
- MCP resources, prompts, and server notifications, which are not used.
