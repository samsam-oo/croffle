# 0077 — External AI apps connect to one bot through OAuth

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean):
  - AI apps outside croffle, such as a coding agent, can talk to a croffle
    bot, tell it things, and ask it things;
  - they connect through OAuth, not with a pairing token of their own;
  - there is exactly one address, `/mcp`, and the user chooses the bot
    while approving the connection. Separate addresses per bot were
    offered and declined.
- Drafted for this change and not approved by the owner: everything else
  below, namely the permissions, tools, limits, lifetimes, storage,
  routes, and labels. The owner said to start building; that accepts none
  of these details.
- Builds on: [0007](0007-pairing-and-authentication.md) (paired devices),
  [0012](0012-security-principles.md), and
  [0015](0015-local-network-transport-and-ingress.md) (who can reach the
  engine).
- Superseded in part by: [0093](0093-connected-apps-read-the-bots-live-knowledge.md)
  (proposed; its direction owner-directed 2026-12-22), only for what
  `knowledge:read` covers in items 3 and 4 and for editing the external
  profile and notes in item 5: with that permission an app reaches the
  bot's current MEMORY and knowledge documents, not only shared notes.
  It also answers the open question on sharing existing documents. The
  text below is unchanged.
- Superseded in part by: [0098](0098-connected-apps-chat-with-the-bot.md)
  (proposed; its direction owner-directed 2026-12-22), for `ask` only: item
  4, what item 3 keeps out of its reach, and the alternative "`ask` as a
  normal chat turn", which is now chosen. An app allowed to chat gets the
  bot's ordinary direct chat with its context and tools. Items 1, 2, 5,
  and 6 stay for everything else. The text below is unchanged.
- Superseded in part by:
  [0112](0112-no-profile-or-notes-for-connected-apps-in-settings.md)
  (proposed; asked for by the user 2026-12-22): item 5, only that the user
  publishes submitted information as a note in the app. The text below is
  unchanged.
- Superseded in part by:
  [0119](0119-no-separate-profile-or-notes-for-connected-apps.md)
  (proposed; directed by the user 2026-12-22): the external profile and
  shared notes in items 3 and 5. `get_profile` returns only the bot's name,
  and the notes became documents. The text below is unchanged.
- Not to be confused with [0062](0062-mcp-servers-assigned-to-bots.md) and
  [0068](0068-oauth-sign-in-for-mcp-servers.md), where croffle is the MCP
  client and signs in elsewhere. Here croffle is the MCP server and the
  authorization server. The two share no tokens, settings, or tables.

## Context

A user who works with several AI apps has to carry context between them by
hand. MCP is what these apps already speak, and its authorization
specification uses OAuth, so an app needs only a URL.

Forces:

- A pairing token makes a full device: every chat, every approval, every
  node. An outside app must get none of that.
- A bot's normal turn is given SOUL, MEMORY, and the USER profile and has
  tools. Answering an outside app from such a turn would leak private
  facts and let its text reach nodes.
- What an outside app writes is untrusted, also when the user trusts the
  app: it may repeat text from a web page or a repository.
- An MCP client may keep only one sign-in per URL.

## Decision

### 1. One address, one bot per connection

The engine serves MCP at `<engine origin>/mcp` for every bot. The URL,
the client registration, and the tool calls carry no bot. The user picks
exactly one bot on the consent screen; the engine stores it with the
**connection**, and neither a token refresh nor a permission change can
switch it. A request that names a bot gains nothing by it.

One bot can have several connections, and one app can hold several where
it supports that. An app that keeps one sign-in per URL has to connect
again to change bots.

### 2. Signing in

OAuth 2.1 authorization code flow with PKCE `S256`, for public clients:

- discovery through `/.well-known/oauth-protected-resource/mcp` (also
  without `/mcp`) and `/.well-known/oauth-authorization-server`;
- dynamic registration at `/oauth/register`. The redirect address is
  `https`, or `http` on `localhost` or a loopback IP address. Custom URL
  schemes, such as `app://callback`, are not supported;
- the redirect address of a sign-in must match a registered one exactly,
  with one exception for native apps that listen on a free port
  ([RFC 8252, section 7.3](https://www.rfc-editor.org/rfc/rfc8252#section-7.3)):
  for `http` on a loopback IP literal (`127.0.0.0/8` or `[::1]`) the port
  may differ. Scheme, host, path, and query may not, and neither
  `localhost` nor `https` addresses get the exception. The code is bound
  to the address of that sign-in, port included, and the token request
  must repeat it exactly;
- `/oauth/authorize` validates the request, including its `resource`, and
  opens the app at `/#connect=<request>`. The fragment is removed from the
  address bar at once;
- only an active paired device can see or answer the request. An unpaired
  browser pairs first and learns no bot names before that;
- the consent screen shows the app's name, marked as unverified, the exact
  redirect address, the bots, and the requested permissions. No bot is
  preselected, not even a single one. Requested permissions start checked
  and can be reduced, never extended. A request lasts 10 minutes;
- `/oauth/token` issues access tokens for 1 hour and refresh tokens that
  change with each use. A refresh token used twice ends the connection,
  which otherwise lasts 90 days from its last refresh.

Tokens are bound to the engine's exact origin and to `/mcp`, and stored
only as hashes. A connection belongs to the device that approved it and
ends when that device is revoked.

### 3. What a connection can do

| Permission | Tools |
|---|---|
| always | `get_profile` |
| `messages:write` | `send_message`, `reply` |
| `messages:read` | `get_inbox` |
| `questions:ask` | `ask` |
| `information:write` | `submit_information` |
| `knowledge:read` | `search_knowledge` |
| `tasks:create` | `request_task` |
| `tasks:read` | `get_task_status` |

`get_profile` returns the bot's **external profile**: a name, a
description, and capabilities written by the user for outside readers.
Without one it is the bot's name alone. `search_knowledge` finds only
**shared notes**, which the user wrote or published for that bot. A
connection reads only its own messages, answers, and tasks.

Nothing else is reachable: no chats or history, SOUL, MEMORY, USER, or
documents, no nodes, tools, or other bots, no approvals, settings, or
device routes.

### 4. Asking the bot

`ask` runs the bot's AI once in a fresh, isolated session without tools.
It is given the question, the external profile, and, only with
`knowledge:read`, shared notes. The answer passes the secret guard, and
the connection and its permissions are checked again before it is
returned. If that check fails, nothing is returned or stored. Two
questions run at once per engine and 30 per connection and hour; a bot
busy in a direct chat refuses, and the app has to ask again. Other limits
are in [security.md](../security.md#implementation-boundaries).

### 5. Nothing happens by itself

Messages, submitted information, and task requests are kept apart from
chats and documents (migrations `0046` and `0047`) and wait under
Settings → Bot settings → the bot → "App inbox". The user reads, answers,
or dismisses them there:

- a task runs nothing. The user does it or has it done, and writes the
  result, or declines;
- submitted information reaches no document and no memory. Published by
  the user, it becomes a shared note;
- the bot does not see any of it in its chats.

The same page shows the address to copy, edits the external profile and
shared notes, narrows a connection's permissions (or restores them up to
what was first approved), sends a message to one connected app, and
disconnects. A disconnect ends its tokens at once and deletes its items.

### 6. Transport and reach

Streamable HTTP with plain JSON answers and no sessions, for MCP
`2025-11-25`, `2025-06-18`, and `2025-03-26`. There is no server stream:
an app learns of a new message only by calling `get_inbox`.

The server works over `https` through the engine's own proxy, or on
`localhost` or a loopback address when the engine itself sees a loopback
client. Plain HTTP from the LAN is refused, and so is
`http://localhost:8080` of the Compose stack, where the engine sees
Docker's gateway address; Compose needs its `https` profile or a site of
the operator's own. Public clients stay behind `CROFFLE_ALLOW_PUBLIC`
([0015](0015-local-network-transport-and-ingress.md)); there is no switch
for this route alone.

## Alternatives considered

- **A pairing token for each outside app.** Not chosen by the owner; it
  would also need a second kind of device with few rights.
- **An address per bot** (`/mcp/bots/<id>`). Offered because one app could
  then hold several bots side by side; the owner chose one address.
- **The bot named in each tool call.** Not chosen: an app could then reach
  bots the user did not pick.
- **`ask` as a normal chat turn.** Not chosen: private context and tools
  would be protected by instructions only.
- **Running task requests automatically, or storing information in the
  bot's documents.** Not chosen: untrusted text would become action or
  memory without anyone looking.

## Consequences

- An app gets a contact point, not an assistant that knows the user. The
  answers of `ask` are as good as the profile and the shared notes.
- `ask` spends the bot's AI account, and the question, profile, and notes
  go to its AI vendor.
- What an app reads leaves croffle for that app and its vendor.
  Disconnecting does not take it back.
- The app's name is its own claim. The redirect address says where the
  sign-in goes, not that the app is honest.
- The device whose browser approves matters: revoking it disconnects the
  apps it approved.
- Cloud apps need a public `https` address, which croffle does not
  provide ([0001](0001-product-scope-and-architecture.md)).

## Open questions

- Whether this ADR is accepted, and whether every requested permission
  should start checked.
- Whether plain HTTP on `localhost` should also work through the Compose
  proxy, as it does for signing in to MCP servers under 0068.
- Whether cloud apps get a narrower way in than `CROFFLE_ALLOW_PUBLIC`.
- Whether a bot may see its connected apps' messages in chat, and under
  which approval.
- Whether new items should show a badge or a notification.
- Whether existing documents can be shared, not only notes.
- Whether several bots in one app need an address of their own after all.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
