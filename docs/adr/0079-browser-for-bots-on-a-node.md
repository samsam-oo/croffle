# 0079 — A browser for each bot on a dedicated node

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the owner asked how OpenMausBot does its browser,
  got a proposal for croffle, and answered to build it that way and to
  provide the browser through Docker Compose (summarized from Korean).
  Owner-approved with it, as direction:
  - Computer Use and the desktop Screen stay as they are, and the browser
    is a separate capability of a node with its own `browser` scope;
  - agent-browser drives Chrome or Chromium; no CDP engine of our own;
  - the AI uses it as `/browser` in the existing `croffle` tool;
  - one session per node and bot, with a persistent profile on the node;
  - frames travel over the existing node link, and no CDP port is opened;
  - the app shows the page live, the user can take control and give it
    back, and the bot does not act meanwhile;
  - Docker Compose provides it.
- Drafted for this change and not approved by the owner: everything else
  below, namely a node of its own instead of the engine container, the
  action and message shapes, limits, waiting and `conflict` rules, the
  approval category, what is logged, the container's settings, and the
  labels.
- Amends, in part:
  - [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) items
    2 to 4: a node MCP tool `browser`, a fourth scope, and an image in the
    `result` that answers it;
  - [0039](0039-agent-history-task-skill-and-node-tools.md): `/nodes`
    also names the scope and tool `browser`;
  - [0053](0053-approval-settings-per-bot.md) item 1: the `computer`
    category also gates `/browser`;
  - [0058](0058-ai-screen-observation-through-cua-driver.md) item 5: a
    `browser` result may carry an image under the same rules;
  - [0071](0071-nodes-in-settings-and-a-floating-screen.md) item 1: when a
    node is approved, every scope but Browser is preselected.
- Superseded in part by: [0082](0082-one-screen-for-computer-and-browser.md)
  (proposed): item 9 (the browser now shows in "Screen", with a switch
  between "Computer" and "Browser", instead of behind a button of its
  own), and the end of item 6 (a browser action that was sent writes an
  `ai_screen` event, so the browser can open on its own, view-only). The
  live view's connection and the rules for control stand.
- Amended in part by:
  [0086](0086-continue-work-in-the-same-window-and-tab.md) (proposed):
  items 4 and 8. The AI's `open` goes back to a tab that already shows
  that address instead of loading it again, and after the user had
  control `open` and `new_tab` also need a new look first.
- Builds on: [0001](0001-product-scope-and-architecture.md) (nodes
  provide the browser and per-bot sessions),
  [0008](0008-screen-control-and-viewing.md) and
  [0071](0071-nodes-in-settings-and-a-floating-screen.md) (the desktop
  screen, unchanged), and [0012](0012-security-principles.md).

## Context

A bot could use the web only as a picture of a desktop: Cua Driver and
coordinates, on a node with a logged-in session. All bots on a node share
that desktop and its sign-ins, a server without a display has none, and
"Take over" does not stop the bot.

OpenMausBot, a methodology reference only, solves this with a separate
browser per bot, driven through page elements and shown live. croffle can
do the same with parts it has: the outbound node link, MCP tools, node
scopes, and images in a `result` frame.

A browser runs hostile pages. It should not share a container with the
engine, which holds the AI logins, or with the database.

## Decision

1. **Scope.** `browser` is scope bit 8, so grants go up to 15 (migration
   `0041`). No node offers it unless `CROFFLE_NODE_SCOPES` lists it, no
   existing grant gains it, and the app leaves it unchecked when a node
   is approved. `GET /api/nodes` adds `effective`, the scopes the node can
   use right now (0 offline), beside the granted `scopes`.
2. **The node.** With an absolute `CROFFLE_AGENT_BROWSER` (the program)
   and `CROFFLE_BROWSER_PROFILES` (the directory), on Linux and macOS, the
   node offers the MCP tool `browser` `{bot_id, action}`. Only the engine
   chooses `bot_id`. Each bot has its own Chromium and profile; its
   actions run one after another, and the browser closes after 10 minutes
   without one while the profile stays. Actions map onto a fixed list of
   agent-browser commands, passed on stdin. Nobody can choose a script, a
   file, a launch option, or a profile. Failures are fixed messages.
3. **Addresses.** Only `http` and `https` URLs without a user name or
   password. The node refuses loopback, link-local, and unspecified
   addresses, also in links and redirects. Other private addresses are
   allowed.
4. **The AI.** During a turn the agent sends `/browser[@<node>]` with one
   JSON object:

   | `type` | Fields |
   |---|---|
   | `open`, `new_tab` | `url` |
   | `snapshot`, `read`, `screenshot`, `tabs` | |
   | `click` | `ref`, such as `@e1` from the latest snapshot |
   | `fill` | `ref`, `text` |
   | `press` | `key` |
   | `scroll` | `delta`, vertical pixels, negative for up |
   | `tab` | `index` from `tabs` |
   | `close_tab`, `back`, `forward`, `reload` | |

   Without `@<node>` the only online node with the scope is used. The
   browser is always that of the bot running the turn, also in a group
   chat. `/browser` typed by a person is ordinary chat.
5. **Approval.** Every action, looking included, falls under the bot's
   "Computer use" category: at once by default, one approval each in
   Manual, bound to the node chosen before asking.
6. **What is recorded.** `ai_tool` holds the node and the action's type
   only (`/browser@3 open`), and the outcome is `Browser action done`,
   `Browser action failed`, or a fault code. An approval shows the action
   without typed text, URL queries and fragments, and path parts that look
   secret. Page text reaches the model with credential-shaped lines
   withheld; a screenshot reaches it unfiltered. No `ai_screen` event is
   written, so the browser never opens on its own.
7. **Live view.** `GET /api/nodes/{id}/browser/{bot}` is a WebSocket with
   the authentication of the screen relay. After the binary `ready` the
   app sends one JSON text message at a time and waits for its answer:

   | Request | Answer |
   |---|---|
   | `frame` | `{"type":"frame","url","tabs":[{"index","title","active"}]}`, then one binary PNG or JPEG |
   | `take`, `release` | `{"type":"ok"}` |
   | `open`, `new_tab`, `tab`, `close_tab`, `back`, `forward`, `reload`, `press`, `scroll`, `pointer` `{x,y}`, `type` `{text}` | `{"type":"ok"}`, only with control |

   A failure answers `{"type":"error","code"}`. The app asks for the next
   picture about 0.3 s after the last one, and for none while its page is
   hidden.
8. **One side acts at a time.** The engine enforces this, not the app.
   `take` stops new actions of the bot, waits for the one already sent,
   and then gives this viewer control; another viewer gets `conflict` but
   may watch. The bot's calls wait until control is returned. After that
   the bot must look at the page again before it may click, type, or
   navigate within it (`conflict` until then). Release, a lost
   connection, a viewer silent for 20 s, a revoked device, and a
   withdrawn grant all end control.
9. **The app.** A "Browser" button beside "Screen" in the chat header
   opens the view of the chat's bot, with a choice of bot in a group chat
   and of node when there are several. It starts view-only; "Take
   control" and "Return control" (or Shift+Esc) switch.
10. **Compose.** `deploy/compose.browser.yaml` adds the service `browser`,
    a `croffle-node` that offers only `browser`, with agent-browser 0.45.0
    (pinned by SHA-256) and Debian's Chromium. It is off unless the file
    is passed, and is paired and granted like any node, the link on stdin.
    It publishes no port and reaches the engine only through Caddy.
    It runs as UID 65532 on a read-only root without capabilities;
    Chromium keeps its own sandbox, for which `deploy/browser/seccomp.json`
    adds user namespaces to Docker's default profile.

## Alternatives considered

- Chrome in the engine container: not chosen; a compromised page would
  sit beside the AI logins and the database connection.
- A CDP engine of our own, as OpenMausBot is also building: not chosen by
  the owner's direction; agent-browser covers what is needed.
- The browser on the desktop through Cua Driver and VNC: stays available,
  but is shared by every bot and needs a desktop.
- A new frame kind for a video stream: not chosen; pulled frames need no
  wire change beyond the scope bit and slow down with a slow viewer.
- A separate approval category: not chosen for now; the seven categories
  and stored policies stay valid.
- Shared or guest profiles, attaching to the user's own Chrome, a browser
  extension, uploads, and downloads: outside this change.

## Consequences

- A bot can use the web on a server without a display. Its cookies and
  site data survive restarts and stay apart from other bots'; open tabs
  are not guaranteed to survive.
- By default a bot acts on every site it is signed in to without asking,
  also in scheduled turns, and page text can try to steer it.
- The separation of bots is by profile, not by user: all browsers of a
  node run as one OS user. A page that escapes Chromium's sandbox could
  read the node key and every bot's profile.
- Profiles hold cookies in a Docker volume, not encrypted by croffle.
  Nothing deletes a bot's profile automatically.
- Outbound traffic of the container is not filtered, private addresses
  included, also with `deploy/compose.isolated.yaml`.
- Debian's Chromium is not pinned; the operator rebuilds the image for
  security updates.
- The view is a series of pictures, a few per second: no video, sound, or
  smooth scrolling.
- Engine and node must both have this change. An older node never gets
  the scope; an older engine refuses a node that offers it.
- The automated tests use mock nodes. The Compose browser node with
  Debian's Chromium and agent-browser 0.45.0 was tried by hand on
  `linux/amd64` only, through Caddy with a locally built engine binary and
  web UI: stored site data was still there after the container was
  recreated, two bots' profiles were separate, and taking control worked.
  Not tried: a real AI model using the browser, a sign-in to a third-party
  site, `linux/arm64`, and a node outside the container.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether browser actions need a category of their own, or a stricter
  default for signed-in sites.
- Whether private addresses should be blocked by default.
- Whether the user can clear a bot's profile in the app.
- One OS user or container per bot, if bots need stronger separation.
- Whether the OLLO VM image includes the browser node.
