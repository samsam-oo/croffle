# croffle product context

This file is the single source for croffle's product scope, decided and open
items, and shared terms. Decisions themselves live in [docs/adr/](docs/adr/);
see [docs/README.md](docs/README.md) for the index.

## What croffle is

croffle is an open-source bot platform. It consists of:

- one **engine**, the only component the user talks to, and
- any number of **nodes**: computers that the engine controls through
  Computer Use.

Watching each bot's browser or screen live inside the app is the core
feature. The engine is designed for a single user; there are no usernames or
passwords, and devices join through a pairing link.

croffle is built from scratch. OpenMausBot serves only as a methodology
reference.

The commercial goal is to sell OLLO cloud VMs. The OLLO VM image, which comes
with the engine and a node preinstalled, is open source as well. A VM is not
tied to a single bot: one node holds separate sessions for several bots.

## Current status

- **Pre-alpha.** As of 2026-12-20 the code consists of the milestone M1
  skeleton, the M2 engine core, the M3 self-hosted node, the M4 app, the
  M5 services, the M6 AI rework, and the M7 sign-in from chat.
  M1, the foundation for the first demo:
  - engine: an axum service with only `GET`/`HEAD /healthz` (including a
    database check), a local-network address policy with an optional
    trusted-proxy key, environment configuration, a PostgreSQL pool with SQLx
    migrations at startup (the first one creates an empty private `croffle`
    schema; no product tables), and JSON logs;
  - node: a minimal offline Apache-2.0 binary with no capabilities
    (replaced in M3);
  - proto: a small protobuf schema (`Envelope` with `Hello`, `Ping`,
    `ChatMessage`) with Rust and TypeScript codegen and shared byte fixtures;
    nothing sends these messages yet;
  - web: a static three-column shell (bot roster, chat, screen panel) with
    placeholder content, light and dark themes, and the design-system lint
    from [0013](docs/adr/0013-design-system.md) (replaced by the M4 app);
  - deploy: a local Docker Compose stack (engine, PostgreSQL, Caddy serving
    plain HTTP on loopback by default or a chosen LAN address, plus an
    optional HTTPS profile with an internal CA);
  - one quality runner (`pnpm quality`) and a GitHub Actions workflow that
    runs it.
- M2, the engine core, with defaults in the proposed
  [0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md):
  - pairing links issued by the operator CLI, per-device keys, and
    operator-only device listing and revocation; since 2026-12-20 a
    pairing request names the expected kind, and a link of the other
    kind is refused without being spent (proposed
    [0020](docs/adr/0020-pairing-request-expected-kind.md));
  - one shared bot and session roster and one append-only event log per
    engine, readable by every active device over a WebSocket with
    resumable cursors;
  - chat through an AI adapter (`echo` by default; Codex or Claude Code
    CLIs when configured, with credentials sealed in PostgreSQL), replaced
    in M6;
  - `/run`, `/write`, and `/read` actions classified by risk, with
    approval of risky ones by any active device. In M2 no node existed,
    so each action ended with a "node unavailable" result.
- M3, self-hosted nodes, with defaults in the proposed
  [0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md):
  - `croffle-node pair` (pairing link on stdin) and `croffle-node run`, a
    foreground program the operator starts; it connects outbound to
    `/node` with an independent Apache-2.0 implementation of the node
    wire format and opens no listening port;
  - pending nodes approved per node with scopes `shell`, `files`, and
    `screen` (and `browser` since the proposed
    [0079](docs/adr/0079-browser-for-bots-on-a-node.md)), through
    `POST /api/nodes/{id}/scopes` from any active device
    or `croffle-engine grant`; the node limits itself further with
    `CROFFLE_NODE_SCOPES` (default `shell,files`; `shell,files,screen`
    on macOS since the proposed
    [0051](docs/adr/0051-built-in-screen-on-macos-nodes.md));
  - `/run`, `/read`, `/write`, and `/computer` actions (optionally
    `@<node-id>`) sent as MCP `tools/call` tasks; shell commands in the
    node's root directory (not a sandbox), file access confined to that
    root, and six input actions (since the proposed
    [0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md)
    also screen observations for the agent) through an operator-installed Cua
    Driver (off by default; every one needs approval; on macOS since the
    proposed
    [0069](docs/adr/0069-cua-driver-bundled-with-the-macos-node.md) also
    the bundled, signed Cua Driver app with `run --computer-use`, since
    the proposed
    [0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md)
    from a ready-to-run Mac bundle);
  - a live screen relay `GET /api/nodes/{id}/screen` from a VNC server on
    the node's loopback, without an exposed VNC port (on macOS since
    0051 served by the node itself unless `CROFFLE_VNC_PORT` is set);
  - `image/`: a SHA-256-checked node installer for Linux and macOS and an
    OLLO Linux VM image definition (cloud-init seed with the engine and
    node), tested offline only.
- M4, the app, with defaults in the proposed
  [0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md):
  - the engine serves the built web UI on its own origin (`/`, the app's
    page addresses, and `/assets/`, from `CROFFLE_WEB_ROOT`), with a
    self-only content security policy;
  - a web client that pairs from the one-time link or a pasted token,
    shows each bot's conversation, shared by every paired device, with
    streamed replies and inline
    approvals, creates bots, approves and edits node scopes, lists and
    revokes devices, and shows a node's screen with a noVNC viewer
    (view-only preview or deliberate takeover);
  - `GET /api/devices` and `POST /api/devices/{id}/revoke` for any active
    device;
  - device keys that survive a restart (owner-directed, see
    [0007](docs/adr/0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys)):
    encrypted under a non-extractable Web Crypto key in IndexedDB when
    available, otherwise in `localStorage`; in the native shell only in the
    OS credential store; chat is not persisted;
  - `native/`: a Tauri v2 shell for one configured engine origin, with
    keychain commands as its only native capability; Android is a target
    platform, but the key store fails closed there until an Android
    Keystore implementation exists (owner-approved, 2026-12-20);
  - the app reads its key store before it redeems a pairing link, so a
    refused store (Android included) leaves the link unused; if saving
    the new key fails, it revokes the new device, and if that revoke
    fails (for example without network) the device stays active until
    it is revoked from another device or the CLI;
  - a browser end-to-end demo and the offline image tests in the quality
    runner.
- M5, optional services, with defaults in the proposed
  [0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md):
  - Slack (Socket Mode), Discord (Gateway), and Telegram (long polling)
    channels, each off unless its tokens and one linked room are set in
    the environment; received messages are stored in the default bot's
    conversation as untrusted `channel`
    events attributed to a sponsoring device and never reach the AI or
    trigger anything (shown in the app until the proposed
    [0087](docs/adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md));
    `/say` and `/react` from the
    app reply to the linked room, with approval only for risky text and
    the room bound to the approval (since M6 only the AI agent sends
    these; see below);
  - a proposed OLLO login and push interface, off unless
    `CROFFLE_OLLO_URL` is set: a one-time code, a memory-only session,
    and a contentless push for each new approval request;
  - telemetry and crash reporting: one engine-wide choice, preselected on
    and asked on first paired use, changeable in settings; nothing is sent
    before the answer, after an opt-out, or without `CROFFLE_REPORT_URL`
    (unset by default, like every other M5 endpoint and token), and a
    report holds only the engine version and `app_open` or `app_crash`.
- M6, the AI rework, with defaults in the proposed
  [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  after the owner rejected the M2 AI design on 2026-12-20:
  - the Codex and Claude Code CLIs are installed into the operator's
    locally built engine image by default (`INSTALL_CODEX_CLI` and
    `INSTALL_CLAUDE_CLI` default to `1`, pinned and verified downloads);
    such an image is never pushed or published, and the VM image build
    still disables both;
  - the engine has outbound network access in the default Compose stack,
    with `deploy/compose.isolated.yaml` as the optional no-egress
    override;
  - login only through each CLI's own flow, started and finished in the
    app (sign-in URL and code shown only to the starting device, never
    stored); each account is its own random `0700` profile directory on
    the `ai-profiles` volume, any number per provider; the sealed
    `croffle.accounts` table, `CROFFLE_ACCOUNT_KEY`, and
    `croffle-engine import` are removed, and PostgreSQL holds account
    metadata only (provider, label, status, directory name, last check,
    optional account label);
  - per-bot provider, model, and ordered account fallback across
    accounts and providers, changed at runtime in Settings; signed-out
    accounts are skipped, an account that fails before any output or
    tool call (authentication, quota, rate limit, protocol) hands over to
    the next, and each fallback is recorded as an `ai_fallback` event;
    `CROFFLE_AI` only seeds the default for a fresh database;
  - one `croffle.settings` key/value table with a fixed registry for the
    default provider, per-bot AI choices, the telemetry preference
    (moved from its own table), and plain channel options; each change
    is a `settings_changed` event;
  - streamed replies as stored events (`ai_started`, coalesced
    `ai_delta`, `assistant_part`, `assistant`, `ai_cancelled`,
    `ai_failed`) seen live by every device and restored by replay; the
    sender-only `Delta` frame is retired; a Stop button cancels a turn;
    a 2-minute idle limit, 1 hour per account attempt, and 4 MiB per
    turn replace the 180 s and 16 KiB caps, with replies running
    concurrently across bots;
  - CLI tool calls through one `croffle` tool, classified by the M2 risk
    module and routed to nodes like chat actions, with approval only for
    risky ones (Codex reaches it through its code-mode dispatcher, which
    must stay on, and keeps a clock and a few message tools with
    sub-agents off, so this is not a hard sandbox; Codex threads started
    before that fix cannot call `croffle`, so use a new bot for them); a
    secret guard keeps credential-shaped text out of the database,
    events, and logs;
  - account removal deletes the profile directory before its row;
  - channel actions are agent commands, not user commands (owner
    direction, 2026-12-20; proposed
    [0023](docs/adr/0023-agent-channel-tools.md)): `/say` and `/react`
    typed in the app are plain chat for the AI; during a turn the agent
    can post, react, and read the last 10 received messages (`/recent`,
    marked untrusted) through its `croffle` tool or the `croffle channel`
    helper command, which reaches the engine over a private per-attempt
    socket with a one-attempt credential; risky posts wait for approval
    bound to the room, and channel approvals left pending from M5 are
    expired by migration;
  - node onboarding (owner direction, 2026-12-20; proposed
    [0022](docs/adr/0022-node-onboarding.md)): `croffle-node pair` and
    `run` use a per-user default state file when `CROFFLE_NODE_STATE` is
    unset, the pairing link stays off the command line (stdin or a
    prompt), and the app's "Add node" dialog requests a one-time node
    link (`POST /api/nodes/pair`) and shows install-and-pair lines per
    OS that read it from the clipboard.
- M7, AI sign-in from chat, after the owner found no way to connect an
  AI in M6 (owner direction, 2026-12-20; defaults in the proposed
  [0025](docs/adr/0025-m7-ai-sign-in-from-chat.md)):
  - a "Connect AI" card in a chat whose bot uses Echo or has no
    signed-in account of its own provider, with
    one-tap "Sign in with Claude" and "Sign in with ChatGPT (Codex)"
    that create an automatically named account ("Claude 1", "ChatGPT
    1"), renamed later with `POST /api/ai/rename`;
  - one sign-in dialog shared by chat and Settings (link button and
    selectable link, large selectable Codex code, Claude code field,
    polled status, cancel, retry, success), usable over plain HTTP
    without the clipboard API;
  - `start` takes the active bot (`bot_id`, optional for API clients);
    an unsuccessful end of a never-signed-in sign-in erases its profile
    directory before it is reported and keeps the account for a retry,
    and the dialog deletes an account it created when it is left
    before a successful sign-in; an existing account's files are never
    deleted on a cancel;
  - the first sign-in the engine ever records switches `ai.default`
    from the untouched Echo seed to that provider, only for a bot
    without its own choice and never after an explicit choice
    (`settings_changed`); it is a one-time chance;
  - an always-visible "AI for <Bot>" status in the chat header with a
    per-bot quick switch and a way to add an account (removed from the
    header by the proposed
    [0040](docs/adr/0040-account-and-model-for-this-chat.md)), a first-run
    "Getting started" hint, and a chat confirmation ("Claude is
    connected."), the last two local to the device (the chat
    confirmation was later removed at the owner's request; the sign-in
    dialog's success step with "Done" confirms instead);
  - login fixes for the pinned CLIs (Claude Code's
    `claude.ai/oauth/authorize` link; Codex's profile directory created
    before its login), and a manual script that starts and cancels the
    real logins in a locally built image.
- Quick actions in the web client (2026-12-20): right-clicking, or the
  context-menu key or Shift+F10 on a focused row or message, opens one
  small "Quick actions" menu. A bot row offers "Open chat" (the same as
  selecting it) and "Copy bot name" (without switching chats); a user or
  bot text message offers "Copy message" and "Quote reply", both of which
  keep the source Markdown with hidden characters spelled out, and "Copy
  message link" (see Message links below); Quote
  reply puts it as a `> ` quote followed by a blank line ahead of the
  composer draft without sending it.
  "Copy bot name" and "Copy message" appear only when the browser offers
  the Clipboard API; "Copy message link" also appears without it.
  Right-clicking other text fields or selected message text still
  opens the browser's own menu (the composer opens its formatting tools
  instead), and right-clicking inside the screen viewer works as before.
- Message formatting in the web client (owner direction, 2026-12-20;
  defaults in the proposed
  [0041](docs/adr/0041-chat-markdown-and-formatting.md)): ordinary user
  and bot messages, live, streaming, and replayed, show a small Markdown
  subset: bold `**`, italic `*`, strikethrough `~~`, inline code `` ` ``,
  quotes `>`, lists, headings, and fenced code, with ordinary line
  breaks kept. Bold and italic asterisks and strikethrough `~~` also
  work next to Korean text, even with punctuation inside, as in
  `**Codex(코덱스)**야` and `~~취소(cancel)~~했다`; a single `~` stays
  literal. Only
  absolute `http` and `https` URLs become links; HTML
  is never interpreted, images are never loaded, and hidden characters
  are still spelled out (for example U+200B). Commands, approvals, and
  tool calls and their output stay literal
  text. The composer's Bold, Italic, Strikethrough, Inline code, and
  Quote tools stay hidden until opened by right-clicking in the
  composer, pressing Shift+F10 or the context-menu key there, or, on a
  touch screen, tapping the small "Formatting" button. Each applies to
  the selected text and has a tooltip on hover and keyboard focus; using
  one closes the tools and keeps the cursor and selection in the draft,
  and Escape or a click outside closes them too. Ctrl+B or ⌘B applies
  bold and Ctrl+I or ⌘I italic even while they are closed. They only
  edit the draft: it is sent exactly as typed, and nothing changes on
  the wire.
- Settings window in the web client (owner direction, 2026-12-20;
  defaults in the proposed
  [0026](docs/adr/0026-settings-window-and-autosave.md)): one large
  dialog with a side rail of pages in groups (General: Appearance,
  Privacy; Intelligence:
  Bot settings (called Bot AI until the proposed
  [0053](docs/adr/0053-approval-settings-per-bot.md), with the bots as a
  nested branch under it per the proposed
  [0056](docs/adr/0056-bots-in-the-settings-sidebar.md)), AI Accounts;
  Other: Helper model and Archived chats per the proposed
  [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md);
  Connections: Nodes per the proposed
  [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md),
  Devices, MCP servers per the proposed
  [0062](docs/adr/0062-mcp-servers-assigned-to-bots.md), Integrations per
  [0070](docs/adr/0070-optional-integration-providers.md), and OLLO), a search
  over setting names and keywords that opens and
  highlights the setting, and on a phone a page list with "Back to
  settings". Every page uses the same shared page, section, group, and
  row parts with dedicated settings metrics, and a design lint rule
  keeps Settings pages on them. There is no Save, Discard, or Done:
  switches, choices, and account order are saved at once, text fields on
  Enter or when focus leaves them, failures are shown on the page with a
  retry, and removing an account or revoking a device still asks
  first. AI accounts sit in a per-account "Actions for <name>" menu.
  No engine or API change.
- Page addresses in the web client (asked for by the user, 2026-12-22):
  the URL names the open page, so a copied address, a reload, or a new
  window opens it directly, and the browser's Back and Forward move
  between opened pages. Pages are paths, never query parameters: `/`
  picks the page to show, `/chats/<chat number>` is a chat, `/chats/new` a
  new chat, `/chats/<chat number>/messages/<cursor>` a chat at one message
  (see Message links below), `/chats` the chat list on a phone,
  `/settings/<page>` a Settings page,
  `/settings/bot-settings/<bot number>` one bot's page, and
  `/settings` the page list on a phone. A Settings address does not name
  the chat behind it; the browser's history entry keeps that chat, and
  closing Settings returns to it. The engine serves the app at these paths
  only and refuses a query string there. A link gives no access: it works
  only in a browser paired with the same engine at the same origin. It
  carries no title, message, or draft, so an unsent new chat stays in the
  page where it was typed. An archived chat is not opened by its link; it
  is restored first in Settings → Other → Archived chats. No API change.
- Message links in the web client (asked for by the user, 2026-12-22):
  "Copy message link" in a message's quick actions copies
  `<origin>/chats/<chat number>/messages/<cursor>`, for user and bot text
  in direct and group chats, with a link for each part of a split reply.
  Tool calls, approvals, and notes have none. The cursor is the message's
  event cursor, a positive decimal signed 64-bit integer without leading
  zeros. Opening the link loads the needed part of the chat's history,
  centers the message, and marks it for a moment; a failed load offers
  "Retry", and a message that is not found is reported. "Jump to latest"
  removes the message from the address. Without the Clipboard API (plain
  HTTP on a LAN address) the app tries the browser's older copy command;
  if copying fails either way, a dialog shows the link selected for
  copying by hand. The access rules of page addresses apply. The engine
  serves the app at this path too; no API change.
- Theme on this device (user-reported bug, 2026-12-20; storage drafted
  in the proposed [0033](docs/adr/0033-remember-theme-on-this-device.md)):
  a light or dark choice survives a reload on the same browser or
  device, on the pairing page, in the workspace and Settings, and in the
  design previews. It is one `localStorage` entry, `croffle.theme`
  (`light` or `dark`), written only when the user switches and applied
  before the first render; without a valid entry, or when storage is
  refused, the app starts in light. Disconnect leaves it in place, and
  it is never sent to the engine.
- Resizable workspace panes (asked for by the user, 2026-12-20; controls
  and storage drafted in the proposed
  [0043](docs/adr/0043-resizable-workspace-panes.md)): on desktop widths
  (64rem and wider) the bot list and the screen panel each have a
  divider, "Resize bot list" and "Resize screen panel", dragged or moved
  16 CSS pixels with Left and Right, Home and End for the narrowest and
  widest width, and a double click back to the responsive default. The
  bot list is at least 14rem, the screen panel 17rem, and the
  conversation 23rem; a saved width is kept while the window is too
  narrow for it. Changed sides are kept in one `localStorage` entry,
  `croffle.pane-widths` (optional `roster` and `screen`, positive
  integer CSS pixels), written only on a change or reset and removed
  when both sides are reset. Narrow screens and Settings do not change;
  the widths stay through Disconnect and are never sent to the engine.
  Since the proposed
  [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) only
  the bot list has a divider, and a stored `screen` width is ignored.
- Model choice (owner direction, 2026-12-20; defaults in the proposed
  [0029](docs/adr/0029-per-conversation-model-choice.md)): a bot's
  saved model is its default, shown as "Auto" when empty (the CLI picks;
  croffle never sends `auto`); Settings → Bot AI offers "Default model"
  with Auto, named presets (Claude Code `sonnet`, `opus`, `haiku`; common
  Codex GPT IDs), and a custom ID. A "Model for this chat" picker under
  the composer overrides it for one conversation, in page memory on that
  device only, sent as the optional `SendChat.model_override`; it never
  writes a setting, applies only to accounts of the bot's saved provider,
  and is ignored when that provider changed. Presets are shortcuts, not
  a guarantee that an account offers the model; no real CLI has run a
  preset or override. The single "Default model" and the reach of the
  override are replaced by the ordered steps below.
- Ordered account and model steps (owner direction, 2026-12-20: register
  models in order, first, second, third, instead of one provider and
  model above an unrelated fallback order; defaults in the proposed
  [0034](docs/adr/0034-ordered-account-and-model-steps.md)): a bot's AI
  is an ordered list of steps, each one account (Codex or Claude Code,
  in any mix) with its own model ("Auto", a preset, or a custom ID),
  stored as `bot.<id>.ai` `{"steps":[…]}` and sent as `{bot_id, steps}`
  by `GET /api/ai` and `POST /api/ai/settings` (the old shape is
  refused). The same account may repeat with another model, never with
  the same one; `[]` is "not connected" and can be saved; a single
  automatic step (`account_id` `null`) means every account of one
  provider, oldest first, and only on its own (bots following
  `ai.default` and migrated M6 choices). Migration `0018_ai_steps.sql`
  converts saved choices in order without widening. Removing an account
  drops its steps, and an emptied list leaves the bot not connected.
  Fallback rules are unchanged (signed-out accounts skipped, no retry
  after text, a tool call, or a timeout). A chat's model override
  replaces only the first step's model and only for its provider. The
  chat's quick switch moves an existing step to the top or adds a new
  first step in front of the others (same-provider first model, else
  Auto). Settings → Bot settings → a bot shows one numbered "Model
  order" list with
  "Add model", and no provider or default model.
- Effort and Fast mode per step, compact choices (owner direction,
  2026-12-20: an effort setting, Fast mode where a model supports it,
  and compact choices instead of wide selects everywhere; defaults in
  the proposed [0034](docs/adr/0034-ordered-account-and-model-steps.md)
  items 12 to 14): each step may also carry an `effort` (absent for
  Auto; Codex `none` to `persistent`, Claude Code `low` to `max`, no
  custom value) and `fast` (only on listed models, never Auto; it costs
  more and croffle does not check the plan). The account repeat rule
  ignores both; reordering and same-provider changes keep the effort,
  another provider resets model, effort, and Fast mode, and a model
  without Fast mode clears it. `ChatModel` gains `effort`,
  `use_saved_model`, and `fast`, so "Effort for this chat" and "Fast
  mode for this chat" change the first step alone, like the model.
  Only the model stays a select, sized to its value; the account is a
  quiet button with inline choices and the effort a gauge button with
  inline levels. The fixed preset, effort, and Fast mode lists, `[]` as
  a savable "not connected", and this layout are replaced by the next
  item.
- Guided sign-in, at least one model, and models from the CLIs (owner
  direction, 2026-12-20: a setup-wizard feel for sign-in, no hardcoded
  model names or efforts, a bot never without a model, and a fixed
  Bot AI layout; defaults in the proposed
  [0036](docs/adr/0036-guided-sign-in-and-models-from-the-clis.md)):
  the sign-in dialog shows the stages "Prepare", "Sign in", "Verify",
  and "Done" with a spinner and text, "Verify" visible for at least
  about 600 ms even when success is immediate (no request delayed, no
  login API change). A bot always has at least one step: without an
  account it holds one unbound Auto step
  `{"provider":null,"account_id":null,"model":""}` (a bot without its
  own setting while `ai.default` is `null`, every stored `[]` through
  migration `0019_ai_auto.sql`, and an order emptied by an account
  removal); it runs nothing (chat fails `unauthorized`), is never routed
  to another account, counts as the bot's own choice for the first
  sign-in, and Settings shows it as a permanent "Primary" card with
  "Choose an account". `POST /api/ai/settings` refuses `[]`, and its
  body and `bot.<id>.ai` may now reach 128 KiB. Models, efforts, and
  Fast mode are no longer fixed lists: `POST /api/ai/models
  {account_id}` returns what that signed-in account's CLI reports
  (Codex app-server `model/list`, Claude Code `initialize`), cached in
  engine memory per account; without a list the app offers "Auto",
  saved values, and custom IDs only. Efforts are checked only for shape
  (`^[a-z][a-z0-9_-]{0,31}$` and the secret guard); turning Fast mode on
  is refused unless the account's CLI reports it for that model, and a
  run sends Fast mode only while it still does (else standard speed).
  A "Model order" card shows its account as one button in its header that
  opens a short list under it (no inline row of every account), then
  the model select, an effort button that names itself ("Auto
  effort") and opens its levels as a short floating list, and Fast mode
  where reported; the only saved card cannot be removed.
- Echo removed (owner direction, 2026-12-20; defaults in the proposed
  [0030](docs/adr/0030-remove-echo-provider.md)): providers are only
  `codex` and `claude`, and wherever the M6 and M7 items above say Echo,
  a bot is now "not connected" (`null`). `CROFFLE_AI` is optional
  (unset or empty: not connected; `echo` stops the engine at startup);
  migration `0013_ai_no_echo.sql` turns stored `echo` into `null` without
  widening to other accounts; an emptied explicit order also leaves the
  bot not connected. Chat to such a bot ends with `ai_failed`
  `unauthorized` instead of an echo; node actions are unchanged, and the
  app shows "Not connected" and the "Connect AI" card.
- At-a-glance UI (owner direction, 2026-12-20; defaults in the proposed
  [0032](docs/adr/0032-at-a-glance-ui-and-first-view-review.md)): every
  new or changed UI gets a
  [first-view review](docs/quality.md#first-view-review) of its rendered
  screens before it is reported done, a review rather than user
  testing. The "Connect AI" card leads with one task, in this order: a
  signed-out account of the bot's own provider ("Sign in <label>
  again", naming the fallback that answers meanwhile); else, when
  nothing answers and accounts are signed in, "Choose an account to
  answer as <Bot>." with up to two "Use <label> · <provider>" buttons;
  else the sign-in ("Sign in with Claude" and "Sign in with ChatGPT
  (Codex)", or only the bot's own provider). Other choices are quieter
  below, the rest under "More accounts"; the account already answering
  as a fallback gets no "Use", and nothing is chosen on its own.
- Nodes in Settings and a floating screen (owner-approved direction,
  2026-12-22; details drafted in the proposed
  [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md)): the
  workspace is the chat list and the conversation, without a screen panel.
  Settings → Connections → Nodes adds nodes, approves them, and shows
  their status and allowed scopes, with "Edit scopes" beside "Details";
  opening "Details" shows the node's facts, "Withdraw", and "Revoke", the
  last two each after a confirmation. The page shows no node ID; nodes of
  the same name are numbered, "Studio (1)" and "Studio (2)".
  Devices still lists them too. While a node waits for approval, a badge
  beside Settings opens that page directly. "Screen" in the open chat's
  header, at every width, offers "Preview" and, with several nodes, a
  choice of node; the live screen then floats over the chat. It is
  view-only, about 320 px wide, moves between corners by dragging or the
  keyboard, and has "Pin screen", "Expand screen", and "Stop preview";
  only the expanded view, full screen on a phone, offers "Take over". When a bot
  in the open chat really uses a node's screen, the engine writes an
  `ai_screen` event (`<ai_started cursor>:<node id>`) and that screen
  opens on its own, only for an event that arrives live in a visible,
  focused window. It closes 30 seconds after the turn ends (5 before the
  proposed [0082](docs/adr/0082-one-screen-for-computer-and-browser.md))
  unless pinned or expanded, and at once when the page is hidden; "Stop
  preview" keeps it closed for that turn. Shell and file work, waiting
  approvals, and replayed events never open it.
  Leaving the chat ends the viewer; a node another device is viewing
  shows a quiet note without a retry. The relay, the `screen` grant, and
  one viewer per node are unchanged.
- One Screen for computer and browser (asked for by the owner,
  2026-12-22: both in one screen in the Computer Use design, a switch
  below the picture, the screen the AI is working on by default, and a
  later moment to hide it; details drafted in the proposed
  [0082](docs/adr/0082-one-screen-for-computer-and-browser.md)): the chat
  header has only "Screen", and "Computer" and "Browser" below the
  picture, small or large, choose between a node's desktop and a bot's
  browser. Each `/browser` action that was sent to a node also writes an
  `ai_screen` event (`<ai_started cursor>:<node id>:browser`), so a
  browser opens on its own too, view-only. A view that opened on its own
  follows the AI between the two and closes 30 seconds after the work
  ends, counted anew when the bot goes on; a pinned or expanded one stays
  as it is. "Screen" in the header is a toggle for that pin (also asked
  for by the owner that day), the same one as "Pin screen": with nothing
  open it pins and shows the popup, on a view it only pins or unpins, and
  unpinned means automatic again, also for a view the user opened.
  Switching by hand pins. Stopping a view keeps the running turns that
  used it from opening either source again. Only one source is connected
  at a time, and an unavailable one says why. Both are controlled only in
  the expanded view, and differ as before: "Take over" of a computer does
  not stop the bot, "Take control" of a browser does. Connections,
  scopes, and approvals are unchanged.
- Continuing work in the same window and tab (approved by the owner,
  2026-12-22, after a bot opened a new window and searched again because
  the owner had switched windows; details drafted in the proposed
  [0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md)):
  `/computer` `click`, `scroll`, `type`, `key`, and `hotkey` take `pid`
  and `window_id` and then act on that window in the background, in the
  pixels of its own screenshot; a refusal is final, without the foreground
  or the desktop as a fallback. `get_window_state` with
  `"screenshot":false` answers the accessibility tree alone. The engine
  refuses an AI input with `conflict` unless the same reply looked at that
  window or, for desktop input, took a screenshot in the last 120 s; each
  click or scroll in a window needs a new image, and only a desktop input
  that is the reply's very first action on that screen runs without a look.
  A picture identical to the last one the AI got from the same place in
  that reply is replaced by a note. The AI's
  `/browser` `open` goes back to a tab already at exactly that address
  without loading it; `new_tab` and the app's address field always load.
  After the user had control of the browser, `open` and `new_tab` too need
  a new look first. The guidance tells the AI to look for its window or
  tab before it opens a page or repeats a search. No picture is sent to
  the model on a timer. "Step screenshots in chat", off by default under
  the live picture, shows people at most 12 pictures of that view in the
  chat, kept only in the page's memory. Approvals and scopes are
  unchanged; the log holds only a fixed result for an input to a window.
  Engine and node must be updated together. Not run against a
  real Cua Driver, desktop, browser node, or model.
- Screen with the open conversation (after the owner questioned the
  Screen entry in the bot list, 2026-12-20; defaults in the proposed
  [0035](docs/adr/0035-screen-with-the-open-conversation.md)): the bot
  list has no Screen entry. On a narrow screen the open chat's header
  has a "Screen" button (since 0040 no AI status beside it); the screen panel's "Back
  to chat" returns to that chat and "Back to bots" in the chat returns
  to the bot's row, the chat keeping its draft and scroll position. A
  wide screen shows the panel beside the open chat, and none without a
  bot. Preview, takeover, and the chosen node are local to the open
  conversation on this device: opening another bot or leaving the narrow
  panel closes the viewer, and nothing carries over. Nodes, grants, "Add
  node", and the one viewer per node stay engine-wide and the same for
  every bot; no engine or API change. Since the proposed
  [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) there
  is no such panel or pane and no node management in the chat.
- Account and model for this chat (owner direction, 2026-12-20: remove
  the AI account switch from the chat header and choose the account
  below the message field, accounts first, then that account's models;
  defaults in the proposed
  [0040](docs/adr/0040-account-and-model-for-this-chat.md)): the chat
  header shows no AI status or switch. Under the message field one
  "<account> · <model>" button opens "Accounts for this chat" with
  "Default" (back to the saved settings, effort and Fast mode included),
  the signed-in accounts as "<account> · <provider>", "Sign in <account>
  again" where relevant, and "Add account"; choosing an account shows
  its models in the same popup ("Back to accounts", "Auto", the CLI's
  models), and only choosing a model changes anything. Effort and Fast
  mode stay beside it; effort and Fast mode carry over only within the
  account that answers by default. A picked model is sent with
  `ChatModel.account_id` and runs on that account alone, never on the
  saved steps or a fallback; a missing, other-provider, signing-in, or
  signed-out account, or a bot with only the unbound step, fails the
  message (`unauthorized`) without reaching another account. Engines
  announce support with `Ready.chat_account_override`, and the app keeps
  a pinned message unsent for an engine without it. The choice stays in
  page memory for that conversation and ends on a reload, "Default", a
  change of the default account or provider, or removal of the picked
  account; nothing saves a setting. The Connect AI card and its "More
  accounts" dialog still save an account for the bot.
- Bot documents, engine only (owner direction, 2026-12-20; defaults in
  the proposed
  [0031](docs/adr/0031-bot-documents-memory-and-search.md); reference in
  [docs/documents.md](docs/documents.md)): every note a bot keeps is one
  row of `croffle.documents` (no paths, no files, no memory table), with
  front matter in columns (title, summary, tags, aliases, status, JSON
  metadata) beside a Markdown body, links by document ID, versions with
  a version check on every write, and sources pointing at events. Every
  bot has an empty SOUL and MEMORY linked through `croffle.bot_contexts`;
  both are given to each new Codex or Claude Code session and refreshed
  in a resumed one after a change. Devices use `POST /api/documents`; the
  agent uses `/doc` through its `croffle` tool, only for its own bot, and
  changes SOUL only with an approval in manual mode (see the approval
  mode item below). Search combines keyword (typos and
  Korean substrings), filters, and local semantic search with
  `multilingual-e5-small` in a Text Embeddings Inference container and
  pgvector, both in the opt-in overlay `deploy/compose.semantic.yaml`
  (`linux/amd64` only; without it semantic search answers
  `unavailable` and keyword search works). What the engine keeps on its
  own is in the next item. Every chat turn, new or resumed (also after an
  upgrade), carries a fixed memory skill bundled in the engine at the
  system-prompt or turn-context level (proposed
  [0038](docs/adr/0038-built-in-memory-skill.md)): it is no document,
  holds no user data, cannot be edited or deleted, and guides the model
  (without guaranteeing it) to recall and to save an explicit request to
  remember with `/doc` in that turn, never through a `MEMORY.md` file.
  There is no app UI for documents.
- Capture, Consolidation, Skill Learning, and notes for one chat, engine
  only (on 2026-12-22 the owner agreed, as a direction, to six questions
  that decide where something belongs and to these three kinds of work in
  the background; everything else drafted in the proposed
  [0090](docs/adr/0090-capture-consolidation-and-skill-learning.md);
  reference in [docs/documents.md](docs/documents.md#automatic-learning)).
  Who the bot is goes to SOUL, who the user is to USER, confirmed work in
  short to MEMORY, details to documents, reusable procedures to skills, and
  outstanding work to tasks; in a chat this is guidance to the model.
  **Capture** replaces the idle review: 2 minutes after a bot's newest
  direct-chat reply, or once 6 turns wait, one isolated model run without
  tools proposes facts. The engine keeps only those with a word-for-word
  quote from the user's own message, which does not prove that the fact
  follows from it, and files them in MEMORY or in documents by subject.
  **Consolidation** then, and hourly, archives replaced and expired notes,
  drops repeats, and moves the oldest ones out of a full MEMORY, without a
  model. Both are on by default (`CROFFLE_IDLE_REVIEW=0` turns them off).
  **Skill Learning** is off unless `CROFFLE_SKILL_REVIEW=1`: after
  `CROFFLE_SKILL_REVIEW_STEPS` successful tool steps in a chat (10 by
  default) a run of its own may write or improve one disabled draft. It
  never enables a skill or changes one that the user made, edited, or
  enabled. None of the three writes SOUL, USER, or tasks, or reads group
  chats, channels, or tool output. With `/thread` the agent keeps up to
  4 KiB for one direct chat only, when the user asks for that; such a chat
  is left out of automatic learning for good. Migrations `0052` to `0054`.
  Not run against a real Codex or Claude Code CLI.
- One USER profile shared by every bot, engine only (owner direction,
  2026-12-20; defaults in the proposed
  [0060](docs/adr/0060-one-user-profile-shared-by-every-bot.md);
  reference in [docs/documents.md](docs/documents.md#user)): one USER
  document per engine (migration `0029`, no `bot_id`, at most 8192
  bytes, content only, created empty with nothing copied from earlier
  memories) holds durable facts the user states about themselves, such
  as their name, how to address them, and general communication
  preferences, as third-person facts. SOUL stays the bot's identity and
  voice, MEMORY its confirmed experiences and project facts, knowledge
  in documents, procedures in skills. `context` answers
  `{"soul","user","memory"}`; USER is read and edited by ID through any
  bot, without links, sources, search, or embeddings. Direct chats get
  it in the `<croffle-context>` block, refreshed after any change; the
  agent edits it there without an approval, like MEMORY; group chats
  never get it as context (their agent may still read or edit it on
  request, per the proposed
  [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md)),
  answers in Discord and Slack get it only where turned on (proposed
  [0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)),
  and automatic learning never sees or touches it. No app UI in this
  change.
- Natural replies and quiet memory steps (owner direction, 2026-12-20,
  after bots announced saves through "croffle's memory feature" or
  "profile" and then confirmed them again: introductions and a new name
  or character for the bot answered naturally and remembered quietly,
  one short confirmation only after an explicit request to remember
  succeeded, remembered facts used without naming their source, no
  announcement of quick actions, user-focused progress for long work,
  honest failures, explanations when asked, and quiet routine memory
  actions, with Hermes and OpenMausBot as methodology references;
  everything else drafted in the proposed
  [0067](docs/adr/0067-natural-replies-and-quiet-memory-steps.md)):
  the built-in skill opens with conversation guidance for every bot,
  both providers, and direct and group chats; only that guidance
  changes how replies are worded, nothing filters or rewrites reply
  text, and earlier messages stay as they are. The agent still sends
  `/doc`; a `read`, `edit`, or `link` whose `id` is its bot's own SOUL
  or MEMORY (by `bot_contexts`) or the shared USER is logged as
  `ai_tool` `/memory read`, `/memory edit`, or `/memory link`, a label
  without role, ID, or content; `/doc context` and every other `/doc`
  label, ordinary documents, search, and history included, are
  unchanged, as are approvals, `document_changed`, `ai_boundary`,
  permissions, HTTP, and the wire schema. The app shows no step for
  those three labels or `/doc context` while it runs or after it
  succeeds, live or replayed, and keeps the text around them in one
  message; failures, turns stopped or failed before a result, every
  approval, ordinary `/doc` steps (older `/doc edit` steps included,
  never guessed to be memory), and other tools still show.
- Agent tools for history, tasks, skills, and nodes, engine only (owner
  direction, 2026-12-20, to implement the reviewed first tranche;
  defaults in the proposed
  [0039](docs/adr/0039-agent-history-task-skill-and-node-tools.md);
  reference in [docs/documents.md](docs/documents.md#agent-tools-beyond-doc)):
  the agent, never a user, sends `/history`, `/task`, `/skill`, or
  `/nodes` with one JSON object as its `croffle` tool action, scoped to
  the turn's bot. `/history` searches its conversation's user messages
  and finished replies by keyword and reads one with its neighbours, as
  untrusted quoted data without dates. `/task` keeps tasks as documents
  (`metadata.kind` `task` with a state and a priority; no reminders).
  `/skill` keeps procedures as documents the agent may draft freely;
  one becomes active only when enabled at its exact version (with the
  user's approval in manual mode), any
  edit deactivates it, and every chat turn gets an index of active
  skills (titles and summaries only) before the user's message.
  `/nodes` lists approved nodes and their scopes and, through MCP
  `tools/list`, the known node tools one node offers now. The built-in
  memory skill also teaches these tools and the safe use of node and
  channel tools. There is no app UI or user command for any of them.
- Scheduled reminders and prompts, engine only (asked for by the user
  on 2026-12-20 as the second phase: reminders, scheduled execution,
  and recurring routines; one shared agent tool, PostgreSQL storage,
  and no new app view or push are drafted defaults in the proposed
  [0044](docs/adr/0044-scheduled-reminders-and-prompts.md); reference
  in [docs/documents.md](docs/documents.md#agent-tool-schedule)): the
  agent's `/schedule` tells the time (`now`) and creates, lists, and
  cancels schedules of the turn's own chat, at most 64 per chat in
  `croffle.schedules` (migration `0024`). A schedule is a reminder
  (text posted as a `reminder` event, no AI) or a prompt (a `scheduled`
  event, then a normal turn of the bot on its own model order with the
  usual tools and approvals and no `user` event), at a local time in an
  IANA zone or after a delay, once, daily, on weekdays, weekly, or every
  15 minutes or more. In manual mode every create waits for an approval
  showing the exact text and timing (by default it is stored at once),
  and a passed time is refused; cancel needs
  none; scheduled turns cannot create or cancel. A worker delivers each
  occurrence at most once, a missed one once late, skipping missed
  repetitions; revoking the approving device deletes its schedules.
  `POST /api/schedules` lists or cancels a chat's schedules from a
  device without the AI but never creates. Nothing leaves the chat:
  no app view and no push; the app shows `reminder` and `scheduled`
  events as its generic small event line.
- Check-back reminders and work between bots, engine only (asked for by
  the user on 2026-12-20 as the third phase: messages between bots,
  delegation, parallel work, gathering results, and reminders that
  come back to the work instead of only posting "1분 지났어!"; every
  detail is a drafted default in the proposed
  [0045](docs/adr/0045-check-back-reminders-and-work-between-bots.md);
  reference in [docs/documents.md](docs/documents.md#agent-tool-bots)).
  Migration `0025` adds `wake` and `original_turn` to schedules: every
  new reminder wakes the bot in the same chat as an automatic turn
  after a `check_back` event with its note, with the user's original
  request quoted for reference, to check and carry on or simply remind;
  a reminder from before keeps posting its text without AI until an
  approved `/schedule upgrade`. The agent's `/bots` lists the other
  bots, sends one a one-way message (`bot_message`), or delegates
  briefs to 1 to 4 of them at once (`assignment`), each turn in the
  target's primary chat; once all have ended, the source chat gets one
  `report` turn on their results, without polling. Each send or
  delegate is one approval in manual mode, recipients see only their
  brief, results are untrusted data, automatic turns cannot start
  handoffs or schedules, and revoking the approving device drops what
  has not started. One worker launches every automatic turn, at most 4
  at once per engine process; the app shows the four event kinds as
  expandable plain-text entries ("Reminder", "Message from another
  bot", "Delegated task", "Task results").
- Automatic approval by default, engine only (owner direction,
  2026-12-20: keep the approval system but allow everything by default
  without asking; the variable and event shapes are drafted in the
  proposed [0046](docs/adr/0046-automatic-approval-by-default.md);
  reference in [docs/security.md](docs/security.md#approval-mode)):
  `CROFFLE_APPROVAL_MODE` is `auto` while unset or `manual`; any other
  value, empty included, stops the engine. Every approval this list
  describes applies only in manual mode. In auto mode risky typed
  commands and `/computer` take the allowed route, the agent's risky
  node and channel calls are ordinary `ai_tool` calls, its SOUL changes
  ordinary `/doc` writes, and `/skill enable` and `/schedule create`
  take effect at once (`ai_tool` `/skill enable` or `/schedule create`
  and `result` `ok`) with an approved row bound to the turn's device
  and time; no approval event, card, or push is made, also in scheduled
  turns nobody watches. Authentication, pairing, node grants, the
  secret guard, validation, cancellation, revocation, and the scheduled
  turns' ban on schedule changes are unchanged; requests already
  pending stay pending. The single engine-wide mode is replaced by the
  next item.
- Approval settings per bot (owner correction, 2026-12-20: the approval
  mode must be configurable per bot, "Bot AI" becomes "Bot settings"
  with a list of bots, and choosing a bot manages its AI model order
  and detailed approvals, automatic approval staying the default;
  categories, storage, fallback, route, and layout drafted in the
  proposed [0053](docs/adr/0053-approval-settings-per-bot.md);
  reference in [docs/security.md](docs/security.md#approval-mode)):
  each bot has one policy of seven fields, all required, each `auto` or
  `manual`: `commands` (risky `/run`, `/read`, `/write`, and since the
  proposed [0062](docs/adr/0062-mcp-servers-assigned-to-bots.md) every
  `/mcp call`, connected accounts included), `computer`
  (every `/computer`, and since the proposed
  [0079](docs/adr/0079-browser-for-bots-on-a-node.md) every `/browser`),
  `channels` (risky `/say`, `/react`), `soul`
  (SOUL `edit`, `link`), `skills` (`/skill enable`), `schedules`
  (`/schedule create`, `upgrade`), and `bots` (`/bots send`,
  `delegate`). It is stored as `bot.<id>.approvals` through the
  settings registry with a `settings_changed` event, separate from
  `bot.<id>.ai`. `CROFFLE_APPROVAL_MODE` (same values and startup
  refusal) now only fills all seven for a bot without a stored policy;
  a stored policy always wins, so a `manual` install keeps asking until
  a bot is saved. The risk classifier runs first in both modes for
  typed commands and the agent's node and channel requests; what it
  allows runs without reading a policy, and every action that could be
  gated reads the bot's policy afresh, so a change applies to the next
  action, also within a running turn. Switching to Auto never releases
  a pending request. `GET /api/ai/approvals` →
  `{"bots":[{"bot_id","approvals"}]}` lists every bot's effective
  policy in ID order; `POST /api/ai/approvals` `{"bot_id","approvals"}`
  → `{"ok":true}` saves a whole policy; `GET /api/ai` and
  `POST /api/ai/settings` are unchanged. In the Settings sidebar,
  "Bot settings" is a disclosure, collapsed when Settings opens, whose
  branch lists every bot (also a single one) as a compact, indented
  entry with avatar and name (owner
  correction, 2026-12-20: the bots belong in the left sidebar, not in
  an intermediate list on the right; disclosure, entry, focus, and
  phone details drafted in the proposed
  [0056](docs/adr/0056-bots-in-the-settings-sidebar.md)). Expanding it
  opens nothing; choosing a bot shows its page on the right directly,
  titled with its name, with no list of bots or "Back to bots" (on a
  phone "Back to settings" returns to the expanded list), and holding
  "Model order" and "Approvals": "Approval mode" Auto or
  Manual sets all seven, a mix shows "Custom", and "Customize
  approvals" offers one Auto/Manual select each ("Commands and files",
  "Computer use", "Channel messages", "SOUL changes", "Skills",
  "Schedules", "Bot handoffs"), each change saved at once.
  Searching "Model order" or "Approvals" opens the
  open chat's bot (else the first; not offered without bots) and
  expands the branch. Auth,
  scopes, the secret guard, group-chat and automatic-turn limits, and
  the approving identities are unchanged.
- Sending during a reply and paged history (owner direction,
  2026-12-20: send in the middle of a reply, load earlier history by
  scrolling near the top so the first load uses less server and client
  memory, and a composer that messages below do not move; defaults in the
  proposed
  [0037](docs/adr/0037-send-during-a-reply-and-paged-history.md)): the
  composer sends while a reply streams. The engine keeps a session's
  follow-ups in memory, at most 8 per session with the running one
  (else `limited`), and answers them one after another, first in, first
  out, without interrupting the running reply or running two CLIs for
  one session; Stop cancels only the running reply. Plain chat is
  stored, and seen by every device, at once as its `user` event; a node
  action is stored when its turn comes. The turn that answers a stored
  follow-up writes no second `user`: its `ai_started` text is that
  `user` event's cursor (otherwise empty, as before, except in a group
  batch). Follow-ups are not
  resumed after an engine restart or answered once their device is
  revoked; their `user` events stay unanswered. A socket starting at
  cursor 0 gets the latest 100 events (plus running turns' starts and
  up to 40 pending approvals) instead of the whole log;
  `POST /api/chat/history` returns up to 40 earlier or later events of
  one session. The app loads earlier messages as the reader nears the
  top, without moving the view, keeps a bounded window of the open
  conversation that loads newer pages again on the way back down, and
  stores nothing on the device. Composer feedback sits above the field,
  out of the layout flow.
- Steering a running reply (user request, 2026-12-20: a message sent
  during a reply should steer it, not only wait in a queue; defaults in
  the proposed [0065](docs/adr/0065-steering-a-running-reply.md)): a
  plain chat message sent over the WebSocket, still stored at once as
  its `user` event, is offered to the running turn when that turn
  answers the message directly before it in the queue, sent over the
  WebSocket from the same still active device with the same account and
  model choice, and the message addresses exactly that bot (in a group,
  one member alone, never `@all` or several; in a batch only that
  member's turn; without a mention, the lead), is no node action, and
  Stop was not pressed. One offer is open at a time; waiting and offered messages count toward
  the limit of 8. Codex takes it through `turn/steer` for the running
  turn; Claude Code through a further stream-json user message. When
  the CLI takes it, the engine appends `ai_steered`
  (`<user cursor>:<offset>`, the offset counted like `ai_boundary`'s)
  and the same turn goes on, with no second `ai_started`. A refused or
  undelivered message stays in its place and is answered later as a
  follow-up; one written to the CLI without a clear answer is never
  offered or answered again, and the sender gets `error`
  `unavailable`. Automatic turns, sends outside the WebSocket, and the
  asked member's turn of 0054 are never steered. The app shows the
  user's message at that offset, splitting the reply around it like a
  tool step's boundary, without a badge or extra row.
- Active devices and removal on revoke (the owner asked on 2026-12-20
  for details that tell devices apart, such as an IP address or device
  information, and a much cleaner Devices list, then directed that
  revoked devices are not listed at all and are deleted from the
  database; defaults drafted in the proposed
  [0042](docs/adr/0042-device-list-details.md)): a revoke, in the app
  or with `croffle-engine revoke`, deletes the device's or node's row
  with its key hash and details, and a node's grant with it. History
  (events, bots, approvals, grants given, settings, document versions,
  skill approvals) keeps the device's number in `croffle.actors`, a
  table of numbers only that are never reused; nothing else about a
  removed device is kept. Revoking a removed number succeeds again; a
  number never issued is still `invalid`. Migration `0023` registers
  every existing number and deletes the rows revoked before it, and
  the database turns a revoke by an engine from before it into the
  same deletion. `GET /api/devices` returns active entries only as
  `{"id","kind","paired_at","last_ip","client","last_connected_at"}`
  plus a node's `name` and `hostname` since the proposed
  [0072](docs/adr/0072-node-names.md) (times in Unix milliseconds,
  `last_connected_at` `null` until a connection), and the revoke answers
  `{"id"}`; `croffle-engine devices` prints `id kind active` per active
  entry. `client` is a fixed coarse label such as "Chrome on macOS" mapped
  from the `User-Agent` header, which is never stored. Pairing records the
  admitted client address and label; each authenticated `/ws` device
  or `/node` node connection replaces them and the connection time.
  Only the latest values are kept, until the row is deleted; there is
  no history. Rows from before the upgrade show nothing until they
  connect again, and nodes have no label. Settings → Devices lists
  this device first, then the other active ones, with no revoked
  section (the separate Devices shortcut at the foot of the left pane
  was removed as redundant at the user's request, 2026-12-20); an
  entry shows its client icon and
  label, the last connection's time and address, or else the address
  it paired from, and when it was paired. Active means the key is
  still accepted, not that the device is online; nothing shows an
  online state. The address may be a NAT, VPN, or proxy address, and
  the label is not proof of the device.
- Flat Chats, optional folders, and a helper model (owner direction,
  2026-12-22: Chats was too complicated; one flat list like browser
  tabs, folders only to sort, a button that organizes with a light
  model, and a new chat that starts with whom to write to; mechanics
  drafted in the proposed
  [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md)):
  "Chats" lists all direct and group chats side by side, each with
  its bots' avatars, title, and live state, "Pinned" ones first. An
  archive icon archives a chat; "Undo" in a notice that floats at the
  bottom of the list, directly above "Settings", brings it back, and `×`
  only dismisses the notice (owner correction, 2026-12-22). A bot's
  unused "General" chat stays hidden until something happens in it,
  handoffs included but channel messages not. Folders are optional, one
  level deep, and hold chats of any bots; they change nobody's context.
  One manual order over chats and folders is kept in the engine. Moving
  is dragging (a long press on touch) or Ctrl+X/⌘X and Ctrl+V/⌘V, and
  Alt+Up and Alt+Down reorder; there is still no Move button, menu
  item, or dialog. "New chat" shows a centered draft: "To" (single bots
  only: the bot used last, or several for a group chat with the first as
  lead), the message, and the account and model choice. A group exists
  only as a conversation, not in the app or the database besides (owner
  direction, 2026-12-22): choosing the same bots again always starts a
  new, independent chat. The chat is created only when the
  first message is sent, and a failed send keeps the text; the draft
  lives in page memory. Creating a bot ("New bot", or "Create a bot"
  while there is none) opens this draft on that page only, with just the
  new bot under "To" and the cursor in the message field; text not sent
  yet stays, and "Chats" shows no row for the bot until the first message
  is sent (asked for by the user, 2026-12-22). A failed creation, or a bot
  made on another device, does not change the open page.
  The engine names each new chat, direct or group, in the background
  from its first message, once; a rename by hand always
  wins, and until it has a title the chat shows the start of its first
  message. The agent's `/chat` action is removed. "Organize" files loose
  chats into folders by their titles: at most 150, never pinned or
  archived ones or ones ever moved by hand, leaving unrelated chats
  alone; the last one can be undone for an hour unless its result was
  changed by hand. Chats the helper leaves out are then grouped in the
  engine by telling words they share; only there does a chat still
  titled "New chat" count, by the excerpt the list shows (drafted, not
  owner-approved). Both jobs use one engine-wide **helper model**,
  Settings → Other → Helper model (`GET`/`POST /api/ai/helper`, setting
  `ai.helper`): Automatic prefers a signed-in Codex account that offers
  Luna, then any signed-in account's default model; a chosen account is
  never replaced by another. So each new chat's opening message, and the
  saved titles Organize offers, but no excerpt, also go to the helper's
  account. All archived chats are listed, to restore, in Settings →
  Other → Archived chats.
  Migration `0039_flat_chats.sql` keeps every chat, member, and history
  and flattens the folders; `0040_chat_organized.sql` stores the last
  Organize for its undo; `0048_independent_chats.sql` drops the group
  record and name behind group chats, keeping every chat, member, and
  history (one still titled "General" takes its group's name).
- Chat explorer and group chats (owner direction, 2026-12-20: several
  chats per bot, bots in the sidebar opening their chats like folders,
  folders inside folders, group chats, a VS Code Explorer-like left
  pane without the Activity Bar or tabs, and, as the chosen scope,
  search, pins, archiving, and moving with group chats where a lead bot
  answers unless an `@` mention names another bot and no bot's private
  memory is shared automatically; later that day a simpler folder
  design with no Move button, menu, or dialog, chats and folders
  dragged directly on desktop and mobile; defaults in the proposed
  [0047](docs/adr/0047-chat-explorer-and-group-chats.md); the tree of
  bots and groups of
  [0066](docs/adr/0066-one-chats-list-with-group-chats-as-roots.md) was
  replaced by the flat list above on 2026-12-22). Each chat
  is a real engine session with its own history and replies. Migration
  `0026_chat_explorer.sql` keeps one primary "General" chat per bot
  (still the one `GET /api/bots` lists). `GET`/`POST
  /api/chat/tree` read and change the list for every device (titles 1 to
  80 characters through the secret guard, at most 4096 chats and 1024
  folders), and each change is a `chat_tree` event without text; the app
  stores nothing about chats on the device. Archiving only hides, never
  deletes: an archived chat, or one in an archived folder, is absent
  from the list and search, and its conversation stays hidden until it
  is restored. This is a view rule of the app, not access control (asked
  for by the user on 2026-12-20; defaults in the proposed
  [0057](docs/adr/0057-archived-chats-in-settings.md)). A group chat
  has 2 to 64 fixed members, one of them the lead. A message
  without a leading mention is answered at once by the lead, which can
  bring in other members without writing a mention, a "shadow mention"
  (owner direction, 2026-12-22; defaults in the proposed
  [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md)): its
  turn uses the agent's `/room call` with members' IDs or `all`, without
  a brief. The called members answer together right after its reply, each
  as a group turn on the user's message with that reply in the room
  transcript, to add their own part, and call or ask nobody. A bot
  mentioned alone may do the same; in any other turn the call is refused.
  A reply that failed, was stopped, or came out empty brings in nobody.
  To judge who fits, such a turn also gets short excerpts of the other
  members' SOUL, so they reach that bot's provider. The guidance is to
  call only when others really fit; most messages need nobody else. The
  chat shows no step for a call unless it failed. A message may instead
  start with one or more mentions: `@Name`, `@#<id>`, or `@all` (exactly
  lowercase, every member, lead first; a member named `all` is reached
  by ID).
  Every addressed member answers once, in order of first mention and
  all at the same time (owner direction, 2026-12-20: `@all` and
  several mentions, with real concurrent replies; defaults in the
  proposed
  [0064](docs/adr/0064-several-group-members-answering-at-once.md)).
  An unknown or ambiguous mention anywhere in the leading mentions
  refuses the whole message, and a later `@` is plain text. The
  message is stored once, and its replies run as one batch that is the
  chat's one current reply: later messages queue until all of it ends,
  each reply fails or expires on its own, and Stop stops the whole
  batch ("Stop all replies" while several run). A typed node command
  or a model choice never goes to several members; with several, each
  uses its own saved model order. In the app, typing `@` at the
  start of a group message, or after earlier leading mentions, lists
  the matching participants above the field, then "Everyone (@all)"
  (arrow keys and Enter pick one, Escape closes); each leading mention
  has a soft blue background in the field, in sent messages, and in
  replies that start with one; under the field stands only the account
  and model choice, and nothing with several addressees (asked for by
  the user on 2026-12-22); with several, a
  typed command cannot be sent ("A command goes to one participant.
  Mention only one.", above the field); and a leading
  `@` that names no member shows no error but cannot be sent ("No
  matching participants" when nothing matches); later `@`s and direct
  chats are unchanged (asked for by the user on
  2026-12-20; drafted notes in the proposed
  [0047](docs/adr/0047-chat-explorer-and-group-chats.md)). A bot that
  alone answers a user's message may also ask other members in the room
  by starting its finished reply with their mentions (or `@all`, itself
  skipped) and a question; they then answer at once,
  each as another group turn on the user's message (its `ai_started`
  names that `user` event under the member's own `bot_id`; no new
  event), and ask nobody further. Members both called and mentioned
  answer once. Replies to a message that several
  members answer never ask anyone, so a message gets at most two
  waves of replies (asked for by the user on 2026-12-20; defaults in
  the proposed
  [0054](docs/adr/0054-one-visible-question-between-group-members.md)
  and [0064](docs/adr/0064-several-group-members-answering-at-once.md)).
  A group turn is a fresh CLI
  session on the answering bot's own model order with its SOUL, the
  member names, and at most the 40 newest room messages (24 KiB),
  marked untrusted; MEMORY, the shared USER profile, other documents,
  and direct chat history are never given to it automatically, and
  automatic learning skips group chats. Otherwise the answering bot has
  exactly what it has in a direct chat (owner direction, 2026-12-20:
  the same permissions, with no separate handling; defaults in the
  proposed
  [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md)):
  every `croffle` tool, the built-in guidance and memory skill, its
  active skill index, and its own approval policy, so a Manual
  category still asks and a group approves nothing on its own. On
  request it may read or edit its MEMORY, documents, skills, or USER,
  and its tool steps and its answer show in the room. A typed command
  after a leading mention (`@Name /run ls`) is that member's, under its
  policy, and the account and model choice applies to the bot the
  draft names. Schedules made in a group are delivered there and
  run as the bot that made them; `/bots` briefs go to the target bots'
  primary chats, and the report returns to the group. `/history` reads
  only the current chat, a group included.
  The narrow chat's "Back to bots" is now "Back to chats", and the
  screen preview starts over per chat. Older engines assume one session
  per bot: stop them before creating a second chat or a group chat.
- Replies split at tool calls, compact tool steps, smooth streaming,
  and interrupted turns
  (owner direction, 2026-12-20: tool steps read "Doing something…" and
  then "Did something.", start collapsed, and take much less room; text
  the AI writes after a tool appears as a new message; reply text is
  written out smoothly instead of in chunks, following OpenMausBot as a
  methodology reference; defaults in the proposed
  [0048](docs/adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md)):
  right before a tool call runs, and after the text released so far is
  stored, the engine appends `ai_boundary` when the reply has grown
  since its last one; it splits the reply only where a tool event
  (`ai_tool`, a bot's `approval_requested`, or the `result` or `error`
  of a call refused before it was logged) follows it before the next
  boundary or the ending, since a call refused before
  anything is logged leaves a boundary alone. Its text is the decimal
  UTF-16 length of the complete reply before the call, counting text
  the secret guard still holds back; it carries no tool name, arguments,
  or reply text, and a call before any text or right after another call
  writes none. Before the call the guard releases a held last word that
  is ordinary text and cannot still begin a credential, so the text
  before a tool is stored in full; a credential-shaped or ambiguous end
  stays held, with the same offsets and no new approval.
  `assistant_part` and `assistant` are unchanged, nothing runs again on
  replay, and `/history` and automatic learning ignore it.
  The app shows a turn as its messages and tool steps in log order,
  split at those offsets in the final text even after it drops a
  completed turn's pieces, so text the guard held across a call stays
  with the message before it; still one turn, one Stop, and one ending,
  with a failure after a tool shown after it. A turn from before this
  change is split at the visible `ai_delta` text before each tool call
  or bot approval, which is inexact when the guard held text across it;
  when compacting such a completed turn the app turns those pieces into
  boundary markers in its memory, and only a turn whose start is not
  loaded keeps its raw pieces. Each AI tool call is one line
  ("Checking time…", then "Checked time"), which opens only when there is
  more to read ([0081](docs/adr/0081-tool-steps-in-plain-words.md), see
  "Tool steps in plain words" below); a call without a result in a
  stopped or failed turn says so and never reads as done, and pending
  approvals stay open and actionable. While a reply is open and has no
  visible text after its last step, one waiting bubble with moving dots
  (still with reduced motion) stays at its end, during and after tool
  calls, until text takes its place or the turn ends; the answering
  bot's avatar, with its name in a group chat, stands once at the start
  of its run of messages and tool steps, also when a tool step or group
  comes first (reported by the user on 2026-12-22; drafted note in
  0048). Live reply text, and the end of a
  successful reply, is revealed smoothly by whole graphemes, each piece
  in full at most about 400 ms after it first shows, and the text
  before a tool step or approval shows in full as soon as that step
  appears; history, reopened chats, Stop, failures, and reduced motion
  show text at once.
  The owner also reported replies failing mid-way with "Reply failed ·
  The AI provider did not answer or timed out." after successful tool
  calls; these were `pnpm dev` engine restarts during the reply, which
  startup recovery recorded as `unavailable`, not the AI provider. A
  turn an earlier engine process left open now fails with `interrupted`
  at startup (tool calls are not repeated; handoff jobs record
  `interrupted`), and `unavailable` keeps its other meanings. After a
  successful build, `pnpm dev` now sends the engine `SIGUSR1` and waits:
  the engine keeps serving, answers what is pending and messages sent
  meanwhile, starts no scheduled or automatic turn, and exits once
  nothing is pending, so a reload no longer cuts a reply; `SIGTERM`,
  Ctrl-C, and the Compose stacks still stop at once.
- Grouped tool steps, display only (the user suggested on 2026-12-22
  that three or more tool calls be grouped automatically and listed on a
  click; everything else drafted in the proposed
  [0073](docs/adr/0073-grouped-tool-steps.md)): one or two tool steps in
  a row show as before; from the third on, they show as one closed group
  that opens, by click or keyboard, to the same steps in order. Only
  steps of one bot with nothing visible between them are grouped:
  messages, date dividers, approvals, and any other entry end the row,
  and memory steps that are not shown do not count. The closed line tells
  how many calls there are and whether any is running or failed, and
  never presents a stopped, unknown, or not loaded outcome as a success.
  When the number of calls grows, it rises softly into place, and the
  line widens or narrows smoothly as a status such as "Running…" comes or
  goes; nothing moves when the group first shows or with reduced motion.
  A group the user opened stays open as it grows.
- Tool steps in plain words, display only (the user asked on 2026-12-22
  for more descriptive steps, without who ran them and without croffle's
  internal commands shown as commands that were run; everything else
  drafted in the proposed
  [0081](docs/adr/0081-tool-steps-in-plain-words.md)): computer and
  browser steps name the action ("Checking the screen…", then "Checked
  the screen" or "Couldn't check the screen"), with a general phrase for
  an unknown one. No step shows its internal command, the bot, or the
  node. A step with nothing more to read is a plain line; a file, a
  message sent to a linked room, channel output (external text still
  marked untrusted), the reason of a failure, or a missing result can be
  opened.
  Approval cards, node actions typed in chat, events, and logs are
  unchanged, except for the AI's shell commands (next entry).
- Shell commands the AI runs on its own, kept out of the shared log (the
  owner said on 2026-12-22 that long commands are unreadable and asked
  whether secrets could be exposed; the answer is drafted, not approved,
  in the proposed
  [0088](docs/adr/0088-shell-commands-kept-out-of-the-shared-log.md)): a
  `/run` of the AI that needs no approval is logged as `ai_tool`
  `/shell <op>` (`tests`, `build`, `lint`, `status`, `diff`, `search`,
  `list`, or `command`) and a `result` `Command succeeded`, `Command
  failed`, or `Command finished`, or an `error` fault code, without the
  command, its arguments, the node, or any output. The chat shows, for
  example, "Ran tests" or "Ran a command", and hides the command and
  output of older steps as far as it can match them. Steps that overlapped
  a command read "outcome unknown", without their results, since the app
  cannot match these. The command runs as before, and the AI gets its
  output as before. A `/run` typed by the user, one that waits for an
  approval, file actions, and the AI's own replies are stored and shown as
  before. Records from before the change are not rewritten or deleted and
  still reach paired devices.
- Built-in screen on macOS nodes (owner direction, 2026-12-20: a Mac
  node needs no VNC server; it captures the screen with ScreenCaptureKit,
  takes the user's "Take over" input as `CGEvent`s, and builds the RFB
  stream itself for the existing relay and noVNC viewer, while the AI
  agent keeps Cua Driver and the Linux VM keeps VNC; defaults in the
  proposed [0051](docs/adr/0051-built-in-screen-on-macos-nodes.md)):
  on macOS without `CROFFLE_VNC_PORT`, `croffle-node run` answers a
  granted screen stream from the primary display, scaled within
  1280 × 800 points (RFB 3.8, security None, Raw or Zlib, no
  clipboard), and offers `screen` when `CROFFLE_NODE_SCOPES` is unset;
  the app's Screen grant is still required. Screen Recording is needed
  when the first stream opens and Accessibility on the first takeover
  input; without Accessibility the stream ends and nothing is posted.
  A valid `CROFFLE_VNC_PORT` selects the old VNC relay and an invalid
  one refuses every stream. Leaving "Take over" sends a release-all
  key-up (X11 `VoidSymbol`) to this built-in desktop only. Building it
  needs Apple's Swift tools 5.9 or later and a macOS 14 SDK; the screen
  needs macOS 14 or later. The Linux quality runner covers only the
  portable RFB, encoder, and input mapping code.
- AI screen observation (owner direction, 2026-12-20, after the agent's
  `/computer@7 {"action":"screenshot"}` was refused: the AI sees real
  images through Cua Driver, of the desktop, a window with its
  accessibility tree, and a zoomed region, acts with the existing
  inputs, and checks the result; no new VNC, the people's macOS viewer
  unchanged; defaults in the proposed
  [0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md)):
  the node offers `computer_observe` beside `computer` (same `screen`
  scope and absolute `CROFFLE_CUA_DRIVER`) with `screenshot`,
  `list_windows`, `get_window_state`, and `zoom`; captures are capped at
  1280 pixels on the long edge, and the pointer inputs' `x`/`y` are now
  pixels of that capped desktop screenshot. A successful capture
  carries one PNG or JPEG of at most 4 MiB in the `result` frame's
  `data` (frames up to 4 MiB + 128 KiB); the engine passes it to Claude
  Code or Codex as an image beside the guarded text. Only the agent can
  observe, under the bot's "Computer use" approval; typed in chat it is
  `invalid`. Events record only "Screen observed" or "Screen observation
  failed"; images stay in the CLI's own session transcript. Not run
  against a real Cua Driver, desktop, or model.
- Cua Driver bundled with Mac nodes (owner direction, 2026-12-20: ship
  Cua Driver with the Mac node if licensing allows; the licence check
  and everything else drafted in the proposed
  [0069](docs/adr/0069-cua-driver-bundled-with-the-macos-node.md)):
  `node/install-macos.sh` installs `/Applications/CuaDriver.app` from
  the pinned, unmodified official Cua Driver 0.78.0 darwin-universal
  release (SHA-256 and Cua AI's signature, identifier, and team
  checked; another or an older app is never replaced) and the node with
  `cargo install --locked --force`, from a checkout. AI control stays off
  unless the user starts `croffle-node run --computer-use` (macOS only,
  `CROFFLE_CUA_DRIVER` ignored); plain `run` keeps the old
  `CROFFLE_CUA_DRIVER` rule. The user grants the driver's macOS
  permissions; the installer changes none. Linux and Windows unchanged.
  Not run on a real Mac.
- Ready-to-run Mac bundle and visible AI cursor (owner direction,
  2026-12-22: one folder with the compiled node and the intact, signed
  `CuaDriver.app`, no installation, macOS permissions held by Cua Driver,
  and Cua's own cursor on screen; the rest drafted in the proposed
  [0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md)):
  `image/package-macos.sh`, run on a Mac, builds
  `croffle-node-<version>/` with `croffle-node`, `CuaDriver.app`,
  `LICENSE`, and `licenses/` for one processor type, instead of the
  earlier source package. `./croffle-node run --computer-use` uses the
  checked app beside it before the one in `/Applications`, runs its
  service while the node runs, and refuses actions until that service
  has its own macOS permissions. With either signed app Cua's AI cursor
  stays visible between inputs; the real pointer still moves. "Add node"
  shows these commands without an install step or a download link. The
  manual workflow `.github/workflows/macos-node.yml` can build both
  processor types as artifacts. Nothing is published, notarized, built,
  or run on a real Mac, and the workflow has never run.
- Node names (the owner asked on 2026-12-22 that a node's name default to
  its hostname and be changeable; the rest drafted in the proposed
  [0072](docs/adr/0072-node-names.md)): the app shows the user's name for
  a node, else its full host name, else "Unnamed node". The node sends the
  host name only in the authenticated `auth` frame, and only to an engine
  that announces it takes one, so it is known from the first
  `croffle-node run`, not from pairing. Migration `0034` keeps both; a
  reconnect replaces the host name and never the user's name, which
  Settings → Nodes and Settings → Devices change
  (`POST /api/nodes/{id}/name`) and an empty field clears. Commands and
  grants still use the number, and the agent's
  `/nodes` shows no names. Not run on a real Mac.
- Names instead of internal IDs (the owner directed on 2026-12-22 that the
  app need not show IDs, in every feature; the rest drafted in the
  proposed [0083](docs/adr/0083-names-instead-of-internal-ids.md)): the
  app shows bots, devices, nodes, connections, and the like by name, or
  by what is known about them, and never by the ID croffle gave them, also
  not in errors or to a screen reader. Equal names in a list are numbered
  in its order, "Helper (1)" and "Helper (2)", and a mention is shown by
  name. Page addresses keep their numbers. IDs of other services that
  Settings asks for, custom model IDs, message text, commands, and
  approval requests are shown as they are. The API, the wire format, the
  agent's tools, and the operator commands still use the IDs.
- A browser for each bot (owner-approved direction, 2026-12-22:
  agent-browser on a node, `/browser` for the AI, a `browser` scope, a
  persistent profile per node and bot, a live view with take and return
  of control, provided through Docker Compose; the rest drafted in the
  proposed [0079](docs/adr/0079-browser-for-bots-on-a-node.md)):
  `deploy/compose.browser.yaml` adds a node that offers only `browser`,
  with agent-browser 0.45.0 and Debian's Chromium, paired and granted like
  any node. The scope is bit 8 (migration `0041`), never offered or
  preselected by default, and `GET /api/nodes` adds `effective`. The agent
  works on page elements (`snapshot`, `click` `@e1`, `fill`, and so on)
  under the bot's "Computer use" approval; events record only the node,
  the action's type, and whether it worked, and since the proposed
  [0082](docs/adr/0082-one-screen-for-computer-and-browser.md) that it
  was sent (`ai_screen`). "Browser" in the switch of "Screen" shows the
  same browser through
  `GET /api/nodes/{id}/browser/{bot}`, view-only until "Take control",
  which makes the bot's browser actions wait until "Return control". The
  desktop Screen, its takeover, and Cua Driver are unchanged.
- Date dividers (the user asked on 2026-12-20 for a date divider when
  the day changes in a chat; defaults in the proposed
  [0052](docs/adr/0052-date-dividers-and-event-times.md)): migration
  `0027` adds `created_at_ms` to `croffle.events`, the database clock
  in Unix milliseconds when an event is appended; the engine always
  stores that time and ignores any it is given. Events from before it
  read 0 (unknown) and stay undated; nothing is backfilled or guessed.
  The wire `Event` carries it as field 8 (0 to 8 640 000 000 000 000),
  on the socket and in `POST /api/chat/history` as `created_at_ms`,
  which the app reads as unknown when an older engine leaves it out.
  In direct and group chats, live and paged, the app dates each entry
  by the event it is already keyed by and shows the full date in the
  device's language and time zone above the first entry of each later
  day than the latest dated one above it: never above the first dated
  entry loaded, and never for an undated entry. The time of day beside
  a live message is still its arrival on this device, replayed
  messages still show none, and the agent's `/history` still has no
  dates.
- Phone chat (the user said on 2026-12-20 that the app is still awkward
  on an iPhone, especially in Safari; defaults in the proposed
  [0059](docs/adr/0059-phone-chat-in-the-visible-screen.md)): the app
  and dialog scrims fill only the visible area, read from the Visual
  Viewport API into one constructed style sheet (fallback `100dvh`), so
  the composer and dialogs sit above the iOS keyboard; the page does
  not scroll as a whole, pinch-zoom still works, and popovers, popups,
  Settings, and the copy toast stay in view. Below `sm` messages are
  16px with tighter spacing and margins; the chat header is 56px below
  `sm` and on touch screens below `lg`. The log shrinks so the composer
  is never cut off, and on very short heights the message field caps
  its own height so some of the thread stays visible. Enter still sends
  and Shift+Enter adds a line (the
  on-screen Return key reads "Send", so it has no new-line key); an
  Enter that only ends a composition sends nothing; tapping Send or Stop
  keeps focus and the keyboard where they were; group chats on a phone
  put Formatting and Mention under the field. Not tried on a real
  phone or in Safari.
- MCP servers assigned to bots (owner request, 2026-12-20: register MCP
  servers in Settings and assign each to some bots or to all bots;
  everything else drafted in the proposed
  [0062](docs/adr/0062-mcp-servers-assigned-to-bots.md); reference in
  [docs/documents.md](docs/documents.md#agent-tool-mcp) and
  [docs/security.md](docs/security.md#mcp-servers)): Settings →
  Connections → MCP servers lists the registered remote MCP servers;
  "Add server" opens the "Add MCP server" dialog over Settings, for a
  name, an endpoint URL, and access. Access, also changed from a
  server's row, is one of two buttons: "Selected bots" (the default;
  new bots are not added), with a checkbox list of bots, or "All bots",
  which includes bots created later; a server with no bots is kept but
  disabled. Assignments save at once (back from all bots to selected
  bots with none checked); switching to all bots and removing ask
  first. The engine keeps them
  in the setting `mcp` (migration `0030`; at most 32, names unique,
  name and URL fixed, IDs random and never reused) behind
  `GET`/`POST /api/mcp`, with a `settings_changed` event `mcp`. The
  engine itself is the MCP client over Streamable HTTP, without
  authentication or local (stdio) servers, and the CLIs' own MCP
  configuration stays unused: the agent's `/mcp` action lists the bot's
  assigned servers (`list`), reads one's tools (`tools`), and calls a
  tool (`call`). Every call follows the bot's "Commands and files"
  approval (Auto by default; Manual shows server, URL, tool, and exact
  arguments), and the assignment, turn, and devices are checked again
  right before each request. Only public HTTPS servers connect, with
  their resolved addresses checked and pinned, unless the operator lists
  an exact private URL in `CROFFLE_MCP_ENDPOINTS`. Tool answers are
  bounded, filtered, untrusted data and never stored in events.
- OAuth sign-in for MCP servers (owner request, 2026-12-20: support
  authentication tokens for these MCP servers, based on OAuth; the
  owner's rule that no token reaches PostgreSQL stays; everything else
  drafted in the proposed
  [0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md); reference in
  [docs/security.md](docs/security.md#mcp-servers)): a registered
  server may be signed in from its row in Settings → Connections → MCP
  servers ("Sign-in"), optionally with a public client ID and scopes,
  through the OAuth authorization code flow with PKCE `S256` in a new
  browser tab; servers without a sign-in work as before. The engine
  discovers the authorization server (RFC 9728, RFC 8414, OpenID
  Connect), checks issuer and resource, registers itself as a public
  client when no client ID is given, and receives the code at
  `/api/mcp/oauth/callback` on its own `https` or loopback origin. One
  sign-in serves every bot the server is assigned to. Access and
  refresh tokens are AES-256-GCM files under `mcp-oauth/` on the
  `ai-profiles` volume, encrypted with a key derived from the **engine
  secret key**
  ([0078](docs/adr/0078-one-engine-secret-key.md), proposed);
  migration `0033` holds only metadata and the SHA-256 of a
  flow's `state`. Tokens refresh before expiry; a `401` is not retried;
  `GET`/`POST /api/mcp/oauth` report `none`, `connected`, or
  `reconnect` and start, cancel, or disconnect; disconnect forgets the
  sign-in without revoking it at the provider, and a manual approval
  of a signed-in call says so.
- Optional integrations through Composio (owner approval, 2026-12-22, of
  [0070](docs/adr/0070-optional-integration-providers.md), with the
  project API key typed directly in Settings; finer details drafted;
  usage in [README.md](README.md#integrations-composio), reference in
  [docs/documents.md](docs/documents.md#connected-accounts) and
  [docs/security.md](docs/security.md#integrations)): Settings →
  Connections → Integrations takes a Composio project API key and a
  name, then signs in to apps on Composio's page in a new tab. Several
  projects and several accounts of one app fit side by side (at most 16
  and 64), and each account has its own label and bots. A bot reaches its
  accounts through the same `/mcp` as MCP servers. With several accounts
  of one app, or one left after losing the others, it must ask: its first
  call waits for a card in the chat, the answer holds for that turn only,
  and scheduled and other automatic turns end that call instead. No call
  is ever moved to another account, and "Commands and files" approvals
  apply after the choice. The engine is the only client, pins each call
  to one account and one tool, and seals each API key with a key derived
  from the **engine secret key**
  ([0078](docs/adr/0078-one-engine-secret-key.md), proposed) in
  `integrations/` on the `ai-profiles` volume. The key can be entered over
  plain HTTP too, with a note in the app
  ([0084](docs/adr/0084-integration-and-channel-credentials-over-http.md),
  proposed). Connections that already exist in the project can be added
  without a new sign-in, one by one, each with its own label and bots;
  croffle checks their owner and only ever forgets them, never revokes,
  deletes, or reconnects them
  ([0091](docs/adr/0091-use-existing-composio-connections.md), proposed,
  owner-directed). Migrations `0035`, `0037`, and `0055` hold metadata
  only. Without a profile nothing is contacted.
  Written from Composio's documentation and not run against a real
  project or account; stage 1 of the ADR (showing isolation with two real
  accounts) is outstanding.
- Channel connections (owner direction, 2026-12-22: one Discord or Slack
  bot is one croffle bot and receives for it, other bots may post through
  it when allowed, platform actions are internal agent commands taught by
  a skill, webhooks are one-off channels, answering rules are easy to set
  per provider, and a bot can write first; everything else drafted in the
  proposed [0076](docs/adr/0076-channel-connections-owned-by-one-bot.md);
  setup and reference in [docs/channels.md](docs/channels.md), risks in
  [docs/security.md](docs/security.md#channel-connections)): Settings →
  Connections → Channels holds any number of Discord and Slack bots and
  incoming and outgoing webhooks, each with one owner bot, its allowed
  rooms and people, and send, react, and read grants for bots. A new
  connection only receives. Rules, per connection or per room, set what
  triggers an answer (mention, reply, keywords, or every message), where
  it goes (same place, thread, or channel), and how long a conversation
  continues without a new mention; a tester shows what a message would do
  without sending. An outside message gets one isolated AI run without
  tools or SOUL, and without MEMORY or USER unless turned on (see below),
  on the connection's own instructions, and the engine posts the answer.
  The agent uses `/discord`, `/slack`, and `/webhook`, with a built-in
  guide through `/skill read`, also from schedules. Incoming webhooks need an
  HMAC-SHA256 signature and are local-only unless `CROFFLE_PUBLIC_HOOKS`
  is set. Secrets are typed in Settings and sealed with a key derived from
  the engine's secret key
  ([0078](docs/adr/0078-one-engine-secret-key.md), proposed) in
  `channels/` on the `ai-profiles` volume; like integration keys, they can
  be entered over plain HTTP too
  ([0084](docs/adr/0084-integration-and-channel-credentials-over-http.md),
  proposed). Migrations `0042` to `0045`.
  The rooms set through the environment (M5) work as before. Not run
  against real Discord or Slack or a real webhook sender.
- Typing in channels, and channel messages kept out of the app (owner
  direction, 2026-12-22: both Slack and Discord show that the bot is
  typing, and messages handled through a channel are not visible in the
  web app; the rest drafted in the proposed
  [0087](docs/adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)):
  "Show the bot typing" is on by default for Discord and Slack.
  Migration `0051` turned it on once for existing connections; it can be
  turned off again. Discord shows its own indicator, a Slack thread the
  status "입력 중…", and Slack outside threads a message "입력 중…" that
  the answer replaces. No `channel` event, old or new, of a connection, a
  webhook, or a linked room is sent to the app, and chats made only for a
  channel (`channel_only`, migration `0050`) are not listed. The engine
  keeps all of it for answers in context and `recent`. So the results of
  incoming webhooks, and answers that failed or were held back, are
  visible nowhere. What the user starts in the app, tool steps
  included, stays visible.
- Memory in channel answers, and changing the answering bot (owner
  direction, 2026-12-22: a bot connected to a channel has to be able to
  read the owner's memory, and the bot that receives a channel's events
  has to be changeable; the rest drafted in the proposed
  [0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)):
  for Discord and Slack, two switches, off by default and separate for
  each room with its own rules, give an answer the answering bot's MEMORY
  and the USER profile, only to read and only when the sender is listed by
  user ID. Whoever reads the conversation can learn what they say; the app
  warns of that. Discord, Slack, and incoming webhook connections can be
  given to another bot without entering secrets again. That keeps grants,
  rooms, people, and rules, turns both switches off everywhere, ends
  running conversations, removes the messages kept for quoting, and drops
  waiting messages and events. No migration. Not run against real Discord
  or Slack.
- Connected apps (owner direction, 2026-12-22: AI apps outside croffle
  talk to a bot, sign in through OAuth instead of a pairing token, and
  use exactly one address, `/mcp`, with the bot chosen while approving;
  everything else drafted in the proposed
  [0077](docs/adr/0077-external-ai-apps-connect-to-a-bot.md); usage in
  [README.md](README.md#connected-apps-other-ai-apps-talking-to-a-bot),
  risks in [docs/security.md](docs/security.md#connected-apps)): the
  engine is an MCP server and its own OAuth authorization server. An app
  given `<engine origin>/mcp` opens croffle's consent screen, where a
  paired device picks one bot and the permissions. That bot is fixed for
  the connection; connecting again is the way to change it. The app can
  then, as permitted, send messages, read those sent to it, ask the bot,
  submit information, search shared notes, and request tasks and read
  their results. A question gets one isolated AI run without tools, SOUL,
  MEMORY, USER, or chats; it sees only the external profile and, if
  permitted, the shared notes. Messages, information, and tasks wait for
  the user under Settings → Bot settings → the bot → "App inbox" and
  never run or change anything by themselves. That page also shows the
  address, edits the profile and notes, narrows permissions, and
  disconnects. Works over `https`, or over plain HTTP only straight to an
  engine on the same computer, so the Compose stack needs its `https`
  profile. An app's sign-in returns to a registered `https` address or to
  `http` on `localhost` or a loopback IP address; only with a loopback IP
  address may the port differ from the registered one, and custom URL
  schemes are not supported. Migrations `0046` and `0047`. Not run
  against a real AI app.
- Not implemented: per-bot node sessions, tools for people who write from
  Discord or Slack, editing or deleting channel messages for the agent or
  the user, showing or posting the results of incoming webhooks, channel
  attachments, Telegram as a channel connection, server streams or
  notifications to connected apps, showing connected apps' items to a bot
  in its chats or in a badge, a real OLLO service
  or telemetry collector, egress filtering inside the stack, an app UI
  for bot documents, tasks, skills, schedules, or handoffs between bots,
  enabling a skill from a device, push for reminders, nested
  delegation, dates in `/history`, per-fact provenance, more than one
  wave of questions between bots per message in a group chat, stopping
  one reply of a concurrent group batch alone, changing a group's
  members, deleting chats, MCP servers that need a static token, a
  client secret, or another sign-in than OAuth, revoking an MCP OAuth
  sign-in at the provider, rotating the engine secret key, local
  (stdio) MCP servers, MCP resources and prompts, and
  any release or signed app. Not verified: any
  real Codex or Claude Code CLI
  (completing a login, signed-in status, protocols, the model lists,
  efforts, defaults, and Fast mode they report, tool exposure, error
  texts used for fallback; the automated tests use fake executables
  only; M7's script built the engine image with both CLIs and passed
  once on 2026-12-20, but it only starts and cancels the pinned logins
  without signing in; for bot documents, one manual run on 2026-12-20
  of the full Compose stack with the semantic overlay and already
  signed-in accounts covered Claude Code `/doc` and semantic search, a
  Claude Code run of the earlier idle review, and a fresh Codex session
  recalling MEMORY,
  but no Codex review, fresh sign-in, or prompt-injection test), Capture,
  Consolidation, Skill Learning, and `/thread` with any real CLI, the
  agent tools of 0039 and the active skill index with any real CLI or
  node, scheduled, check-back, bot message, assignment, report, and
  group chat turns (the lead bringing others in, questions between
  members, concurrent replies, and
  their tools and approvals included), chat
  titles and Organize by the helper model, and `/mcp` with any real
  CLI, any real MCP server on the internet, MCP OAuth sign-in with any
  real authorization server or provider page, integrations with any real
  Composio project, sign-in, or app account, connecting any real AI app
  to croffle's `/mcp`, mixing engines from before and
  after migration `0026` on one database, the
  quality of Korean semantic search beyond that run and the manual
  smoke check, the Compose stack with egress beyond that run, the
  documented egress firewall rules, a real desktop, VNC server, or Cua
  Driver (so no real screen observation, and no observation image sent
  to a real Claude Code or Codex model), the built-in macOS screen on a real Mac (capture, takeover
  input, permission prompts, Retina or several displays, or even a
  macOS build), Windows and macOS node runs (including the owner-only access
  list the node sets and checks on Windows), building or booting the VM image, any real
  Slack, Discord, Telegram, OLLO, or collector call (M5 is tested only
  against local mocks), bundling the native shell or running it on a real
  device or on macOS, Windows, iOS, or Android (a release build ran only
  on Linux under Xvfb, where it paired and stayed paired across a restart
  with a throwaway Secret Service; the quality runner only compiles and
  unit-tests it), real OS credential stores, and the web client in
  browsers other than the Chromium used by the end-to-end demo.
- Every "decided" item below is an agreed **plan**, not existing behavior,
  unless the list above says it exists. The M1 implementation defaults are
  recorded in the proposed [0014](docs/adr/0014-m1-workspace-and-tooling.md);
  the local network transport is in the proposed
  [0015](docs/adr/0015-local-network-transport-and-ingress.md); the M2
  defaults are in the proposed
  [0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md); the M3
  defaults are in the proposed
  [0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md); the M4
  defaults are in the proposed
  [0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md); the M5
  defaults are in the proposed
  [0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md); the M6
  defaults are in the proposed
  [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md); the
  M7 defaults are in the proposed
  [0025](docs/adr/0025-m7-ai-sign-in-from-chat.md); the Settings window
  is in the proposed
  [0026](docs/adr/0026-settings-window-and-autosave.md); the model
  choice and the removal of Echo are in the proposed
  [0029](docs/adr/0029-per-conversation-model-choice.md) and
  [0030](docs/adr/0030-remove-echo-provider.md); bot documents are in
  the proposed
  [0031](docs/adr/0031-bot-documents-memory-and-search.md) and the
  built-in memory skill in the proposed
  [0038](docs/adr/0038-built-in-memory-skill.md); the agent's history,
  task, skill, and node tools are in the proposed
  [0039](docs/adr/0039-agent-history-task-skill-and-node-tools.md); the
  at-a-glance rule and the first-view review are in the proposed
  [0032](docs/adr/0032-at-a-glance-ui-and-first-view-review.md); the
  ordered account and model steps are in the proposed
  [0034](docs/adr/0034-ordered-account-and-model-steps.md); Screen with
  the open conversation is in the proposed
  [0035](docs/adr/0035-screen-with-the-open-conversation.md), replaced in
  part by nodes in Settings and a floating screen in the proposed
  [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md); guided
  sign-in, the unbound Auto step, and models from the CLIs are in the
  proposed
  [0036](docs/adr/0036-guided-sign-in-and-models-from-the-clis.md); sending
  during a reply and paged history are in the proposed
  [0037](docs/adr/0037-send-during-a-reply-and-paged-history.md); chat
  Markdown and the formatting tools are in the proposed
  [0041](docs/adr/0041-chat-markdown-and-formatting.md); device list
  details and removal on revoke are in the proposed
  [0042](docs/adr/0042-device-list-details.md); scheduled reminders and
  prompts are in the proposed
  [0044](docs/adr/0044-scheduled-reminders-and-prompts.md); check-back
  reminders and work between bots are in the proposed
  [0045](docs/adr/0045-check-back-reminders-and-work-between-bots.md); automatic
  approval by default is in the proposed
  [0046](docs/adr/0046-automatic-approval-by-default.md), and approval
  settings per bot with Bot settings in the proposed
  [0053](docs/adr/0053-approval-settings-per-bot.md), with its bots in
  the Settings sidebar in the proposed
  [0056](docs/adr/0056-bots-in-the-settings-sidebar.md); the chat
  explorer and group chats are in the proposed
  [0047](docs/adr/0047-chat-explorer-and-group-chats.md), and one
  visible question between group members in the proposed
  [0054](docs/adr/0054-one-visible-question-between-group-members.md),
  with the same tools and permissions as direct chats in the proposed
  [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md),
  and several members, or all, answering one message at once in the
  proposed
  [0064](docs/adr/0064-several-group-members-answering-at-once.md),
  with the lead answering at once and able to bring in others without a
  mention in the proposed
  [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md),
  and steering a running reply in the proposed
  [0065](docs/adr/0065-steering-a-running-reply.md),
  and one "Chats" list of reorderable bot and group roots, each group
  with several chats, in the proposed
  [0066](docs/adr/0066-one-chats-list-with-group-chats-as-roots.md),
  and new chats that open at once and are named by the AI in the
  proposed
  [0055](docs/adr/0055-new-chats-open-at-once-and-the-ai-names-them.md),
  and archived chats in Settings, restored before they open, in the
  proposed [0057](docs/adr/0057-archived-chats-in-settings.md), listed
  inside Bot settings in the proposed
  [0061](docs/adr/0061-archived-chats-in-bot-settings.md), all three
  replaced in part by the flat list, optional folders, and helper model
  of the proposed
  [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md);
  the built-in screen on macOS nodes is in the proposed
  [0051](docs/adr/0051-built-in-screen-on-macos-nodes.md); date
  dividers and engine event times are in the proposed
  [0052](docs/adr/0052-date-dividers-and-event-times.md); phone chat in
  the visible screen is in the proposed
  [0059](docs/adr/0059-phone-chat-in-the-visible-screen.md); MCP
  servers assigned to bots are in the proposed
  [0062](docs/adr/0062-mcp-servers-assigned-to-bots.md), and their
  OAuth sign-in in the proposed
  [0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md); AI apps outside
  croffle connecting to a bot are in the proposed
  [0077](docs/adr/0077-external-ai-apps-connect-to-a-bot.md); integrations
  are in the accepted
  [0070](docs/adr/0070-optional-integration-providers.md); replies split
  at tool calls, compact tool steps, and smooth streaming are in the
  proposed
  [0048](docs/adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md),
  which also records interrupted turns and draining development
  reloads, with natural replies and quiet memory steps in the proposed
  [0067](docs/adr/0067-natural-replies-and-quiet-memory-steps.md) and
  grouped tool steps in the proposed
  [0073](docs/adr/0073-grouped-tool-steps.md), and their plain wording in
  the proposed [0081](docs/adr/0081-tool-steps-in-plain-words.md);
  shell commands kept out of the shared log are in the proposed
  [0088](docs/adr/0088-shell-commands-kept-out-of-the-shared-log.md);
  Cua Driver bundled with Mac nodes is in the proposed
  [0069](docs/adr/0069-cua-driver-bundled-with-the-macos-node.md), and
  the ready-to-run Mac bundle with its AI cursor in the proposed
  [0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md);
  node names are in the proposed [0072](docs/adr/0072-node-names.md); a
  browser for each bot is in the proposed
  [0079](docs/adr/0079-browser-for-bots-on-a-node.md), and one Screen for
  computer and browser in the proposed
  [0082](docs/adr/0082-one-screen-for-computer-and-browser.md);
  continuing work in the same window and tab is in the proposed
  [0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md); names
  instead of internal IDs in the app are in the proposed
  [0083](docs/adr/0083-names-instead-of-internal-ids.md); entering
  integration and channel credentials over plain HTTP is in the proposed
  [0084](docs/adr/0084-integration-and-channel-credentials-over-http.md);
  using connections that already exist in a Composio project is in the
  proposed [0091](docs/adr/0091-use-existing-composio-connections.md);
  typing in Discord and Slack, and channel messages kept out of the app,
  are in the proposed
  [0087](docs/adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md);
  changing the answering bot of a channel, and memory in its answers, are
  in the proposed
  [0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md);
  Capture, Consolidation, Skill Learning, and notes for one chat are in the
  proposed
  [0090](docs/adr/0090-capture-consolidation-and-skill-learning.md);
  security boundaries of the code are in
  [docs/security.md](docs/security.md#implementation-boundaries).

## Decided

All of the following ADRs have status `accepted`: an agreed direction,
which says nothing about implementation (see
[Current status](#current-status) for that). Proposed ADRs are listed
under [Undecided and proposed](#undecided-and-proposed) instead.

| ADR | Summary |
|---|---|
| [0001](docs/adr/0001-product-scope-and-architecture.md) | The engine is the brain (bots, chat, memory, routines, channels, serves the web UI); nodes are the hands (screen, browser, shell, files). Nodes connect outbound to the engine and expose Computer Use as an MCP server. Only the engine port is exposed; port forwarding is required and there is no relay tunnel. |
| [0002](docs/adr/0002-engine-runtime.md) | The engine runs with Docker Compose, preferably in Rust (axum). Claude and Codex CLIs run inside the engine image with their auth on volumes; the Claude CLI is installed through its official install path, not bundled. Subscription login is the default, with multi-account fallback and per-bot accounts. The owner's 2026-12-19 refinement (credentials sealed in PostgreSQL, CLIs only through opt-in build arguments) was withdrawn on 2026-12-20: the proposed [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) keeps CLI auth in per-account volume directories and installs the CLIs into the operator's unpublished image by default. |
| [0003](docs/adr/0003-transport-and-wire-format.md) | WebSocket with binary frames carrying protobuf messages. State is an append-only event log streamed with resumable cursors; the app is a view of the log. A single writer appends events, and token deltas are coalesced before storage (drafted in M6 as stored `ai_delta` events, [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). |
| [0004](docs/adr/0004-database.md) | PostgreSQL as a Compose container, no Redis. Live fan-out is an in-process broadcast; the database serves replay by cursor. SQLite was rejected because it cannot support rolling updates. |
| [0005](docs/adr/0005-client-app-and-ui-stack.md) | One codebase: a Tauri v2 shell plus the engine-served web UI, built with React and Vite. Liquid Glass starts as a CSS approximation. Goal: very light and web-optimized. A validation spike is still open. |
| [0006](docs/adr/0006-reverse-proxy-and-tls.md) | Caddy as reverse proxy with automatic certificates. How certificates are obtained with a single exposed port is still open. On 2026-12-19 the owner replaced the TLS requirement for local and local-network use (see [0015](docs/adr/0015-local-network-transport-and-ingress.md), proposed). |
| [0007](docs/adr/0007-pairing-and-authentication.md) | Pairing by URL plus a random single-use, short-lived token, followed by a per-device key. Nodes pair the same way and are approved in the app with per-node scopes. Optional OLLO account login for push and cloud only. Open permissions by default; only risky actions need approval (since the owner's 2026-12-20 direction, drafted in the proposed [0046](docs/adr/0046-automatic-approval-by-default.md), only with `CROFFLE_APPROVAL_MODE=manual`; by default nothing waits; since the proposed [0053](docs/adr/0053-approval-settings-per-bot.md) only for categories a bot's own approvals set to Manual, the variable being the fallback for bots without them). Clarified by the owner on 2026-12-19: device keys survive a browser or app restart, in an encrypted IndexedDB store or else `localStorage` on the web and only the OS keychain in the native app; no chat is persisted, and same-origin script and plain-HTTP attackers can still read the key. |
| [0008](docs/adr/0008-screen-control-and-viewing.md) | Screen control through cua-driver; viewing in the OLLO Linux VM image through VNC with a noVNC client. macOS and Windows nodes without a screen capability start in command/file-only mode. Superseded in part for macOS by the proposed [0051](docs/adr/0051-built-in-screen-on-macos-nodes.md): the node's own capture and takeover input, without VNC. |
| [0009](docs/adr/0009-channels-and-push.md) | Slack, Discord, and Telegram channels with minimal libraries, focused on receiving events; extra features exposed as command-style adapters. Push notifications come from a closed OLLO-hosted server. |
| [0010](docs/adr/0010-licensing-and-contributions.md) | Engine under AGPL-3.0; node and VM image under Apache-2.0; trademark handled separately. No CLA; no external contributions at first; DCO sign-off once contributions open. Clarified by the owner on 2026-12-19: AGPL-3.0-or-later for the root, engine, `proto/`, and `web/`; the Apache-2.0 node links no root-licensed code. |
| [0011](docs/adr/0011-telemetry-and-crash-reports.md) | Telemetry and crash reports enabled by default, with an explicit opt-out question at first start. No secrets or content in reports. |
| [0012](docs/adr/0012-security-principles.md) | Public repository hygiene; authentication, input validation, and permission boundaries designed from the start; account tokens encrypted at rest with a key supplied from outside the disk. Since the owner's 2026-12-20 direction, AI credentials live only in the CLIs' own profile directories, not encrypted with an external key; how this principle applies to them is open. The proposed [0078](docs/adr/0078-one-engine-secret-key.md) makes one exception, for an engine key that the engine generates itself. |
| [0070](docs/adr/0070-optional-integration-providers.md) | Optional integration providers beside MCP servers, Composio first and not the only one possible. Several profiles (Composio projects), several accounts per app, bots assigned per account, all through the agent's existing `/mcp`. The user chooses when several accounts fit, never an automatic switch, and that choice is separate from approval. The project API key is typed in Settings. Approved for implementation by the owner on 2026-12-22 from a summary; finer details are drafted. |

## Undecided and proposed

These items are not decided. Do not treat any of them as a requirement.

| Item | State | Notes |
|---|---|---|
| First release scope | open | Ship macOS/Windows/Linux nodes first, or the OLLO Linux VM image first. |
| Tauri spike | open | Validate chat, the noVNC viewer, and CSS glass on a real iOS device ([0005](docs/adr/0005-client-app-and-ui-stack.md)). Not started: M4 adds the shell and its mobile build definition ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)), but it has not been built or run on any device. |
| Windows support in cua-driver | open | Cua Driver itself is MIT-licensed (its optional `cua-perception` extension is not and is not used), and its documentation describes Windows 10/11, macOS 14+, and 64-bit Linux (with limits); croffle has not verified any of them on a real desktop ([0008](docs/adr/0008-screen-control-and-viewing.md), [0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)). |
| Codex CLI license | owner-directed (2026-12-20) | The Codex CLI is Apache-2.0 with bundled third-party components (for example LGPL libraries); Claude Code is proprietary. The owner directed on 2026-12-20 that both CLIs are present by default and that licensing stays clean by not redistributing them: the engine image built on the operator's machine installs both (`INSTALL_CODEX_CLI` and `INSTALL_CLAUDE_CLI` default to `1`) and is never pushed or published; the VM image build disables both ([0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 1, superseding the 2026-12-19 opt-in of [0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md) item 8). Install at build time is a drafted default; first-run download is the open alternative. Whether a redistributed image could carry Codex was not evaluated. |
| Subscription login terms | open (risk) | Using subscription logins carries a terms-of-service risk, accepted at the same level as OpenMausBot. |
| Certificate provisioning | open | For public exposure: DNS-01 or provisioning by the OLLO platform, since HTTP-01 needs ports 80/443 ([0006](docs/adr/0006-reverse-proxy-and-tls.md)). |
| Local network transport | proposed | Directed by the owner on 2026-12-19 ([0015](docs/adr/0015-local-network-transport-and-ingress.md)): Compose serves plain HTTP (`ws://` for clients) on `127.0.0.1:8080` or a LAN address from `CROFFLE_BIND_ADDR`, HTTPS only as the `https` profile; the engine admits only loopback, private, ULA, and link-local addresses unless `CROFFLE_ALLOW_PUBLIC=1`, and trusts `X-Forwarded-For` only with the Caddy proxy key. Not safe on a hostile LAN. Open: DNS-rebinding checks, iOS connection by IP or `.local` name. |
| First demo target | proposed | "Chat with a bot in the app and run a command on the VM", in about two weeks. |
| Design system | proposed | shadcn/ui on Tailwind v4 with CSS-variable tokens, enforced by real ESLint rules so a violation fails lint, the quality gate, and CI (`lint:design`, implemented in M1; see [docs/quality.md](docs/quality.md)). Decided by the owner on 2026-12-19: a light theme (main) and a dark theme as token sets over the same layout, tweakcn used once only to generate the initial tokens, and the layout structure (bot roster left, chat center, right panel for the bot's screen with status/preview/takeover, routines list whose position is not decided). The ESLint plugin (`eslint-plugin-better-tailwindcss`), the spacing scale (4px grid with a fixed step list), and the other token scales and lint rules are no longer open: owner-delegated decisions on 2026-12-19, made by the assistant on the owner's explicit delegation. On 2026-12-20 the owner replaced the thin-line visual direction ([0024](docs/adr/0024-tonal-chat-app-design.md)): a calm chat-app look with regions separated by background tone, not borders, in both themes. Drafted in 0024: tonal color roles, radius steps `xl` and `2xl`, and times shown only for live messages. Later on 2026-12-20 the owner asked for a more premium, messenger-inspired design without help pages (proposed [0027](docs/adr/0027-conversation-first-workspace.md)); its specific defaults are drafted. Implemented: the roster carries the brand and utilities in place of the full-width top bar (partially superseding 0024 item 2), and the Help dialog, command help toggle, and empty-chat tutorial are removed. Also on 2026-12-20 the owner asked to remove the redundant "Online" indicators and suggested a top loading bar while not connected (proposed [0028](docs/adr/0028-quiet-connection-and-status.md), partially superseding 0027 item 2): a connected app shows no connection badge, node rows no "Online", and an idle chat no status; a thin progress strip at the top marks connecting and reconnecting; unavailable nodes, busy bots, and errors with an action still show; the rail, message log, and screen panel scroll on their own and the page never does. Its details are drafted. Also on 2026-12-20 the owner said the light theme was not white and approved redesigning the light theme alone as pure white (proposed [0050](docs/adr/0050-white-light-theme.md), superseding the warm light tones of 0024 item 1 and 0027 item 6): white chat and Settings, neutral gray rail, panel, field, selected rows, and Settings groups, light gray bubbles for both the user and, after the owner's correction following the first preview, the bot (the `surface-raised` tone), no new borders or shadows, and an unchanged dark theme; its values and the `selected`, `bubble-self-foreground`, and `sidebar-raised` roles are drafted. Remaining: owner acceptance of [0013](docs/adr/0013-design-system.md) as a whole, of [0024](docs/adr/0024-tonal-chat-app-design.md), of [0027](docs/adr/0027-conversation-first-workspace.md), of [0028](docs/adr/0028-quiet-connection-and-status.md), and of [0050](docs/adr/0050-white-light-theme.md). |
| M1 workspace and tooling | proposed | Defaults used by the M1 code ([0014](docs/adr/0014-m1-workspace-and-tooling.md)): one Cargo workspace plus a pnpm `web/` package; SQLx migrations; offline codegen (Prost with vendored `protoc`, local Buf with Protobuf-ES); strict wire validation; ephemeral Unix-socket PostgreSQL for tests; loopback-only Caddy with an internal CA; web shell served by Vite, not the engine; no stylelint, an empty inline `style` allowlist (since the proposed [0043](docs/adr/0043-resizable-workspace-panes.md), only `--workspace-roster` and `--workspace-screen` in `PaneColumns.tsx`), and a zero disable budget. The owner approved these as M1 defaults on 2026-12-19 and confirmed the licensing items (AGPL-3.0-or-later for the root, engine, `proto/`, and `web/`; no shared code linked into the Apache-2.0 node); the ADR itself is not accepted. |
| Routines list placement | open | Not placed in the M1 web shell ([0013](docs/adr/0013-design-system.md)). |
| M2 engine core | proposed | Defaults used by the M2 code ([0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md)). Directed by the owner on 2026-12-19: one shared conversation (bots, sessions, events) per engine for all active devices, with the acting device recorded on every event; any active device may decide a pending approval, first decision wins; only risk-classified actions need approval, not every shell command or write. The owner's 2026-12-19 approval of AI credentials sealed in PostgreSQL and of AI CLIs only through opt-in build arguments was withdrawn on 2026-12-20 and replaced by [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md). Pairing details, the socket protocol, and the rest of the AI adapters are drafted defaults; the ADR is not accepted. |
| M3 self-hosted nodes | proposed | Defaults used by the M3 code ([0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)). Approved by the owner on 2026-12-19 as defaults: nodes pair pending and are approved in the app (all scopes preselected) or by the CLI; the node offers shell and files by default and screen only when configured (on macOS amended by the proposed [0051](docs/adr/0051-built-in-screen-on-macos-nodes.md), which offers screen by default there and needs no VNC port); scope checks and the rooted file API are independent of action approval, which never overrides them; shell access is the OS user's authority, not a sandbox; one outbound link with an independent Apache-2.0 codec carries MCP and RFB, with no inbound node ports; one authenticated viewer per node is relayed to a configured local VNC port; VNC credentials and screen-driver setup stay with the operator. Drafted, not approved: Cua Driver as the only Computer Use backend (no AGPL `cua-perception` or SoM package, no Cua Spaces or `cuabot`), the action set and limits, and the installer and VM image definition. The ADR is not accepted. |
| Viewing on Windows and Linux nodes without VNC | open | Windows and Linux nodes still need a VNC server on the node's loopback for the relay; whether they get native capture like macOS ([0051](docs/adr/0051-built-in-screen-on-macos-nodes.md)) is not decided ([0008](docs/adr/0008-screen-control-and-viewing.md)). |
| Built-in screen on macOS nodes | proposed | Approved by the owner on 2026-12-20 as a direction ([0051](docs/adr/0051-built-in-screen-on-macos-nodes.md)): no VNC server on a Mac; ScreenCaptureKit capture, `CGEvent` input for "Take over", and an RFB stream built in the node for the unchanged relay and noVNC viewer; Cua Driver stays the AI agent's input path and the Linux VM keeps VNC. Drafted: `screen` offered by default on macOS (the app grant still required), `CROFFLE_VNC_PORT` as a fail-closed override, the primary display within 1280 × 800 points, RFB 3.8 with security None, Raw or Zlib and no clipboard, permission prompts on first use, the release-all `VoidSymbol` key-up on leaving takeover, and the macOS 14 build. Open: other displays, frame rate, an indicator on the Mac, Windows and Linux, and a signed node with its own permission identity. Not run on a real Mac. |
| AI screen observation | proposed | Directed by the owner on 2026-12-20 ([0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md)): Cua Driver vision end to end, so the AI sees real images of the desktop, a window with its accessibility tree, and zoom, acts with the existing inputs, and checks the result; no new VNC; the people's macOS viewer unchanged. Drafted, not owner-approved: the separate `computer_observe` node tool and its four actions, the 1280-pixel frame shared with inputs, one PNG or JPEG of at most 4 MiB per result, the fixed "Screen observed" events, the `computer` approval category, and the refusal in typed chat. Corrects 0051 item 3: "the AI gets no screenshots" was drafted, not owner-directed. Open: its own approval category or a stricter default, masking images before they leave the node, retention in CLI transcripts, other displays. |
| Cua Driver bundled with Mac nodes | proposed | Directed by the owner on 2026-12-20 ([0069](docs/adr/0069-cua-driver-bundled-with-the-macos-node.md)): ship Cua Driver with the Mac node if licensing allows. Checked that day for the pinned official 0.78.0 darwin-universal release only: MIT `LICENSE`, upstream's licensing overview at the `cua-driver-rs-v0.78.0` tag listing Cua Driver releases as MIT, and `THIRD_PARTY_NOTICES.md` with MPL-2.0 crates and their source links (a reading, not legal advice). Drafted, not owner-approved: macOS only, the pinned archive and SHA-256 in `node/install-macos.sh`, the Mac node package from `image/package-macos.sh` with `vendor/`, signature, identifier, team, and version checks that never replace another or older `/Applications/CuaDriver.app`, notices in `~/Library/Application Support/croffle/cua-driver-rs-0.78.0/`, and the explicit `croffle-node run --computer-use`. The source package with `vendor/` is replaced by the ready-to-run bundle of the proposed [0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md). Open: upgrading the pin, unpinned newer installed apps, Linux and Windows, and a legal review. |
| Node key rotation | open | A node key lives in a 0600 state file until the node is revoked; there is no rotation ([0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)). |
| Risky actions | proposed | Classification in [0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md) item 6: destructive deletion, credential and key access, system path writes, external transfers, privilege elevation, and opaque execution. It is a heuristic, not a sandbox ([docs/security.md](docs/security.md#m2-risky-actions)). Completeness is open. Since the proposed [0046](docs/adr/0046-automatic-approval-by-default.md) it is used only in manual mode; the default auto mode does not classify. Since the proposed [0053](docs/adr/0053-approval-settings-per-bot.md) it runs first in both modes, and only what it gates is decided by the bot's approval settings. |
| Approval mode | proposed | Directed by the owner on 2026-12-20 after seeing an approval card wait for a reminder ([0046](docs/adr/0046-automatic-approval-by-default.md)): keep the approval system, but allow schedules, skills, SOUL changes, Computer Use, risky node commands, and risky channel text by default without asking. Drafted, not owner-approved: the engine-wide `CROFFLE_APPROVAL_MODE` (`auto` while unset, `manual`, anything else including empty refused at startup, read once), auto decisions as ordinary tool events with approved rows for skills and schedules bound to the turn's device and time, no approval events or pushes in auto mode, pending requests left pending, and manual mode in tests of the approval flow and the end-to-end demo. Amends 0007 (accepted), 0016, 0017, 0019, 0023, 0031, 0039, and 0044 for the default. Open: whether some actions, bots, or nodes should stay manual. The engine-wide mode is amended per bot by 0053. |
| Approval settings per bot | proposed | Owner correction on 2026-12-20 ([0053](docs/adr/0053-approval-settings-per-bot.md)): the approval mode is configurable per bot; "Bot AI" becomes "Bot settings", a list of bots whose pages manage AI model order and detailed approvals; automatic approval stays the default. Drafted, not owner-approved: the seven `auto`/`manual` categories, `bot.<id>.approvals`, `CROFFLE_APPROVAL_MODE` only as the fallback for bots without a stored policy, the classifier first in both modes and the policy read at each gated action, pending requests never released, `GET`/`POST /api/ai/approvals`, the page layout, and the demo turning a bot to Manual in the app. Open: whether new bots should get a stored policy, and finer categories (per node or channel). Where its bots sit in Settings is amended by 0056. |
| Bots in the Settings sidebar | proposed | Owner correction on 2026-12-20 after a screenshot showed the bots as full cards in the right pane ([0056](docs/adr/0056-bots-in-the-settings-sidebar.md)): the bots of "Bot settings" are a branch under it in the left Settings sidebar, not an intermediate list on the right. Drafted, not owner-approved: the collapsed disclosure that opens no page, compact avatar-and-name entries with visible ID and description for duplicate names (numbered instead per the proposed [0083](docs/adr/0083-names-instead-of-internal-ids.md)), choosing a bot showing its page directly with no "Back to bots", the phone's "Back to settings" returning to the expanded list, and search expanding the branch. Amends 0053 item 7 and 0026 item 1 only there; the branch's "Group chats" entry and each bot's "Archived chats" section added by the proposed [0061](docs/adr/0061-archived-chats-in-bot-settings.md) and removed by the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md). Open: whether it is accepted as drafted. |
| M4 app | proposed | Defaults used by the M4 code ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)): the engine serves the web UI on one origin; the web client pairs, chats, approves, grants node scopes, views screens, and manages devices; the Tauri shell opens one configured engine origin. Directed by the owner on 2026-12-19: persistent device key storage as recorded in [0007](docs/adr/0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys). The rest is drafted; the ADR is not accepted. |
| Device management in the app | proposed | Implemented in M4 as a default ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)): any active device lists devices and revokes any of them, itself included. Whether every device should hold that power is open. |
| Device list details and removal on revoke | proposed | Directed by the owner on 2026-12-20 ([0042](docs/adr/0042-device-list-details.md)): details that tell devices apart, such as an IP address or device information; a cleaner Devices list; revoked devices not listed at all and deleted from the database. Drafted, not owner-approved: the added fields and writing them at pairing and at each authenticated `/ws` or `/node` connection, the fixed client labels, keeping only the latest values, the number-only `croffle.actors` table for history, idempotent revoke of a removed number, migration `0023` deleting earlier revoked rows, turning an older engine's revoke into deletion, the `{"id"}` revoke answer, the CLI output, and the layout. Whether every device should see the others' addresses is open. |
| Android native shell | owner-approved (2026-12-20) | Android is a target platform of the native shell. In M4 its key commands fail closed on Android (no plaintext or web storage fallback), so the app refuses to pair there and leaves the pairing link unused; an Android Keystore implementation is remaining roadmap work ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)). |
| Pairing request kind | proposed | `POST /api/pair` takes exactly `{"token","kind"}` with `kind` `device` or `node`, mandatory, no aliases or compatibility mode. A token of the other kind gets the same `401` as an invalid one, counts against the rate limits, stays unused, and creates no credential; clients still check the returned kind ([0020](docs/adr/0020-pairing-request-expected-kind.md)). Pre-release breaking change shipped with every client at once; awaiting owner acceptance. |
| Stored device key lifetime | open | Device keys persist until revoked; expiry, rotation, or a local unlock before use are not decided ([0007](docs/adr/0007-pairing-and-authentication.md)). |
| M5 services | proposed | Defaults used by the M5 code ([0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md)). Directed by the owner on 2026-12-20: no inbound webhooks or history polling (Slack Socket Mode, Discord Gateway, Telegram long polling, bounded reconnects); replies and reactions to the linked room allowed by default, approval only for risky text; unknown targets fail closed; channel text never causes actions, messages, or AI instructions; one linked room per platform, with a risky approval bound to that room across restarts and room changes. Approved as defaults: the optional OLLO login and generic approval push, and telemetry preselected on with nothing sent before the first answer or without an operator-set endpoint. Since 2026-12-20 replies and reactions are sent only by the AI agent ([0023](docs/adr/0023-agent-channel-tools.md)), and the default egress, telemetry storage, and channel settings of [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) apply. The ADR is not accepted. |
| Channel bot tokens at rest | open | M5 reads channel tokens only from the environment and never stores them; whether they count as account tokens to be sealed is not decided ([0009](docs/adr/0009-channels-and-push.md), [0012](docs/adr/0012-security-principles.md)). |
| OLLO service interface | proposed | The login, push, and logout requests of [0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md) item 6 are a proposal tested against a mock; no OLLO service, host, or phone delivery exists. |
| Telemetry collection | open | Collector, retention, and separate switches for usage and crash reports are not decided ([0011](docs/adr/0011-telemetry-and-crash-reports.md)); M5 sends only to an operator-set `CROFFLE_REPORT_URL`. |
| Channel messages to bots | proposed | M5 stored channel messages as untrusted events only. Proposed in [0023](docs/adr/0023-agent-channel-tools.md): during a turn the agent may pull the last 10 messages of its own bot's session with `/recent`, marked as untrusted data, never forwarded on their own and never authorizing anything. Prompt-injection defenses beyond the risk classifier and approvals are open. |
| Channel connections | proposed | Directed by the owner on 2026-12-22 ([0076](docs/adr/0076-channel-connections-owned-by-one-bot.md)): one Discord or Slack bot is one croffle bot and its event receiver; other bots may post through it when allowed; platform actions are internal agent commands explained by a skill; webhooks are one-off channels; mention or keyword triggers, channel or thread, and mention every time or automatic follow-ups are easy to set per provider; a bot can write first. Drafted, not owner-approved: receive-only and mention-only defaults, closed allowlists, the tool-less isolated run, the grants, sealed secrets, the signature format, `CROFFLE_PUBLIC_HOOKS`, limits, storage, and routes. Supersedes 0019 and 0023 in part, for these connections only. Open: tools for trusted outsiders, retiring the M5 variables. |
| Memory in channel answers, changing the answering bot | proposed | Directed by the owner on 2026-12-22 ([0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)): a bot connected to a channel has to be able to read the owner's memory, and the bot that receives a channel's events has to be changeable. Drafted, not owner-approved: MEMORY and USER as two settings, off by default and per room, only for people listed by user ID and only to read; and a change of the bot that keeps grants, turns both settings off, and hands over no context or waiting events. Open: limiting the notes further (direct messages, one person), other documents, and remembering something from a channel. Supersedes 0076 in part, amends 0060 and 0087. |
| Typing in channels, channel messages out of the app | proposed | Directed by the owner on 2026-12-22 ([0087](docs/adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)): Slack and Discord both show the bot typing, and messages handled through a channel are not visible in the web app. Drafted, not owner-approved: the setting on by default and turned on once for existing connections, a status in Slack threads and otherwise a message "입력 중…" that the answer replaces, webhooks and linked rooms hidden too, earlier messages included, and everything kept in the engine. Open: where webhook results and failed or held-back answers should show up, retention of the hidden data, and Slack's newer status method. Supersedes 0076 and 0019 in part. |
| Agent channel tools | proposed | Directed by the owner on 2026-12-20: channel actions are commands the AI agent calls, not slash commands typed by the user; the user `/say` and `/react` path is removed ([0023](docs/adr/0023-agent-channel-tools.md)). Drafted defaults: the `croffle` tool actions and the `croffle channel` helper command over a per-attempt socket and credential, `/recent`, and the gating details. The ADR is not accepted. |
| Node onboarding | proposed | Directed by the owner on 2026-12-20 ([0022](docs/adr/0022-node-onboarding.md)): a per-user default node state file when `CROFFLE_NODE_STATE` is unset, the pairing token never on the command line, and ready-to-copy install-and-pair lines per OS in the app, with an end-to-end run without the variable. The rest is drafted; the ADR is not accepted. |
| M6 AI engines | proposed | Defaults used by the M6 code ([0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). Directed by the owner on 2026-12-20: both CLIs present by default without redistributing them; outbound network by default; no credential import, login and all vendor traffic through the CLIs; streaming replies with resumed sessions; provider stored in the database per bot and changeable at runtime; no token or other secret in PostgreSQL, ever (the sealed `croffle.accounts` table and `CROFFLE_ACCOUNT_KEY` removed); any number of accounts per provider in separate profile directories with ordered per-bot fallback across accounts and providers, a recorded fallback event, and removal without leftover credential files; one settings table instead of a table per setting. Drafted, not approved: the exact limits (2-minute idle, 1 hour per account attempt, 4 MiB per turn, 16 KiB delta events), fallback rules (first account matches the bot's provider, empty list means all accounts of that provider, protocol failures also fall back, no retry after output or a tool call), login phases and 10-minute lifetime, the `croffle` tool, the settings registry and its keys, and the secret guard's patterns. Real CLIs are unverified. The ADR is not accepted. |
| CLI install timing | open | Build-time install into the operator's image is the M6 default; first-run download into the AI volume is the alternative the owner allowed ([0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). |
| Integration and channel credentials over HTTP | proposed | Directed by the owner on 2026-12-22 ([0084](docs/adr/0084-integration-and-channel-credentials-over-http.md)): Settings → Integrations and Channels take credentials on every connection the engine admits for a paired device, like other settings, without an HTTPS or `localhost` requirement. Drafted, not owner-approved: the note on plain HTTP and removing the `secure` field. HTTPS stays recommended, and required for public deployments. Supersedes 0070 item 10 and 0076 item 10 in part; MCP sign-in, connected apps, and public webhooks keep their rules. |
| Engine secret key | proposed | Direction approved by the owner on 2026-12-22 ([0078](docs/adr/0078-one-engine-secret-key.md)): one engine-only `CROFFLE_SECRET_KEY` with a derived key per purpose, generated and kept outside the `ai-profiles` volume when unset, existing encrypted data kept, `CROFFLE_MCP_OAUTH_KEY` removed without an alias, and the database passwords and proxy key kept separate. An exception to 0012 for the generated key only; supersedes the key parts of 0068 and 0070. Drafted, not owner-approved: paths and modes, the derivation, the new file format, and which problems stop startup. Open: rotation, and acceptance. |
| AI credentials at rest | open | CLI login files live in clear in per-account `0700` directories on the `ai-profiles` volume, not encrypted with an external key as [0012](docs/adr/0012-security-principles.md) states for account tokens. Whether 0012 is amended for CLI-owned credentials or the volume must be encrypted is not decided. |
| Engine egress filtering | open | The engine and the CLIs have unfiltered outbound access by default, including the host's LAN; a host firewall rule is documented, not applied ([docs/security.md](docs/security.md#m6-engine-egress)). |
| M7 AI sign-in from chat | proposed | Directed by the owner on 2026-12-20 ([0025](docs/adr/0025-m7-ai-sign-in-from-chat.md)): a "Connect AI" card in chat with one-tap Claude and ChatGPT (Codex) sign-in, an inline mobile-friendly login dialog, a switch of `ai.default` from Echo after the first successful login without ever overriding an explicit choice, an always-visible AI status with quick switch, a first-run hint, and a check that the real logins start. Drafted defaults: the exact switch conditions (first sign-in ever, bot without its own choice, untouched seed, a one-time chance), erasing a new account's directory on an unsuccessful end, the dialog deleting an account it created, automatic labels with `POST /api/ai/rename`, and the Claude link allowlist. Open: whether the switch should set the bot's own choice instead, and completing a real sign-in, which nothing has verified. Since the proposed [0030](docs/adr/0030-remove-echo-provider.md) the switch starts from "not connected" instead of Echo. At the owner's later request the chat shows no success line after a sign-in; the dialog's "Done" step confirms it. |
| Settings window and autosave | proposed | Directed by the owner on 2026-12-20 ([0026](docs/adr/0026-settings-window-and-autosave.md)): a larger, more detailed Settings laid out like macOS System Settings (sections left, settings right), one standard structure for every page, no Discard and Save pair, and lint that holds the standard where it can. Drafted defaults: the page list and groups, the dedicated metrics, search with keywords, the phone list and detail, the autosave rules (immediate for choices, Enter or leaving a text field, inline retry, confirmation kept for removals), and the exact lint rules. Open: where a future Channels page goes (Nodes: Connections, per [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md), proposed). Remembering the theme per device is taken up by [0033](docs/adr/0033-remember-theme-on-this-device.md). |
| Model choice | proposed | Directed by the owner on 2026-12-20 ([0029](docs/adr/0029-per-conversation-model-choice.md)): the model is automatic unless chosen, the Settings model is the bot's default, and a small picker under the chat input changes it only temporarily for that conversation, in the manner of OpenMausBot (methodology only). Drafted defaults: "Auto" as the CLI's default, the preset lists, custom IDs only in Settings, the `SendChat.model_override` field and its validation, and keeping the temporary choice in one device's page memory until a reload. Open: which presets to offer, and whether other devices should see a temporary choice. |
| Echo provider removal | proposed | Directed by the owner on 2026-12-20 ([0030](docs/adr/0030-remove-echo-provider.md)): remove the Echo provider. Drafted defaults: "not connected" stored as `null`, optional `CROFFLE_AI` refusing `echo`, a migration that never widens a former Echo choice, an emptied order leaving the bot not connected, and chat to such a bot failing `unauthorized`. |
| Bot documents | proposed | Directed by the owner on 2026-12-20 ([0031](docs/adr/0031-bot-documents-memory-and-search.md)): an agent memory in the manner of OpenMausBot (methodology only), kept as documents in the database instead of files, related by links rather than paths, journals and ADR-style knowledge in the same table, no separate memory table, a SOUL and a MEMORY document per bot (SOUL changes with identity, MEMORY is a condensed summary that points to other documents), front matter stored separately, very flexible search, engine and agent tools only without UI, a local Korean-capable embedding model with pgvector, and an automatic review in a separate model session. The owner agreed to the `bot_contexts` link and to SOUL changes by the agent only with approval and never by the review. Drafted defaults: fields and limits, the wire shape, search fields and ranking, `multilingual-e5-small` in a TEI container, the idle trigger and bounds, and events. Open: the model's quality on Korean, the review's frequency and cost (on by default, `CROFFLE_IDLE_REVIEW=0` turns it off), version retention, and who may rewrite SOUL. The review itself is replaced by Capture and Consolidation per the proposed [0090](docs/adr/0090-capture-consolidation-and-skill-learning.md). |
| Capture, Consolidation, and Skill Learning | proposed | On 2026-12-22 the owner agreed to a proposal ([0090](docs/adr/0090-capture-consolidation-and-skill-learning.md)), as a direction: six questions decide where something belongs (SOUL, USER, MEMORY, documents, skills, tasks), and background work is split into these three. OpenMausBot is a methodology reference only. Drafted, not owner-approved: 2 minutes or 6 turns, the quote check, topic documents and the archive, last days, one tool-less model call for Capture and none for Consolidation, Skill Learning off by default with 10 steps and disabled drafts only, `/thread` notes for one chat and leaving such a chat out of automatic learning for good, migrations `0052` to `0054`. Open: the higher cost of Capture while on by default, a cap on calls, showing learned skills in the app, a way back for chats that had notes, and how long the archive is kept. Supersedes 0031 item 11 and, for documents the engine made, item 4 in part; amends 0038, 0039, 0045, 0060, and 0067 in part. |
| Theme on this device | proposed | Asked for on 2026-12-20 as a bug fix: a chosen theme survives a reload on this browser or device ([0033](docs/adr/0033-remember-theme-on-this-device.md)). Drafted, not owner-approved: the `localStorage` entry `croffle.theme`, light without a valid entry, kept through Disconnect, and never sent to the engine. Amends the session-only theme of 0014 and 0026 and, for this one entry, the web storage rule of 0007. |
| Resizable workspace panes | proposed | Asked for by the user on 2026-12-20: the left and right workspace panes can be made wider or narrower freely and are remembered like the theme ([0043](docs/adr/0043-resizable-workspace-panes.md)). Drafted, not owner-approved: desktop only, the dividers and their keys, the width limits that keep the conversation at least 23rem, the `localStorage` entry `croffle.pane-widths` with only changed sides, kept through Disconnect, and never sent to the engine. Amends the web storage rule of 0007 and 0018 item 4 for this entry, and 0027 item 2 where the conversation is always the widest column; the two widths are the only inline `style` allowlist entries, `--workspace-roster` and `--workspace-screen`, amending the empty allowlist of 0014 item 11. The screen divider and its width go away with [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) (proposed). |
| At-a-glance UI | proposed | Directed by the owner on 2026-12-20 ([0032](docs/adr/0032-at-a-glance-ui-and-first-view-review.md)): every UI is understandable at a glance, and each one is reviewed after it is built to check that. Drafted defaults: the [first-view review](docs/quality.md#first-view-review) steps and evidence, the review not counted as user testing or replaced by lint, and the Connect AI card leading with one task (amends [0025](docs/adr/0025-m7-ai-sign-in-from-chat.md) item 1). Open: usability tests with people, and whether a second reviewer is required. |
| Ordered account and model steps | proposed | Directed by the owner on 2026-12-20 ([0034](docs/adr/0034-ordered-account-and-model-steps.md)): models are registered in order (first, second, third) instead of one provider and model above an unrelated account order. Drafted defaults: each step one account with one model, the automatic step only on its own, `[]` as a savable "not connected", refusing identical repeats, the `{bot_id, steps}` API without the old shape, migration `0018`, 512 steps and the 96 KiB limits, removal dropping steps, the chat override on the first step only, the quick switch, and the "Model order" list in Settings. Later owner directions the same day: an effort setting, Fast mode where a model supports it, and compact choices instead of wide selects; drafted are effort per step and for one chat with fixed provider levels, Fast mode on a fixed model list, the `ChatModel` fields `effort`, `use_saved_model`, and `fast`, and the model as the only select (account and effort as buttons with inline choices). Amends 0021 items 4, 6, and 7, 0025 item 5, 0029 items 2 to 4, 0030 items 2 and 5, and, for those choices, 0024 item 1. |
| Screen with the open conversation | proposed | On 2026-12-20 the owner questioned why Screen sat in the bot list ([0035](docs/adr/0035-screen-with-the-open-conversation.md)); that decides no per-bot screen isolation or bot-to-node mapping. Drafted defaults: moving Screen into the open conversation, the narrow chat header's "Screen" button and "Back to chat", no panel without a bot, and preview, takeover, and node choice starting over per conversation with no hidden viewer. Nodes and grants stay engine-wide; per-bot node sessions are not implemented. Open: whether and how bots are bound to nodes so each bot has its own screen. Supersedes 0027 item 3 (the list entry) and item 2 (a panel without a bot) in part and amends item 7. The panel itself, its nodes, and "Back to chat" are superseded by [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) (proposed). |
| Continue work in the same window and tab | proposed | Approved by the owner as a direction on 2026-12-22 ([0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md)): going on in the window, tab, and progress a bot already has, background input to a window where supported, the accessibility tree first with images only as needed and none sent twice, and optional pictures of major steps in the chat, off by default. Drafted, not owner-approved: the `pid` and `window_id` fields without a foreground or desktop fallback, `"screenshot":false`, the look required before input, `resume` for the AI's `open`, a new look before `open` and `new_tab` after the user had control, and the moments, limits, and labels of the step pictures. Open: which apps take background input, and whether bringing a window to the front should become an action with its own approval. Amends 0017 item 2, 0058 items 1, 2, 4, and 8, 0079 items 4 and 8, and 0082 items 1 and 2. |
| Nodes in Settings and a floating screen | proposed | Approved by the owner on 2026-12-22 as a direction ([0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md)): node management in Settings → Connections → Nodes, no fixed right panel, and a small live screen at the upper right of the chat when a bot really uses a node's screen. Drafted, not owner-approved: the `ai_screen` event, the 5 seconds before it closes (30 since the proposed [0082](docs/adr/0082-one-screen-for-computer-and-browser.md)), what counts as the same work, sizes, labels, and keys, and takeover only in the expanded view. Open: a setting that turns opening on its own off, remembering the pin and the corner, several viewers per node. |
| Guided sign-in and models from the CLIs | proposed | Directed by the owner on 2026-12-20 ([0036](docs/adr/0036-guided-sign-in-and-models-from-the-clis.md)): sign-in should feel like a setup wizard with a visible loading stage, model names and efforts must not be hardcoded, a bot must always have at least one model, and the Bot AI step layout looked wrong. Drafted defaults: the stages and the 600 ms "Verify", the unbound Auto step and migration `0019`, `POST /api/ai/models` and where each CLI's list comes from, the cache, effort checked by shape only, the write-time and run-time Fast mode checks, the 128 KiB limits, and the card layout (account button with a list under it, model select, self-naming effort button). Open: the cache lifetime and a manual refresh, and warning about a saved model or effort no longer listed. Amends 0025 item 2, 0029 items 1 and 2, 0030 items 2 and 5, and 0034 in several items. |
| Sending during a reply and paged history | proposed | Directed by the owner on 2026-12-20 ([0037](docs/adr/0037-send-during-a-reply-and-paged-history.md)): send messages in the middle of a reply, load chat history in pages by scrolling up, and keep the composer from moving because of messages below it. Drafted defaults: the in-memory first-in, first-out queue per session with its limit of 8, the `user` event stored at once, the `ai_started` text naming a stored follow-up, Stop on the running reply only, no resume after a restart, the latest 100 events on a fresh socket, `POST /api/chat/history` with pages of 40 and migration `0020`, the client's bounded window, and composer feedback above the field. Open: resuming, editing, or dropping queued follow-ups. Amends 0016 item 5 and 0021 items 8 and 9. |
| Built-in memory skill | proposed | Directed by the owner on 2026-12-20 ([0038](docs/adr/0038-built-in-memory-skill.md)): how to use the memory tool is a well-explained default skill the user cannot delete, current automatically after an upgrade, also in existing and resumed sessions, whether or not SOUL and MEMORY are empty or changed. Drafted defaults: one fixed text bundled in the engine without user data or database copies, Claude Code's `--append-system-prompt` with `--system-prompt-snapshot off` and Codex's `turn/start` `additionalContext` for every chat turn but never the idle review, and what the skill says. Open: how reliably models follow it, and whether users may add their own guidance. Amends 0031 item 10. |
| Agent history, task, skill, and node tools | proposed | Directed by the owner on 2026-12-20 after asking which OpenMausBot-style tools croffle lacks and what could be added now ([0039](docs/adr/0039-agent-history-task-skill-and-node-tools.md)): implement the reviewed first tranche, conversation history search and read, tasks, user skills, node lookup, and built-in guidance for nodes, channels, and the new tools. Drafted defaults: the agent-only `/history`, `/task`, `/skill`, and `/nodes` JSON ops and limits, history limited to the turn's conversation without dates or per-fact provenance, tasks and skills as documents by `metadata.kind`, skills active only for a user-approved version (migration `0021`) with an index of titles and summaries in every chat turn, `tools/list` reduced to known tool names, tasks and skills left out of the idle review's list, and the guidance text. Open: an app view, enabling skills from a device, history dates and other sessions, and prompt-injection behavior with real models. Later tranches (reminders, routines, delegation between bots) are not decided. Amends 0031 and 0038. |
| Account and model for this chat | proposed | Directed by the owner on 2026-12-20 ([0040](docs/adr/0040-account-and-model-for-this-chat.md)): remove the AI account switch from the chat header entirely and choose the account below the message field in one compact control that lists the accounts and then the chosen account's models; Settings keeps defining the defaults and a choice in chat changes only that conversation. Drafted defaults: the "<account> · <model>" button and its names, "Default" ending the whole chat choice, effort and Fast mode carried only within the default account, when a choice ends, `ChatModel.account_id` (field 6) running a message on that account alone with no fallback and failing closed, `Ready.chat_account_override` (field 3) with pinned messages held for older engines, and the former quick switch kept behind the Connect AI card's "More accounts". Open: whether a pinned message should ever fall back. Amends 0025 item 5, 0029 items 3 and 4, 0034 items 9, 10, and 14, 0035 item 2, and 0036 item 8. |
| Chat Markdown and formatting tools | proposed | Directed by the owner on 2026-12-20 ([0041](docs/adr/0041-chat-markdown-and-formatting.md)): Markdown in chat messages, formatting tools such as Bold with a tooltip, slightly smaller default text, and a right-click in the message field that shows the tools. Drafted defaults: the 14px message body and field (16px on touch screens), Bold, Italic, Strikethrough, Inline code, and Quote with Ctrl or ⌘ shortcuts for bold and italic, tools hidden until a right-click, Shift+F10, the context-menu key, or the touch-only "Formatting" button, closing on use, Escape, or a press outside; CommonMark with GFM built as React elements, HTML and images shown as source, only absolute `http` and `https` links without credentials or hidden characters, source Markdown for Copy message and Quote reply, chat-only weight and slant synthesis, and tonal code, quotes, and tables; Shift+right-click and a touch long-press in the message field keep the browser's own menu. |
| Scheduled reminders and prompts | proposed | Asked for by the user on 2026-12-20 as the second phase ([0044](docs/adr/0044-scheduled-reminders-and-prompts.md)): reminders, scheduled execution, and recurring automation routines. Drafted, not owner-approved: one shared agent tool with PostgreSQL storage, no new app view, no push or other delivery destination, the `/schedule` ops and limits (text up to 2048 bytes, 64 per chat, intervals of at least 15 minutes, lists of 10), local times in IANA zones and delays, the repeat rules and daylight saving handling, an approval for every create, no create or cancel in scheduled turns, delivery in the original chat with the approving device as actor and without a `user` event, at-most-once claims, missed repetitions skipped, deletion on revoke, migration `0024`, and `POST /api/schedules` for list and cancel. Open: an app view, push or channel delivery, and how long a busy chat may delay a prompt. |
| Check-back reminders and work between bots | proposed | Asked for by the user on 2026-12-20 as the third phase ([0045](docs/adr/0045-check-back-reminders-and-work-between-bots.md)): messages between bots, delegation, parallel work and gathering the results, and reminders that come back to the work instead of only posting their text. Drafted, not owner-approved: `wake` and `original_turn` (migration `0025`), `check_back` turns with the original request quoted as reference, earlier reminders left without AI until an approved `/schedule upgrade`, the `/bots` ops and limits (1 to 4 distinct other bots, briefs up to 2048 bytes, 4 open handoffs per chat), one approval per handoff in manual mode with the approving device as actor, `bot_message`, `assignment`, and `report` turns in the targets' primary chats and the source chat, no handoffs or schedule changes from automatic turns, one shared launcher of at most 4 automatic turns per engine process, and the report's bounds. Open: acceptance, the limits, an app view, and nested or multi-stage delegation. Amends 0044 items 2, 5, 7, and 10. |
| Chat explorer and group chats | proposed | Directed by the owner on 2026-12-20 ([0047](docs/adr/0047-chat-explorer-and-group-chats.md)): several conversations per bot with bots opening their chats like folders, folders inside folders, group chats, and a left pane like VS Code's Explorer without the Activity Bar; from the offered scopes the owner chose several chats per bot, nested folders, search, pins, archiving, and moving plus group chats where a lead bot answers by default and an `@` mention names another bot, with private memory never shared into a group automatically, no top tabs, and real engine changes. The owner agreed to archiving instead of deleting, and later that day asked for a simpler folder design with no Move button, menu, or dialog, chats and folders dragged directly on desktop and mobile. Drafted, not owner-approved: migration `0026` with one primary "General" chat per bot, `GET`/`POST /api/chat/tree` and the `chat_tree` event, titles of 1 to 80 characters and "New chat" shown as the first message, 8 folder levels, fixed scopes, 4096 chats and 1024 folders, 2 to 64 fixed members, case-sensitive longest-name and `@#<id>` mentions, one answer per message, a fresh session per group turn with SOUL and at most 40 room messages (24 KiB) but no MEMORY, documents, skills, or tools other than group `/history`, no chat model choice in groups, the explorer layout, menus, keys, and drag rules, and stopping older engines before use. Open: bots answering each other beyond the one question of [0054](docs/adr/0054-one-visible-question-between-group-members.md), changing members, opting a group in to a bot's memory, deleting chats, and the transcript bounds. Amends 0016 item 2, 0023, 0027 items 2 and 3, 0029, 0031 items 10 and 11, 0035 items 2 and 4, 0038, 0039 items 1 and 2, 0040, and 0044. Group turn tools, approvals, typed commands, and model choice amended by the proposed [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md); the lead bringing in others and the SOUL excerpts it gets for that by the proposed [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md); the tree of bots and nested folders superseded by the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md). |
| Questions between group members | proposed | Asked for by the user on 2026-12-20 ([0054](docs/adr/0054-one-visible-question-between-group-members.md)) after a group chat's bot said it could not ask another member: a bot in a group can ask another member there itself. Drafted, not owner-approved: the answering bot asks by starting its finished reply with the member's `@Name` or `@#<id>` and a question (anything else, including its own name or a bare mention, is ordinary text); exactly one asked member's turn per user message, which asks nobody further; the same room, device, prompt, and group limits, with the question as the newest transcript entry; `ai_started` naming the user's `user` event under the asked member's `bot_id`, no new event, wire field, or migration. Open: asking back, several members, longer exchanges, and turning it off per group. Amends 0047 items 9 and 12 and 0037 item 4. |
| Group chat bots with direct chat tools | proposed | Directed by the owner on 2026-12-20 ([0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md)) after group chat bots had almost no features: a bot in a group has exactly the permissions it has in a direct chat, with no separate handling; the owner's earlier direction that private memory never enters a group automatically stands. Drafted, not owner-approved: one turn path with every `croffle` tool, the built-in guidance, memory skill, and active skill index; each acting bot's own approval policy, never blanket approval; typed commands after a leading mention for that member; the account and model choice of the addressed bot; schedules delivered in the group as the bot that made them and `/bots` handoffs reporting back as the delegating bot, separate from the visible question of 0054; a fresh session with SOUL, members, and the room transcript but no MEMORY, USER, other documents, or direct chats as context, with explicit tool use still possible and visible; no migration. Open: whether a group may restrict a member below its direct chat policy. Amends 0047 items 10, 12, and 13, 0054 item 5, 0060 items 5 and 7, 0023, 0029, 0031, 0038, 0039, 0040, 0044, 0045, 0053 item 4, 0055 item 5, and 0062 item 8. |
| Several group members answering at once | proposed | Directed by the owner on 2026-12-20 ([0064](docs/adr/0064-several-group-members-answering-at-once.md)) after group chats felt too passive: `@all` and several leading mentions in one group message, with real concurrent replies chosen over sequential ones. The owner was unsure about messages without a mention. Drafted, not owner-approved: the lead stays the default and invites others with its own leading mentions when the request naturally calls for it, without announcing rules; `@all` exactly lowercase for every member, lead first, with a member named `all` reached by ID; mentions deduplicated in order; an unknown or ambiguous mention anywhere in the prefix refused with `invalid` before storing; one `user` event under the first addressed bot and one `ai_started` per member in one transaction; one live turn per bot as one batch under the single lease and queue, with migration `0031` `sessions.parallel_turns`; independent failures and time limits; Stop stopping the whole batch; one follow-up wave, from the reply to a single-member message only; a typed node command or a model choice for several members refused, each using its own saved model order; no new event or wire field. Open: opting a group out of `@all` or limiting how many answer at once. Amends 0037 items 2, 4, and 5, 0047 items 9 to 11, 0054 items 1 to 3, and 0063 items 3 and 4. Calling members without a mention added, and preferred in the guidance, by the proposed [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md). |
| Flat Chats, optional folders, and a helper model | proposed | Directed by the owner on 2026-12-22 ([0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md)) because Chats was too complicated and folders inside chats hard to grasp: top-level folders instead of groups, none by default, a button that organizes with a light model such as Luna that also names chats and is changed in Settings under "Other", a list like the tabs of the Aside browser, and a new chat that starts with whom to write to. Owner-approved from the assistant's proposal: one flat list with avatars, pins, dragging, and `×` that archives (an archive icon instead, with the "Undo" notice floating above "Settings", per the owner's correction later that day); no automatic "General" rows; folders of one level across bots; Organize only on request, leaving unrelated and hand-sorted chats alone, with an undo; a draft created by its first message, several bots making a group chat without a form; background titles; and organizing preferably from titles only. Clarified by the owner the same day: groups do not exist outside a conversation, not even in the database; "To" lists single bots only, and choosing several always starts a new independent chat. Drafted, not owner-approved: migrations `0039`, `0040`, and `0048`, `chat_order`, `placed_by_hand`, the changed `folder`, `move`, `reorder`, and `order` shapes, `organize` and `undo_organize`, at most 150 chats and a one-hour undo, grouping in the engine what the helper left out (with the shown excerpt of a "New chat", never sent), `GET`/`POST /api/ai/helper` with `ai.helper` and what Automatic picks, titles for group chats, removal of the agent's `/chat`, one "Archived chats" page, and labels and keys. Supersedes in part 0047, 0055, 0057, 0061, and 0066 and amends 0026 and 0056. Open: turning background titles off, giving Organize more than titles, and what becomes of empty folders. |
| The lead answers and may bring in others | proposed | Proposed by the owner on 2026-12-22 ([0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md)) in place of the superseded 0075, found too heavy: the lead is called at once and answers, and depending on the situation it can bring in other members without writing a mention, a "shadow mention". Drafted, not owner-approved: the agent's `/room call <bot id>…` or `/room call all` without a brief, only in the turn that alone answers the user's message (the lead's or a lone mentioned bot's), refused elsewhere; the called bots starting as one batch after the caller's reply is stored, joined with any its leading mentions name, each once, and calling nobody; nobody started when the caller's turn fails, is stopped, or ends empty; bounded SOUL excerpts of the other members for the caller; guidance to call only when others really fit; the call logged as a tool event but shown only when it failed; and no event kind, wire field, or migration. Open: a small hint that a bot was brought in, and turning calls off or limiting them per group. Amends 0047 item 12, 0054 items 1 to 3 and 5, 0063 items 1 and 6, 0064 items 7 and 8, 0065 item 6, and 0067 item 6. |
| Steering a running reply | proposed | Asked for by the user on 2026-12-20 ([0065](docs/adr/0065-steering-a-running-reply.md)): a message sent during a reply should steer the running reply instead of only waiting in a queue. Drafted, not owner-approved: steering only for a plain WebSocket chat message directly behind the running socket turn of the one bot it addresses (never `@all` or several members), from the same active device with the same account and model choice, without a node action or a pressed Stop, one offer at a time; the `user` event stored once at once; `ai_steered` with `<user cursor>:<offset>` in the same turn; refusals answered later as follow-ups; an unclear offer never replayed and reported to the sender as `unavailable`; and the app splitting the reply at that offset. Whether other devices or model choices should steer is open. |
| One "Chats" list with group roots | proposed | Directed by the owner on 2026-12-20 ([0066](docs/adr/0066-one-chats-list-with-group-chats-as-roots.md)): merge the separate bot and group chat parts into one "Chats" list where bots and group chats sit side by side, in an order set freely by drag and drop; suggested by the owner the same day: a group, like a bot, opening several chats with depth below it, like Slack's DM list. Drafted, not owner-approved: a group's own name (`group_title`) apart from its chats' titles, fixed members and lead for all its chats, "General" as the first chat and "New chat" for more, each chat its own session and room; a group's own folders, moves only within one bot or group; one root order kept in the engine, changed by a relative `reorder` under the tree's lock, roots it misses appended bots then groups; `group_id`, `group_title`, `order`, `group_chat`, group `folder`, and `rename` `group`; migration `0032` making every existing group chat its own group and splitting shared group folders; roots never archived; archived group items on "Group chats" in Settings; Alt+Up and Alt+Down to reorder. Open: changing a group's members, archiving whole roots, and sharing history between a group's chats. Superseded by the flat list of the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md), groups as records with a name included. |
| New chats named by the AI | proposed | Asked for by the user on 2026-12-20 ([0055](docs/adr/0055-new-chats-open-at-once-and-the-ai-names-them.md)): "New chat" creates and opens a chat directly, without naming it or a form, and the AI chooses a fitting title from what the chat opens with. Drafted, not owner-approved: `auto_title` (migration `0028`, default `false`, no backfill) only for new direct chats created as "New chat"; only the chat's first AI turn may set a title, once, through the agent-only `/chat {"op":"title","title"}` (`{"ok":true}`; `invalid` for bad fields or titles, "New chat" in any case included; `conflict` when not eligible; `forbidden` in groups before logging; `ai_tool` `/chat title`, `chat_tree`, and `result` without the title); any rename by hand ends it, even to "New chat"; the first-message fallback stays; guidance only in that turn, without an extra model call. Open: later title suggestions and turning naming off. Amends 0047 items 3, 5, and 7. In groups `conflict` instead of `forbidden` per the proposed [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md). Naming by the bot's first turn and `/chat` superseded by the helper model of the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md). |
| Archived chats in Settings | proposed | Asked for by the user on 2026-12-20 ([0057](docs/adr/0057-archived-chats-in-settings.md)): archived items move to Settings per bot, and an archived chat must be restored before its conversation can be seen. Drafted, not owner-approved: "Archived chats" in the General group as a branch like "Bot settings" with one entry per bot and a separate "Group chats" entry; only the outermost archived items; rows with title, "Chat" or "Folder", and location, and "Restore" only, in place through the existing `archive` change; no "Archive" section, and nothing archived or below an archived folder in the tree, "Pinned", or search; the pane falling back to another visible chat or "No chats to show"; a view rule only, with the engine, API, and CLI unchanged. Amends 0047 items 3 and 6, 0026 item 1, and 0056; where the items are listed moved inside Bot settings by the proposed [0061](docs/adr/0061-archived-chats-in-bot-settings.md), then to Settings → Other → Archived chats by the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md). Open: whether it is accepted, and whether work waiting in an archived chat, such as an approval, should be signalled. |
| Archived chats inside Bot settings | proposed | Asked for by the user on 2026-12-20 after a screenshot of General → Archived chats ([0061](docs/adr/0061-archived-chats-in-bot-settings.md)): archived chats also belong inside "Bot settings". Drafted, not owner-approved: no "Archived chats" in General; one "Bot settings" branch whose "Bots" list holds every bot once and then a "Group chats" entry, also with no bots; each bot's page showing "Model order", "Approvals", and an always-shown "Archived chats" for that bot only; "Group chats" showing only its archived group chats, without "Model order" or "Approvals"; search for "Archived chats" opening the open chat's bot (else the first; left out without bots) and "Archived group chats" opening "Group chats". Amends 0057 item 1, 0056 items 1, 3, and 4, and 0026 item 1; the rows, "Restore", and the explorer and view rules of 0057 stay. Superseded by the one "Archived chats" page of the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md). |
| Replies split at tool calls and compact tool steps | proposed | Directed by the owner on 2026-12-20 ([0048](docs/adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md)): tool steps read "Doing…" while running and "Done" after, start collapsed, and take much less room; text written after a tool appears as a new message; reply text is written out smoothly, following OpenMausBot as a methodology reference. Drafted, not owner-approved: the `ai_boundary` event, its UTF-16 offset that counts text the secret guard holds back and its emission rules, the guard releasing an ordinary held last word (never a credential-shaped or ambiguous end) before a tool call, splitting older logs at visible `ai_delta` text turned into boundary markers in the app's memory, the reveal of about 400 ms per piece including a successful reply's end, the English action labels, pending approvals staying open, and the grapheme reveal with its catch-up and reduced-motion rules; since the user's report of 2026-12-22, one waiting bubble with moving dots during and after tool calls and the avatar on a reply that starts with tool steps; after the owner's reported mid-reply failures were traced to `pnpm dev` restarts, `ai_failed` `interrupted` for turns an engine stop left open and the `SIGUSR1` drain of development reloads. Open: the reveal pace for very long replies and slow devices, localizing the labels, and whether a production stop should drain too. Amends 0021 items 8 and 9 and 0024 item 1. |
| Date dividers and event times | proposed | Asked for by the user on 2026-12-20 ([0052](docs/adr/0052-date-dividers-and-event-times.md)): a date divider when the day changes in a chat. Drafted, not owner-approved: the database append time as `created_at_ms` (migration `0027`; older events 0, unknown, never backfilled), `Event` field 8 and the same field in `POST /api/chat/history`, dating each entry by the event it is keyed by, the full date on the device's calendar, and no divider above the first loaded or an undated entry; amends [0024](docs/adr/0024-tonal-chat-app-design.md) item 5. Open: showing stored times of day, relative labels, and dates in `/history`. |
| Phone chat in the visible screen | proposed | Asked for by the user on 2026-12-20 ([0059](docs/adr/0059-phone-chat-in-the-visible-screen.md)): the app is still awkward on an iPhone, especially in Safari, and does not feel like a chat app. Drafted, not owner-approved: the app and dialog scrims sized to the Visual Viewport through one constructed style sheet with a `100dvh` fallback, no page scrolling, pinch-zoom kept, 16px messages and tighter spacing below `sm`, the 56px header below `sm` and on touch screens below `lg`, a log that shrinks before the composer, the "Send" Return key with Enter sending, composition-ending Enters ignored, Send and Stop keeping focus, and the phone group-chat composer row; amends [0041](docs/adr/0041-chat-markdown-and-formatting.md) item 1 below `sm`. Open: a new-line key on phones, and phone density for channel messages, date dividers, and reminder notes. |
| Shared USER profile | proposed | Directed by the owner on 2026-12-20 ([0060](docs/adr/0060-one-user-profile-shared-by-every-bot.md)): one USER profile per engine, shared by every bot in direct chats, for durable facts the user states about themselves (name, how to be addressed, general communication preferences), with SOUL as the bot's own identity and voice changed only on the user's explicit wish, MEMORY for confirmed experiences and project facts and decisions, knowledge in documents, procedures in skills, and group chats with SOUL as their only document (their `/history` stays). Drafted, not owner-approved: no UI as the current scope, migration `0029` with one content-only row without `bot_id` under a unique partial index, 8192 bytes, starting empty with no copy of older memories, `context` as `{"soul","user","memory"}`, read, history, and edit by ID through any bot, no links, sources, search, or embeddings, agent edits in direct chats without approval, never the idle review, the context block with all three keys, the six-number stamp, and the guidance. Open: whether agent changes to USER should need an approval, and how reliably models keep one-off and inferred preferences out. Item 7 (never in groups) superseded in part by [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md): USER is still never group context, but readable and editable there on request. |
| MCP servers assigned to bots | proposed | Asked for by the owner on 2026-12-20 ([0062](docs/adr/0062-mcp-servers-assigned-to-bots.md)): register MCP servers in Settings and assign each to chosen bots or to all bots. Drafted, not owner-approved: remote Streamable HTTP by URL only, without authentication or local (stdio) servers; the engine as the MCP client through the agent's `/mcp` (`list`, `tools`, `call`) instead of the CLIs' own MCP configuration; `bot_ids` `null` for all bots including later ones, an array for chosen bots, `[]` disabled; the `mcp` setting with migration `0030`, `GET`/`POST /api/mcp`, random never-reused IDs, fixed names and URLs, and the limits; public HTTPS only with resolved addresses checked and pinned, and `CROFFLE_MCP_ENDPOINTS` for exact private URLs; calls under the bot's "Commands and files" approval with rechecks before each request; the Settings → Connections → MCP servers page. Open: a separate approval category or per-tool allowlists, and MCP resources and prompts; authentication is drafted as OAuth sign-in in [0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md). |
| OAuth sign-in for MCP servers | proposed | Asked for by the owner on 2026-12-20 ([0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md)): authentication tokens for MCP servers, based on OAuth; the owner's rule of [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) that no token reaches PostgreSQL stays. Drafted, not owner-approved: an optional sign-in per registration shared by its assigned bots; authorization code with PKCE `S256`, public clients only (typed client ID or dynamic registration), no pasted tokens or client secrets; RFC 9728, RFC 8414, and OpenID Connect discovery with issuer, resource, and RFC 9207 checks; the callback on the engine's `https` or loopback origin; AES-256-GCM files (their key now per [0078](docs/adr/0078-one-engine-secret-key.md)) on the `ai-profiles` volume, metadata in migration `0033`; refresh, `401` without retry, approvals bound to the sign-in; `GET`/`POST /api/mcp/oauth`; disconnect without revocation at the provider; the page. Open: key rotation, revocation at the provider, and acceptance. |
| Natural replies and quiet memory steps | proposed | Directed by the owner on 2026-12-20 ([0067](docs/adr/0067-natural-replies-and-quiet-memory-steps.md)) after replies announced saves as using croffle's memory feature or profile and then confirmed them again: introductions and a new name or character for the bot answered naturally and remembered quietly, one short confirmation only after an explicit request to remember succeeded, remembered facts used without naming their source, quick actions unannounced and long work reported in the user's terms, failures said honestly, how it works explained when asked, and routine memory actions quiet in the chat. Drafted, not owner-approved: the guidance text and its examples, no filtering or rewriting of replies, `ai_tool` `/memory read`, `edit`, and `link` for the bot's own SOUL or MEMORY or the shared USER by ID (`/doc context` and every other `/doc` label unchanged), and the app hiding those steps and `/doc context` while running or after success while failures, stopped turns, approvals, and ordinary document steps still show. Not verified with real CLIs. |
| Node names | proposed | Asked for by the owner on 2026-12-22 ([0072](docs/adr/0072-node-names.md)): the host name by default, changeable. Drafted, not owner-approved: sent only in the authenticated `auth` frame to an engine that announces it, migration `0034`, `POST /api/nodes/{id}/name`, and renaming in Settings → Nodes and Settings → Devices. Open: whether the agent should see names, and whether a node may withhold its host name. |
| Ready-to-run Mac bundle | proposed | Directed by the owner on 2026-12-22 ([0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md)): one folder with the compiled node and the intact, signed `CuaDriver.app`, nothing to install, macOS permissions held by Cua Driver, and Cua's AI cursor visible. Drafted, not owner-approved: one bundle per processor type, the checks and the app beside the node before `/Applications`, how the driver's service runs, the shared 20-second input session, the manual workflow, and the "Add node" steps. Open: a run on a real Mac, an Apple Developer ID and notarization for `croffle-node`, where bundles are published, and acting without moving the real pointer. |
| A browser for each bot | proposed | Approved by the owner as a direction on 2026-12-22 ([0079](docs/adr/0079-browser-for-bots-on-a-node.md)): a browser capability of a node apart from the desktop, agent-browser, `/browser` in the `croffle` tool, its own `browser` scope, one persistent profile per node and bot, frames over the node link, take and return of control, and Docker Compose. Drafted, not owner-approved: a node of its own instead of the engine container, action and message shapes, limits, the "Computer use" approval category, what is logged, the container's settings, and the labels. Open: an approval category of its own, blocking private addresses, clearing a profile in the app, stronger separation between bots, and the OLLO VM image. |
| One Screen for computer and browser | proposed | Asked for by the owner on 2026-12-22 ([0082](docs/adr/0082-one-screen-for-computer-and-browser.md)): Browser Use and Computer Use in one screen in the Computer Use design, with a switch below the picture, the screen the AI is working on by default, a later moment to hide a view that opened on its own, and the header's "Screen" button as a pin toggle. Drafted, not owner-approved: the labels, the `:browser` suffix of `ai_screen`, a browser opening on its own, following the last action sent, what the pin does in each state, what an unavailable source shows, control only in the expanded view, and 30 seconds instead of 5. Open: whether 30 seconds feels right, and a setting that turns opening on its own off, perhaps for the browser alone. Supersedes 0079 item 9 and parts of its item 6 and of 0071 items 4 and 8, and amends 0071 items 4 to 9. |
| Names instead of internal IDs | proposed | Directed by the owner on 2026-12-22 ([0083](docs/adr/0083-names-instead-of-internal-ids.md)): the app need not show IDs, in every feature. Drafted, not owner-approved: which IDs still appear (those of other services that Settings asks for, custom model IDs, message text, commands, and approval requests), numbers for equal names, the words for something without a name, mentions by name, and stored titles of new channel chats without platform IDs (the app does not list these chats, per the proposed 0087); the API, wire format, agent tools, and operator commands unchanged. Open: node names in typed commands and in `croffle-engine devices`. Supersedes 0042 item 11, 0047 item 10, 0056 item 1, 0057 item 1, 0071 item 1, and 0072 items 1 and 3 in part. |
| Grouped tool steps | proposed | Suggested by the user on 2026-12-22 ([0073](docs/adr/0073-grouped-tool-steps.md)): three or more tool calls grouped automatically, and a click that lists them. Drafted, not owner-approved: only steps of one bot with nothing visible between them, approvals never grouped, a closed line that tells the number of calls and any running or failed one without a false success, the same steps inside, and an opened group staying open as it grows; display only. Amends 0048 item 5. |
| Tool steps in plain words | proposed | Asked for by the user on 2026-12-22 ([0081](docs/adr/0081-tool-steps-in-plain-words.md)): more descriptive tool steps, without who ran them and without internal commands shown as commands that were run. Drafted, not owner-approved: the phrases for computer and browser actions, a plain line when there is nothing more to read, and which steps still open; display only. Open: whether a step should name its node when a bot has several. Supersedes 0048 item 5 in part and amends 0073 item 4. Superseded in part by 0088 (proposed) for the AI's shell commands. |
| Existing Composio connections | proposed | Directed by the owner on 2026-12-22 ([0091](docs/adr/0091-use-existing-composio-connections.md)): after a project key is entered, the project's existing connections show up by themselves, and the user picks one and gives it a label and bots without a new sign-in; a new connection is a separate action; several accounts are added one at a time; saved profiles get there as easily. Drafted, not owner-approved: the owner check with a "Composio User ID" asked for when needed, what is left out of the list, and no revoking, deleting, or reconnecting of such a connection by croffle. Amends 0070 items 6, 8, and 9. |
| Shell commands kept out of the shared log | proposed | Drafted after the owner said on 2026-12-22 that long commands are unreadable and asked whether secrets could be exposed ([0088](docs/adr/0088-shell-commands-kept-out-of-the-shared-log.md)); the owner has not approved the answer: a label and a fixed outcome instead of the command and output for the AI's `/run` without an approval, the command and output of older tool steps hidden as far as the app can match them, and old records neither rewritten nor deleted. Typed `/run`, approvals, file actions, and what the AI receives are unchanged. Open: whether the exact command should be readable on request, whether the AI's file actions follow, and whether old records can be deleted. Supersedes 0081 and 0046 in part. |
| Connected apps | proposed | Directed by the owner on 2026-12-22 ([0077](docs/adr/0077-external-ai-apps-connect-to-a-bot.md)): AI apps outside croffle talk to a bot, sign in through OAuth instead of a pairing token, and use exactly one address, `/mcp`, with the bot chosen while approving; addresses per bot were declined. Drafted, not owner-approved: the permissions and tools, consent on a paired device, the external profile and shared notes as all an app can read, the isolated `ask`, items that wait for the user, limits, lifetimes, storage, and routes. Open: which permissions start on, whether a bot may see these messages in chat, badges, sharing existing documents, and several bots in one app. |
| Details of integration providers | open | [0070](docs/adr/0070-optional-integration-providers.md) is accepted; its drafted details and open questions are not settled: an approval category of their own for integration calls, Manual by default for writes; an account chosen for a schedule; and what the check with real accounts shows. Importing accounts that already exist in a Composio project is drafted in [0091](docs/adr/0091-use-existing-composio-connections.md) (proposed). |
| AI delta retention | open | Every coalesced `ai_delta` event stays in the append-only log; retention or compaction is not decided ([0003](docs/adr/0003-transport-and-wire-format.md), [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). |

## Out of scope

- **Backups.** Backing up engine data and VMs is the OLLO platform's concern,
  not croffle's.
- **Multi-user or multi-tenant engines.** One engine serves one user.
- **Relay tunnels.** The engine is reached directly through its exposed port.

## Glossary

- **engine**: The single central service. It owns bots, chat, memory,
  routines, and channels, stores the event log, and serves the web UI. The
  user interacts only with the engine.
- **node**: A computer (physical machine or VM) that the engine controls. It
  provides screen, browser, shell, and file capabilities and connects
  outbound to the engine. In M3 it is the `croffle-node` program, started
  by the operator, acting as the OS user that runs it. Its **node name**
  is the one the user gave it, else its host name; the app calls it
  "Unnamed node" when it has neither, and only its number selects it.
- **scope**: A capability granted to one node: `shell`, `files`,
  `screen`, or `browser`. A node can use only scopes that are both granted
  in the engine and offered in its own configuration (its **effective**
  scopes). A **pending** node has no granted scopes yet.
- **browser node**: A node that offers the `browser` scope, normally the
  Compose service `browser`, which offers nothing else
  ([0079](docs/adr/0079-browser-for-bots-on-a-node.md), proposed).
- **browser control**: Who acts in a bot's browser: the bot, or the one
  viewer that took control. The engine enforces it, unlike **takeover** of
  a desktop, which does not stop the bot
  ([0079](docs/adr/0079-browser-for-bots-on-a-node.md), proposed).
- **node root**: The directory (`CROFFLE_NODE_ROOT`) where a node runs shell
  commands and below which its file access is confined.
- **bot**: An agent configured in the engine, with its own chats,
  memory, routines, and its own ordered AI steps (accounts and models).
- **chat**: One conversation, stored as one engine session with its own
  history and reply queue (not the planned node **session** below). A
  **direct chat** belongs to one bot, which may have any number; its
  **primary chat**, "General" at first, is the one `GET /api/bots`
  lists. A **group chat** is one chat with 2 to 64 fixed **members**, one
  of them the **lead**; "group" means nothing else, and chats with the
  same members are independent
  ([0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md),
  proposed). Leading `@Name`, `@#<id>`, or `@all` **mentions** name the
  members who answer; without one, the lead answers. Several answer at
  once as one **batch**
  ([0047](docs/adr/0047-chat-explorer-and-group-chats.md),
  [0064](docs/adr/0064-several-group-members-answering-at-once.md),
  proposed); the bot that alone answers a message may bring in other
  members once, with a **room call** or the same kind of mentions at the
  start of its reply
  ([0054](docs/adr/0054-one-visible-question-between-group-members.md),
  [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md),
  proposed).
- **room call**: The agent's `/room call`, with which the bot that alone
  answers a group message brings in other members without a mention (a
  "shadow mention"). They answer after its reply, to the user's message;
  the call carries no text, and the chat shows it only when it failed
  ([0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md),
  proposed).
- **chat folder**: An optional folder in "Chats", one level deep, that
  holds chats of any bots and changes nothing about them.
  **Archiving** a chat (its archive icon) or a folder only hides it, a
  folder with its chats, until it is restored in Settings → Other →
  Archived chats; nothing is deleted. **Organize** files related loose
  chats into folders by their titles, or by the shown excerpt of a chat
  still titled "New chat", only when asked
  ([0057](docs/adr/0057-archived-chats-in-settings.md),
  [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md),
  proposed).
- **helper model**: The one account and model of the engine that names
  new chats and runs Organize. It belongs to no bot, has no tools, and
  never answers in a chat (not the channel **helper** program `croffle`)
  ([0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md),
  proposed).
- **provider**: The AI engine of an account or step: `codex` (Codex CLI)
  or `claude` (Claude Code CLI). Where the app names a bot's provider,
  it means that of its first step. A bot whose only step is the
  unbound Auto step is **not connected** (`ai.default` stores "not
  connected" as `null`; until
  [0036](docs/adr/0036-guided-sign-in-and-models-from-the-clis.md) a
  bot stored it as `[]`). The former built-in test provider `echo` was
  removed on 2026-12-20.
- **model**: The model a CLI uses for one step: "Auto" (empty: the CLI's
  own default), a model the account's CLI reports, or a custom ID. A
  **model for this chat** is picked together with its account under
  the message field and runs that conversation's messages on that
  account alone, on one device only
  ([0040](docs/adr/0040-account-and-model-for-this-chat.md), proposed).
- **model list**: What one signed-in account's CLI reports through
  `POST /api/ai/models`: model IDs and names, their effort levels and
  Fast mode, and the CLI's default; croffle ships no list of its own
  ([0036](docs/adr/0036-guided-sign-in-and-models-from-the-clis.md),
  proposed).
- **effort**: How hard a step's model reasons, passed to its CLI: "Auto"
  (none passed) or a level the CLI reports for the model. An **effort
  for this chat** temporarily replaces the first step's effort.
- **Fast mode**: A provider's faster, costlier speed, offered only for
  models whose CLI reports it, on or off per step and for one chat;
  never automatic.
- **step**: One entry of a bot's AI order: an AI account and a model,
  optionally with an effort and Fast mode.
  Steps run first to last; a single **automatic step** stands for every
  account of one provider, oldest first, and a single **unbound Auto
  step** (no provider, no account) stands for "no account chosen yet"
  and runs nothing. A bot always has at least one step
  ([0034](docs/adr/0034-ordered-account-and-model-steps.md),
  [0036](docs/adr/0036-guided-sign-in-and-models-from-the-clis.md),
  both proposed).
- **AI account**: One login to a provider through its CLI. The engine
  stores only its metadata; the login itself lives in the account's
  **profile directory**, a randomly named `0700` directory on the AI
  volume that the CLI uses as `CODEX_HOME` or `CLAUDE_CONFIG_DIR`.
- **Connect AI**: The chat card, shown while a bot has no signed-in
  account of its provider, that lets you choose a signed-in account for
  the bot or create and sign in a new AI account with one tap (M7,
  order in [0032](docs/adr/0032-at-a-glance-ui-and-first-view-review.md)).
- **first-view review**: Looking at the final rendered screens of a UI
  change without explanation and checking that its purpose and state,
  next action, result and scope, and alternatives are clear; required
  before a UI change is reported done
  ([docs/quality.md](docs/quality.md#first-view-review)).
- **first sign-in**: The first time the engine records any AI account
  signed in; the only moment `ai.default` may switch on its own from
  the untouched seed (Echo until 2026-12-20, now not connected) (M7).
- **model order**: A bot's ordered list of steps (until 2026-12-20 an
  **account order** under one provider and model). A run skips
  signed-out accounts and moves to the next step when one fails before
  any output or tool call, recording an `ai_fallback` event.
- **turn**: One AI reply to one chat message, from its `ai_started`
  event to `assistant`, `ai_cancelled`, or `ai_failed`; the cursor of
  `ai_started` identifies it. A turn answering a follow-up, or one of
  several answering the same group message, names that
  message's `user` cursor in its `ai_started` text, and an automatic
  turn the cursor of the event that caused it (`scheduled`,
  `check_back`, `bot_message`, `assignment`, or `report`). The app
  shows a turn that called tools or took in steering as several
  messages with its tool steps or the steering message between them;
  it is still one turn.
- **AI boundary**: An `ai_boundary` event of a turn, written just
  before a tool call runs; its text is the decimal UTF-16 offset in the
  complete reply where the text after the call begins. It counts only
  where a tool event follows it before the next boundary or the ending
  ([0048](docs/adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md),
  proposed).
- **tool step**: One AI tool call shown in chat as a single line naming
  the action in progress or done; it opens only when there is more to
  read
  ([0048](docs/adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md)
  and [0081](docs/adr/0081-tool-steps-in-plain-words.md), proposed).
- **tool step group**: Three or more tool steps of one bot in a row,
  shown in chat as one closed line that opens to those steps. A view
  only; nothing in the log marks it
  ([0073](docs/adr/0073-grouped-tool-steps.md), proposed).
- **memory step**: An agent `/doc` `read`, `edit`, or `link` of its
  bot's own SOUL or MEMORY or the shared USER, logged as `ai_tool`
  `/memory <op>`; like `/doc context`, the chat shows it only when it
  fails or its turn ends before a result. Not a separate tool
  ([0067](docs/adr/0067-natural-replies-and-quiet-memory-steps.md),
  proposed).
- **automatic turn**: A turn no user message started: a scheduled
  prompt, a check-back, a bot message, an assignment, or a report. It
  cannot create, upgrade, or cancel schedules or start or cancel
  handoffs
  ([0045](docs/adr/0045-check-back-reminders-and-work-between-bots.md),
  proposed).
- **follow-up**: A chat message sent while an earlier message of the
  same conversation is still unanswered; the engine answers it after
  the earlier ones, in order
  ([0037](docs/adr/0037-send-during-a-reply-and-paged-history.md),
  proposed), unless the running turn takes it in as steering.
- **steering**: A message sent during a reply that the running turn
  takes in, from the same device for the same bot and model choice,
  instead of answering it in a turn of its own; an `ai_steered` event
  (`<user cursor>:<offset>`) marks where the reply stood
  ([0065](docs/adr/0065-steering-a-running-reply.md), proposed).
- **setting**: One key in the engine's settings table (for example
  `telemetry`, `ai.default`, `bot.<id>.ai`, `bot.<id>.approvals`, `mcp`,
  `channels`), validated
  against a fixed registry; each change is a `settings_changed` event.
- **session**: A per-bot workspace on a node. One node can hold sessions for
  several bots, each with its own browser or screen state. Implemented
  only for browsers, one persistent profile per node and bot
  ([0079](docs/adr/0079-browser-for-bots-on-a-node.md), proposed); every
  bot still shares the same nodes, grants, and desktop screens.
- **pairing**: Joining a device or node to an engine with a pairing link
  (engine URL plus a random single-use token), after which a per-device key
  is issued.
- **device**: A client (app or browser) paired with the engine. Any active
  device can list and revoke devices in the app (M4); the operator CLI can
  too. Revoking deletes the device; the list holds active devices and
  nodes only, with when each was paired and last connected, its last
  address, and a coarse **client label** such as "Chrome on macOS"
  ([0042](docs/adr/0042-device-list-details.md), proposed). Active
  means its key is accepted, not that it is online. A device keeps its
  key across restarts until it is revoked or disconnected. All active
  devices share the same bots and every bot's conversation.
- **actor**: The device that caused an event, recorded by the engine as the
  event's `actor_id`. Since [0042](docs/adr/0042-device-list-details.md)
  (proposed) the number lives in `croffle.actors`, numbers only, and
  stays in history after its device is revoked and deleted.
- **approval**: A pending decision on a risky action. Any active device can
  approve or deny it; the first decision wins. Made only in manual mode;
  in the default auto mode the action runs at once
  ([0046](docs/adr/0046-automatic-approval-by-default.md), proposed);
  since [0053](docs/adr/0053-approval-settings-per-bot.md) (proposed)
  made only for a category the bot's approval settings, or the
  fallback mode, set to manual.
- **approval settings**: A bot's own `auto` or `manual` choice for each
  of seven categories (commands and files, Computer use, channel
  messages, SOUL changes, skills, schedules, bot handoffs), set in
  Settings → Bot settings
  ([0053](docs/adr/0053-approval-settings-per-bot.md), proposed).
- **approval mode**: The engine-wide `CROFFLE_APPROVAL_MODE`, since
  [0053](docs/adr/0053-approval-settings-per-bot.md) only the fallback
  for bots without approval settings: `auto`
  (default) decides new risky actions, SOUL changes, skill activations,
  and schedules at once; `manual` makes them wait for an approval.
- **action**: A `/run`, `/write`, `/read`, or `/computer` chat command meant
  for a node, as opposed to chat for the AI.
- **event log**: The append-only record of everything that happens in the
  engine. Clients read it as a stream from a cursor and can resume where they
  stopped. Since migration `0027` each event records when the engine
  appended it (`created_at_ms`, 0 for older events), used only for
  **date dividers** in chat
  ([0052](docs/adr/0052-date-dividers-and-event-times.md), proposed).
- **Computer Use**: The ability of an LLM agent to operate a computer through
  screen, mouse, keyboard, browser, shell, and file actions. Nodes expose it
  to the engine as an MCP server; in M3 screen input goes through Cua
  Driver, and since the proposed
  [0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md) the
  agent also sees the screen through it (**screen observation**).
- **MCP server**: A remote Model Context Protocol endpoint registered
  under Settings → Connections → MCP servers and **assigned** to chosen
  bots, to all bots (including later ones), or to none; the agent of an
  assigned bot reaches it only through its `/mcp` action, over
  Streamable HTTP from the engine
  ([0062](docs/adr/0062-mcp-servers-assigned-to-bots.md), proposed).
  Not the node's own MCP server of **Computer Use**.
- **MCP sign-in**: An optional OAuth sign-in of one **MCP server**,
  started from Settings and shared by every bot the server is assigned
  to; its tokens live only encrypted on the `ai-profiles` volume under
  the **engine secret key**, never in PostgreSQL. **Disconnect** forgets
  it on the engine and makes the server anonymous again
  ([0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md), proposed).
- **connected app**: An AI app outside croffle that signed in through
  OAuth at the engine's own MCP address, `/mcp`, and may talk to the one
  bot the user picked while approving it. It is no **device** and no
  **MCP server**: it sees only the bot's **external profile**, **shared
  notes** if permitted, and what was exchanged over its own connection
  ([0077](docs/adr/0077-external-ai-apps-connect-to-a-bot.md),
  proposed).
- **external profile**: The name, description, and capabilities of a bot
  written by the user for **connected apps**; not its SOUL.
- **shared note**: A note the user wrote or published for the
  **connected apps** of one bot; not a **document**, and not given to the
  bot in its chats.
- **integration provider**: An optional outside service, for now only
  Composio, that gives bots access to apps. It can have several
  **provider profiles** (Composio projects, each with its API key), and
  each profile several **connected accounts**, also of the same app; each
  account is its own `/mcp` target, assigned to bots separately
  ([0070](docs/adr/0070-optional-integration-providers.md)). Not an
  **MCP server** registered by URL.
- **account choice**: The user's answer to which **connected account** a
  bot uses for one app in one turn, asked by a card in the chat when
  several fit. It is not an approval of what the bot does with it
  ([0070](docs/adr/0070-optional-integration-providers.md)).
- **channel**: An external chat service (Slack, Discord, Telegram) through
  which bots receive events and reply. In M5 each enabled platform has one
  **linked room** (a Slack or Discord channel, or a Telegram chat), set
  by the operator; it is the only place messages are read from and sent
  to.
- **channel connection**: One Discord or Slack bot, or one incoming or
  outgoing webhook, set up under Settings → Connections → Channels. It
  has one **owner bot** ("Answering bot" in the app), which alone receives
  and answers its events and can be changed, except for an outgoing
  webhook; other bots use it only through a **grant** (send, react, read)
  ([0076](docs/adr/0076-channel-connections-owned-by-one-bot.md) and
  [0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md),
  proposed). Separate from the **linked rooms** of M5.
- **follow-up** (channels): A message that a channel connection answers
  without a new mention or keyword because its bot is already taking part
  in that thread or channel, for a set time.
- **channel event**: A message received from a linked room, stored in the
  default bot's conversation as an event of kind `channel`. It is untrusted
  external text: never a command or an approval, and never forwarded to
  the AI on its own; since M6 the agent can pull recent ones as untrusted
  data. The messages, answers, and results of a **channel connection** are
  stored as events of the same kind. None of them is sent to the app
  ([0087](docs/adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md),
  proposed).
- **channel-only chat**: A chat the engine made for a conversation of a
  **channel connection**, in which the user never wrote. It is kept for
  context but not listed in the app (0087, proposed).
- **channel tools**: `/say`, `/react`, and `/recent`, which only the AI
  agent calls during a turn (through its `croffle` tool or the `croffle
  channel` helper command), never a user (M6).
- **sponsoring device**: The active paired device named by
  `CROFFLE_CHANNEL_DEVICE` that channel events are attributed to; channels
  stop accepting and sending while it is not active.
- **routine**: A scheduled or triggered task that a bot runs without a direct
  user message. Today a repeating scheduled prompt or waking reminder.
- **schedule**: An approved future delivery in one chat (approved by a
  device in manual mode, by the turn's device at once in auto mode),
  created by the agent with `/schedule`: a **reminder** wakes the bot
  for a **check-back** turn in that chat on its note (one from before
  [0045](docs/adr/0045-check-back-reminders-and-work-between-bots.md)
  posts its text without AI until upgraded); a **scheduled prompt**
  runs a turn of the bot on its text, without a user message. It acts
  with the approving device and ends with that
  device's revocation
  ([0044](docs/adr/0044-scheduled-reminders-and-prompts.md), proposed).
- **handoff**: A one-way message (`send`) or a delegation (`delegate`,
  1 to 4 jobs) from one bot's chat to other bots with `/bots`; each job
  is a turn in the target's primary chat on a brief, and a delegation
  ends in one **report** turn in the source chat. Its approving device
  is the actor of those turns, and revoking it drops what has not
  started
  ([0045](docs/adr/0045-check-back-reminders-and-work-between-bots.md),
  proposed).
- **document**: One note of one bot (USER, of no bot, is the one
  exception), stored as a row in the database:
  a Markdown body with front matter in separate fields (title, summary,
  tags, aliases, status, metadata), outbound **links** to other
  documents of the same bot by ID, versions, and **sources** (the events
  it came from). Decisions, knowledge, and journals are all documents
  ([0031](docs/adr/0031-bot-documents-memory-and-search.md), proposed).
- **SOUL**: The document that states a bot's identity and voice; loaded
  into every new AI session, changed only when the user explicitly
  changes who the bot is, by a device or by the agent (with approval in
  manual mode).
- **USER**: The one document per engine, of no bot, that holds durable
  facts the user stated about themselves (name, how to be addressed,
  general communication preferences) as third-person facts; content
  only, given to every bot in direct chats, and to a bot's answers in
  Discord and Slack only where the user turned that on, never to group
  chats as context (their agent may still read or edit it on request) or
  to automatic learning
  ([0060](docs/adr/0060-one-user-profile-shared-by-every-bot.md),
  [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md),
  [0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md),
  proposed).
- **MEMORY**: The document that holds a bot's confirmed work, facts, and
  decisions in short lines and points to other documents for detail;
  loaded into every new AI session and kept short by the agent, Capture,
  and Consolidation.
- **Capture**: A separate, one-shot run of a bot's own AI, without tools,
  that proposes facts from recent direct chats; the engine checks them and
  files them in MEMORY or topic documents. Called **idle review** before
  the proposed
  [0090](docs/adr/0090-capture-consolidation-and-skill-learning.md), as
  still in `CROFFLE_IDLE_REVIEW`.
- **topic document**: A document that the engine made for one subject, with
  `metadata` `{"kind":"topic","learned":true}` (0090, proposed).
- **Consolidation**: The engine's own tidying of MEMORY and topic
  documents, without a model: archiving replaced and expired notes,
  dropping repeats, and making room (0090, proposed).
- **Skill Learning**: An optional, separate run of a bot's own AI that
  drafts a disabled **skill** from finished work in a chat, or improves
  such a draft (0090, proposed).
- **chat notes**: One short text kept for a single direct chat with
  `/thread`, never loaded elsewhere; not a document, and not **MEMORY**
  (0090, proposed).
- **memory skill**: The fixed, read-only instructions bundled in the
  engine that every chat turn gives the AI outside the user's message,
  explaining how to use `/doc` as its memory and, since 0039, the other
  agent tools; not a document
  ([0038](docs/adr/0038-built-in-memory-skill.md), proposed).
- **task**: A document of a bot with `metadata.kind` `task`, a state
  (`pending`, `in_progress`, `done`), and a priority, kept by the agent
  with `/task`; a list entry, not a reminder
  ([0039](docs/adr/0039-agent-history-task-skill-and-node-tools.md),
  proposed).
- **skill**: A document of a bot with `metadata.kind` `skill` holding a
  procedure, drafted by the agent with `/skill`; only an enabled version
  (approved by the user in manual mode) is **active**, and only active
  skills are listed to the model. Not to be confused with the built-in
  memory skill
  ([0039](docs/adr/0039-agent-history-task-skill-and-node-tools.md),
  proposed).
- **engine secret key**: The one key, known only to the engine, from
  which it derives the keys that encrypt MCP sign-ins, integration API
  keys, and the secrets of channel connections. It is
  `CROFFLE_SECRET_KEY` or, without that, a key the engine generated and
  keeps in `engine.key` outside the AI home
  ([0078](docs/adr/0078-one-engine-secret-key.md), proposed). Not the
  **proxy key**, a device key, or a provider's API key.
- **proxy key**: The random `CROFFLE_PROXY_KEY` shared by Caddy and the
  engine. Caddy sends it with each request to prove that the forwarded
  client address came from Caddy.
- **OLLO**: The commercial cloud brand that sells VMs running the OLLO VM
  image (engine and node preinstalled).
- **native shell**: The Tauri v2 app in `native/` that opens the
  engine-served web UI of one configured engine origin and keeps the
  device key in the operating system's credential store.
- **floating screen**: The live view over the open chat of its
  **source**: a computer (one node's desktop) or a browser (one bot's, on
  one node), chosen with the switch below the picture. The user opens it
  from "Screen", which also pins it, or it opens on its own when a bot in
  that chat uses the screen or its browser, which the engine marks with
  an `ai_screen` event
  ([0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) and
  [0082](docs/adr/0082-one-screen-for-computer-and-browser.md),
  proposed). It always starts as a view-only preview.
- **step screenshot**: A small picture of the **floating screen** that the
  app puts into the open chat after a bot's step, only while the user has
  turned that on. It lives in that page's memory and is not one of the
  AI's own screenshots
  ([0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md),
  proposed).
- **takeover**: The interactive mode of the expanded **floating screen**
  of a computer (a browser has **browser control** instead),
  in which the user's mouse and keyboard reach the node's screen; the
  default preview is view-only. Preview and takeover are states of the app's viewer, not
  a separate permission: the node accepts input from the one authorized
  viewer. On macOS the node posts takeover input itself as `CGEvent`s
  ([0051](docs/adr/0051-built-in-screen-on-macos-nodes.md), proposed).
- **telemetry preference**: The engine-wide choice whether the app may
  send usage and crash reports, stored as the `telemetry` setting. It
  starts enabled and unanswered; nothing is sent until a device answers.
