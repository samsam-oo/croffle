# 0079 — A browser for each bot, in a service of the stack or on a node

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Amended in part by [0237](0237-vault-and-secure-forms.md) (proposed):
  only in the default browser, secure form discovery and submission use
  the local Chromium session directly. Submission has a separate request
  limit and approval rules, not an ordinary agent-browser command.
- Amended in part by [0272](0272-masked-secrets-and-one-time-codes-in-chat.md)
  (proposed), only item 6: page text reaches the model without withheld lines.
- Amended in part (2026-12-30) by
  [0351](0351-sign-ins-outlive-a-browser-restart.md) (proposed), only item 2:
  session cookies stay in the profile too when the browser closes.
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
- Revised on 2026-12-22, while this draft was neither committed nor
  accepted. The first draft ran the Compose browser as a paired and
  approved node. Seeing it listed as "Approved" under Nodes, the owner
  said that the default browser is not a node, and that a node may still
  have a browser of its own, which then needs Chrome installed there
  (summarized from Korean). Of the points above, the scope, the session per
  node, and the node link therefore hold for a browser on a node only.
  Items 1, 2, 4, 6 to 8, and 10 and the parts after the decision were
  rewritten for this.
- Drafted for this change and not approved by the owner: everything else
  below, namely a container of its own instead of the engine's, the socket
  between them, the rules for choosing between the two browsers, the action
  and message shapes, limits, waiting and `conflict` rules, the approval
  category, what is logged, the container's settings, and the labels.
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
  control `open` and `new_tab` also need a new look first. Its item 10
  adds to item 6 here that a screenshot the AI got also shows in the open
  chat, live and not recorded.
- Superseded in part by:
  [0100](0100-safe-details-and-elapsed-time-of-tool-steps.md) (proposed),
  only that `ai_tool` holds nothing but the action's type and the node
  (item 6): for `open` and `new_tab` it may also hold the host name of a
  public address without a subdomain but `www`, never the rest of it.
- Amended in part by: [0117](0117-choose-which-bots-may-use-a-node.md)
  (proposed), only for a browser on a node: the bot must be allowed on that
  node, for its actions and for the view. The default browser is unchanged.
- Superseded in part by:
  [0143](0143-nodes-with-everything-on-by-default.md) (accepted), only that
  Browser is not preselected when a node is approved: it is.
- Amended in part by: [0261](0261-browser-answers-that-show-the-page.md)
  (proposed), items 4 to 6 and 8: more actions, several in one call,
  answers that show the page after an action on Auto, and longer texts in
  pages.
- Amended in part by: [0296](0296-zoom-in-the-live-browser-view.md)
  (proposed), only item 7: a viewer in control can also zoom the page.
- Amended in part by: [0305](0305-real-time-live-browser-view.md)
  (proposed): item 7, pictures are pushed instead of asked for; the rejected
  video stream; and no CDP engine of our own, except fixed requests that
  capture the page for viewers.
- Amended in part by: [0310](0310-end-unused-live-browser-views.md)
  (proposed), items 7 and 8: the view, and control with it, ends after 10
  minutes without activity.
- Amended in part by: [0325](0325-browser-scripts-in-one-call.md) (proposed,
  2026-12-29), item 4: the action `script`, a program that asks the engine for
  the other actions and never runs in a page.
- Amended in part by: [0367](0367-a-new-browser-view.md) (proposed,
  2026-12-30), item 7: a viewer in control can close a tab other than the
  active one.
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

A node is a computer the user adds and approves. A browser that comes with
croffle is part of croffle: pairing and approving it is a step without a
decision, and listing it as a device misleads.

## Decision

1. **Two places, one of them the default.**
   - The **default browser** is the service `browser` of the Compose stack
     (item 10). It is not a node or a device: no key, pairing, scope, or
     grant, and it appears in no list of either. `GET /api/nodes` still
     returns only nodes, and adds the header `X-Croffle-Browser: 1` while
     the service answers; the agent's `/nodes` `list` then has
     `"default_browser":true` beside the nodes.
   - A **browser on a node** is a capability of a real, paired node, with
     the scope `browser`, bit 8, so grants go up to 15 (migration `0041`).
     It needs agent-browser and Chrome or Chromium installed there. No node
     offers it unless `CROFFLE_NODE_SCOPES` lists it, no existing grant
     gains it, and the app leaves it unchecked when a node is approved.
     `GET /api/nodes` adds `effective`, the scopes the node can use right
     now (0 offline), beside the granted `scopes`.

   Neither stands in for the other. Without the default browser nothing
   goes to a node, and the other way round: their profiles and sign-ins
   differ.
2. **One implementation.** The service runs `croffle-browser`, a program
   of its own from the `node` crate, without the node link, shell, files,
   or screen. A node with an absolute `CROFFLE_AGENT_BROWSER` (the program)
   and `CROFFLE_BROWSER_PROFILES` (the directory), on Linux and macOS,
   offers the same as the MCP tool `browser` `{bot_id, action}`. Only the
   engine chooses `bot_id`. Each bot has its own Chromium and profile in
   each place; its actions run one after another, and the browser closes
   after 10 minutes without one while the profile stays. Actions map onto a
   fixed list of agent-browser commands, passed on stdin. Nobody can choose
   a script, a file, a launch option, or a profile. Failures are fixed
   messages.

   The engine reaches the service only through the Unix socket
   `/cache/croffle-browser/control.sock`. Each connection carries one
   JSON-RPC `tools/call` of that tool and its answer, each after its length
   as four bytes and at most 131072 bytes, then the length of a picture,
   which may be 0, and the picture. The socket has no authentication of its
   own; who can open it is decided by the private volume or directory it
   lies in. To learn whether the service is there, the engine connects and
   closes again, which starts no browser.
3. **Addresses.** Only `http` and `https` URLs without a user name or
   password. Service and node refuse loopback, link-local, and unspecified
   addresses, also in links and redirects. Other private addresses are
   allowed.
4. **The AI.** During a turn the agent sends `/browser` with one JSON
   object, which always uses the default browser, or `/browser@<node>`,
   which uses that node's:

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

   A browser that is not there, or a node that is offline or lacks the
   scope, answers `unavailable`; no other one is tried. The browser is
   always that of the bot running the turn, also in a group chat.
   `/browser` typed by a person is ordinary chat.
5. **Approval.** Every action, looking included, falls under the bot's
   "Computer use" category: at once by default, one approval each in
   Manual, bound to the browser chosen before asking.
6. **What is recorded.** `ai_tool` holds the action's type and, for a node,
   its number only (`/browser open`, `/browser@3 open`), and the outcome is
   `Browser action done`, `Browser action failed`, or a fault code. An
   approval shows the action
   without typed text, URL queries and fragments, and path parts that look
   secret. Page text reaches the model with credential-shaped lines
   withheld; a screenshot reaches it unfiltered. No `ai_screen` event is
   written, so the browser never opens on its own.
7. **Live view.** `GET /api/browser/{bot}` for the default browser and
   `GET /api/nodes/{id}/browser/{bot}` for one on a node are WebSockets
   with the authentication of the screen relay. After the binary `ready` the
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
   connection, a viewer silent for 20 s, a revoked device, and, on a node,
   a withdrawn grant all end control. The default browser and each node
   keep sides of their own.
9. **The app.** A "Browser" button beside "Screen" in the chat header
   opens the view of the chat's bot, with a choice of bot in a group chat
   and of node when there are several. It starts view-only; "Take
   control" and "Return control" (or Shift+Esc) switch.
10. **Compose.** `deploy/compose.browser.yaml` adds the service `browser`:
    `croffle-browser` with agent-browser 0.45.0 (pinned by SHA-256) and
    Debian's Chromium. The production stack has it when the file is passed;
    `pnpm dev` starts it with the engine. There is nothing to pair or to
    approve. It publishes no port, holds no key, and is alone on a network
    of its own. The volume with the socket is writable for the service and
    read-only for the engine; in development both use the subdirectory
    `cache/croffle-browser` of the private `croffle-hot` directory, the only
    part of it the service sees.
    The service runs as UID 65532 on a read-only root without capabilities;
    Chromium keeps its own sandbox, for which `deploy/browser/seccomp.json`
    adds user namespaces to Docker's default profile.

## Alternatives considered

- Chrome in the engine container: not chosen; a compromised page would
  sit beside the AI logins and the database connection.
- The Compose browser as a paired node, as in the first draft: not chosen
  by the owner. It needed pairing and a grant, held a node key, and showed
  among the user's computers.
- The same node hidden from the list, or paired by itself: not chosen; it
  would still be a node, with a key and exceptions wherever nodes are used.
- A TCP port between engine and browser: not evaluated in depth; it would
  need a secret, and pages could try to reach it.
- A node's browser when the default one is missing, or the reverse: not
  chosen; the bot would act with other sign-ins than expected.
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
- The default browser needs no device and no approval by scope: where the
  service runs, every bot has a browser. The bot's "Computer use" approval
  is what limits it. To have none, leave the service out.
- The separation of bots is by profile, not by user: all browsers of the
  service, or of a node, run as one OS user. A page that escapes Chromium's
  sandbox could read every bot's profile there, and on a node also its key.
- Whoever can open the socket controls every bot's default browser.
- Profiles hold cookies in a Docker volume, not encrypted by croffle.
  Nothing deletes a bot's profile automatically.
- Outbound traffic of the container is not filtered, private addresses
  included, also with `deploy/compose.isolated.yaml`.
- Debian's Chromium is not pinned; the operator rebuilds the image for
  security updates.
- The view is a series of pictures, a few per second: no video, sound, or
  smooth scrolling.
- Engine and service, or engine and node, must both have this change. An
  older node never gets the scope; an older engine refuses a node that
  offers it.
- A browser node set up from the first draft is no longer used by the
  Compose files. Its profiles stay, because the volume `browser-profiles`
  is the same one; the user revokes the leftover node, and its volume
  `browser-state` is unused.
- The automated tests use mock nodes and a mock service. Outside them, the
  service was run from the production overlay with a fresh database and
  its real, sandboxed Chromium: without any node it was offered, opened a
  public page in the app's live view, and gave and took back control, and
  the view switched to a test node's screen and back, at desktop and phone
  size. That site data survives a recreated container and that two bots'
  profiles are separate was seen only in the first draft's form, as a node.
  Not tried: a real AI model using the browser, a sign-in to a third-party
  site, `linux/arm64`, and a browser on a node outside a container.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether browser actions need a category of their own, or a stricter
  default for signed-in sites.
- Whether private addresses should be blocked by default.
- Whether the user can clear a bot's profile in the app.
- One OS user or container per bot, if bots need stronger separation.
- Whether the OLLO VM image includes the browser service.
