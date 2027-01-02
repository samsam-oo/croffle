# croffle product context

This file is the single source for croffle's product scope, decided and open
items, and shared terms. Decisions themselves live in [docs/adr/](docs/adr/);
see [docs/README.md](docs/README.md) for the index.

**Transport amendment, 2026-12-31:** the [active RPC inventory](docs/rpc.md)
replaces endpoint-shaped paired API references in the older feature details
below. Those names document retired interfaces/domain body shapes, not live
HTTP routes or HTTP authentication/header instructions. Historical ADRs
retain their original decisions. The coordinated engine/web/native 1.0.3
switch has no 1.0.2 fallback; retained bootstrap, peer, external and static
protocols are listed separately.

## What croffle is

croffle is an open-source bot platform. It consists of:

- one **engine**, the only component the user talks to, and
- any number of **nodes**: computers that the engine controls through
  Computer Use.

Watching each bot's browser or screen live inside the app is the core
feature. An engine has one owner and can have other [local accounts](README.md#local-accounts).
Everyone, including the owner, pairs devices to their own account. A
username is for finding a friend, not signing in. Pairing uses no password.
Friends can share chats and selected bots on one engine or, with
[federation](README.md#hosting-a-shared-room), across engines.
Everyone stays paired to their own account.

croffle is built from scratch. OpenMausBot serves only as a methodology
reference. **Import a bot** reads its data format (proposed
[0281](docs/adr/0281-import-from-openmausbot.md)); its code is not used.

The commercial goal is to sell OLLO cloud VMs. The OLLO VM image, which comes
with the engine and a node preinstalled, is open source as well. A VM is not
tied to a single bot: one node holds separate sessions for several bots.

## Current status

- **Active account links** (owner direction, item 44; proposed
  [0440](docs/adr/0440-active-account-links.md)): app-issued device and
  invitation links support selectable expiry, no expiry, reuse, active-only
  listing and cancellation. Sign-in links belong to one account; all managers
  share invitations. **Pair another device** and **Invite member** ask for the
  expiry and reuse first. Devices and Members list their usable links, and
  Settings → Connections → Issued links has both kinds. Disconnect revokes the
  active device and its links, not other devices' links.
  [RPC](docs/rpc.md#active-account-links), migration `0223` on the existing
  tables. Back up first.

- **Explicit chat references and form mentions** (owner direction, items
  28/28b; details drafted in proposed
  [0418](docs/adr/0418-explicit-chat-mentions-and-form-references.md)):
  plain text `#[42:선택한 제목]` selects a chat by ID. Only genuine paired-user
  input in an ordinary private one-to-one destination can disclose bounded
  excerpts of a currently readable source, including visible private groups
  and shared-room logs; permissions are rechecked at every read. Group/friend
  destinations retain only the selected raw title link, never refreshed
  metadata or content. Hidden/archive/connected-app sources and automatic or
  model input grant no access. Up to four distinct IDs per message/form,
  6 KiB of marked other-chat data; `/history` `read` with `chat_id` and optional
  exclusive `before_cursor` reads more only for explicit selections in the
  current turn. Ordinary history/automatic recall still exclude rooms.
  Submitted text/textarea/location and allowed free `other` answers resolve
  `@`/`#` references inline or on late delivery; unchanged bot-authored defaults,
  option labels, files and photos grant nothing. No dispatch or resolved
  excerpt/title persistence in answer summaries. In the app `#` lists the
  chats by title in messages and question cards, and a message shows a chosen
  one as a link (proposed
  [0444](docs/adr/0444-choose-chats-with-a-number-sign.md)). No migration or
  real-model verification here. Alerts, previews and search results made by the
  engine show `#제목` from the selected label, without a title lookup or new
  field; stored messages retain the original token. See
  [exact grammar and picker RPC](docs/rpc.md#explicit-chat-mentions),
  [model contract](docs/documents.md#explicit-chat-references) and
  [disclosure limits](docs/security.md#explicit-chat-mentions).

- **Discord and Slack prompt cache** (owner direction, 2027-01-01;
  details drafted in proposed
  [0427](docs/adr/0427-stable-channel-prompt-prefix.md)):
  channel/silence guidance, owner instructions and permitted SOUL move to
  Claude's appended system prompt or Codex's developer instructions.
  MEMORY, USER, history, updates, the message, time and per-message learning
  guidance stay untrusted user input. Existing sender/document gates, app
  tools and fresh one-shot sessions remain; incoming webhooks are unchanged.
  No UI, table or migration. Cache savings are unverified: the owner must
  [compare two-message usage records before and after rollout and revert
  the isolated change if cache reads do not grow](docs/channels.md#prompt-cache-rollout-and-rollback).

- **Updates and live settings** (owner direction, 2027-01-01; details
  proposed): [engine updates](docs/adr/0419-engine-updates.md) allow a
  short disconnect, drain on `SIGTERM` and resume only work safe to start
  again. [Standalone node updates](docs/adr/0420-node-updates.md) require
  an explicit request, not an automatic install; the button is in
  Settings (proposed [0434](docs/adr/0434-nodes-on-the-devices-page-and-a-page-for-each.md)).
  [Channel settings](docs/adr/0421-channel-reload.md)
  can change without cycling unrelated connections.

- **Question-card pictures and photo answers** (owner approved H option A
  for both, 2027-01-01; details drafted in proposed
  [0435](docs/adr/0435-images-in-question-cards-and-photo-answers.md)):
  question pictures below the question, small pictures beside choices, a
  selection action in the enlarged view, and a separate photo-answer
  question are the approved direction, after
  [0431](docs/adr/0431-questions-without-a-deadline.md). The app shows all of
  them; photos are uploaded only when the answer is sent, and a failed one is
  sent again without the others. Not tried on a real phone or with a real AI.
  `questions[].images` and choice `image`/`gallery` references can use
  several visible chat galleries from the same bot, chat and turn, never
  channel-only ones, not only the newest six pictures. New `photo` answers
  use existing device-bound uploads, six
  per card, 4 MiB each and 8 MiB together. Both providers receive all answer
  photos inline or with a late-answer continuation; prompt pictures are not
  returned. Ordinary `QuestionsGet.requests` stay unchanged; photo cards
  use additive `photo_requests`. Missing, expired, used, foreign or oversized
  submissions fail clearly without closing the card; only exact
  same-device retries of a successful photo answer are idempotent.
  `ask_resolved` keeps wire `Event.image_count` zero; its JSON `text`
  carries an additive `image_count` only for photo answers. No protobuf
  tag is added. Migration `0221` changes `events_image_kind` and adds a
  nullable retry digest on `asking`, **no new table**. Back up existing
  databases including images before upgrading. Photos stay in chat history
  and backups, may contain unfiltered secrets or metadata, and go to the
  bot's provider and CLI session. This is not a secure form or an erasure
  feature. [Contract](docs/rpc.md#questions-and-saved-answers);
  [privacy](docs/security.md#questions-to-the-user).

- **Coding workers** (owner direction 2027-01-01, proposed
  [0423](docs/adr/0423-node-coding-workers.md)): `/acp` delegates to Claude
  Code on an opted-in node. Sessions link to chats without transferring bot
  authority. The engine schedules questions and unread completions; devices
  have [RPC actions and paged progress](docs/rpc.md#coding-workers).
  Migration `0210`; [upgrade and node setup](README.md#coding-workers).
  The screens (owner directions with confirmed drafts, details in proposed
  [0436](docs/adr/0436-coding-work-beside-and-below-the-chat.md)): chips above
  the message field that open a sheet on a phone, and tabs beside the browser's
  on a computer. Approval, questions, further instructions and Stop are only in
  the work itself; changed files and output are folded and read when opened.
  Needs a new engine; with an older one nothing is shown. An approval sends no
  push message. Not verified with a real Claude Code login, on real phones, in
  Safari or in the native apps.

- **Reading in chats** (owner-directed 2027-01-01 with confirmed drafts; details
  drafted in proposed [0432](docs/adr/0432-archived-chats-open-read-only.md) and
  [0433](docs/adr/0433-tables-tool-steps-questions-and-pictures-in-chats.md)):
  an archived chat opens in place, read only, with **Restore chat** instead of
  the message field. Tables are numbered sheets with Copy in the corner, an
  opened tool step adds one line, a question leaves the text before it in view,
  and tiles paint small copies of large pictures. Web client only, no engine
  change; not tried in the real apps or on a real Mac.

- **Reactions** (owner-directed 2027-01-01; details drafted in proposed
  [0414](docs/adr/0414-private-chat-reactions.md) and
  [0415](docs/adr/0415-room-reactions.md)): own private one-bot chats gain
  reactions in the existing log; bots use `/reaction`, not platform `/react`.
  Shared/friend rooms and the actually answering bot in private Ask use room
  reactions; Ask never admits the human bot owner. Any recognized emoji
  grapheme up to 64 bytes, eight active per actor/message. Older peers retain
  legacy human reactions; advanced reactions need negotiated support.
  [RPC fields and limits](docs/rpc.md#private-chat-reactions).
  Migration `0207` adds an index, no table. Update engine and clients together
  and reload tabs. No private multiple-bot groups. The app has six quick
  reactions and a panel with every emoji in both kinds of chat.

- **Persona-aware Organize and automatic filing** (owner direction,
  2027-01-01; details drafted in proposed
  [0412](docs/adr/0412-persona-aware-organize-and-automatic-filing.md)):
  two loosely related chats may make a folder; eligible earlier machine
  placements may move. The existing helper receives bounded bot identity
  data as quoted hints, never MEMORY or USER. Automatic first-message
  filing can create folders and move related chats in its existing title
  request. Manual placements, pins, hidden/archive branches and shared rooms
  are protected. Migration `0217` adds undo columns only; automatic undo IDs
  are discoverable through `ChatTreeGet` for one hour, independently of the
  latest manual undo. No new automatic-undo UI is included. See the
  [upgrade notes](README.md#upgrade-and-operation); undo retracts neither
  disclosure nor topic caches.

- **Stricter recall and explicit provenance** (owner direction,
  2027-01-01; details drafted in proposed
  [0413](docs/adr/0413-strict-recall-and-explicit-context-provenance.md)):
  automatic recall prefers no excerpt over a broad one-word match.
  Qualifying excerpts identify another chat or a learned note, with safe
  title, honest date and begin/end warnings; explicit history discovery
  remains broader. Cross-chat notices, handoffs and helper-learning context
  identify their source, while saved memory is not presented as the current
  transcript. The ask guide requires cards to include all answering context
  because preceding prose or tables can be hidden. This is backend/model
  guidance, not a new card design. The isolation audit found no concrete
  session/cache routing defect; runtime sessions are retained, so old
  attached excerpts are not purged. Real-model behavior is unverified here.

- **A browser proxy per bot** (owner-directed 2027-01-01; details drafted in
  proposed [ADR 0405](docs/adr/0405-a-browser-proxy-per-bot.md)): each bot's
  browser can have its own `http`, `https` or `socks5` proxy, set in Settings →
  Bot settings, on the default browser and on nodes. Empty is a direct
  connection. The password is sealed and never shown again. A failing proxy is an
  error, never a direct connection. A change applies when the browser starts the
  next time. Migration `0206`, no new table. Engine, web client, browser service
  and nodes update together; an older browser refuses a bot with a proxy. Tried
  by hand with the browser service, a real Chromium and local test proxies. A
  real proxy provider, a real node, macOS and the native apps are unverified.

- **One PostgreSQL database for all local workspaces** (owner-directed
  2026-12-31; details proposed in
  [ADR 0373](docs/adr/0373-workspace-row-security.md)): migration `0190`
  scopes every croffle table, key and foreign key by `workspace_id`,
  enables and forces row-level security, and makes views security-invoker.
  Serving uses non-owner LOGIN `croffle_runtime`, with transaction-local
  context and no pooled-session setting. `DATABASE_URL` remains the migration
  owner; runtime uses its password unless `CROFFLE_RUNTIME_PASSWORD` overrides
  it. Default password reuse is not protection against credential theft.
  Additional workspaces no longer need `CREATEDB` or separate databases.
  Existing installations must [stop all writers, back up databases,
  profiles and keys, provision the role, and run the offline importer](README.md#upgrade-and-operation)
  (`croffle-engine migrate-workspaces [--dry-run]`) before serving.
  Startup refuses pending imports; old source databases remain untouched.
  No online upgrade, automatic downgrade or hostile-tenant isolation is claimed.
  Verification commands and unverified operational scenarios are listed in
  [quality](docs/quality.md#workspace-row-security-and-migration).

- **Coordinated app RPC switch to 1.0.3** (owner-directed 2026-12-31;
  implementation details proposed in
  [ADR 0376](docs/adr/0376-coordinated-app-rpc-cutover.md)): the engine,
  served web client and installed macOS, Windows, iOS and Android apps ship
  together, with **no 1.0.2 compatibility or fallback**. `/rpc` carries
  typed binary protobuf domain calls, sends/decisions and the main resumable
  event log; `/rpc/media` opens bounded screen/browser/screenshot streams.
  Paired app REST and `/ws` are retired, including native Rust callers.
  [The active inventory](docs/rpc.md) lists methods and retained protocols:
  pairing, pre-auth app versions, health, peer exchanges, external
  OAuth/MCP/webhooks, static documents/assets and outbound `/node`.
  Reload existing web tabs and [update installed apps together](README.md#app-103-coordinated-upgrade).
  Existing permissions, revocation, Vault transport checks, native consent,
  OAuth bindings, encryption and masking remain. No new UI is authorized.
  Integrated checks and real-device workflows are unverified here; this
  scope is not evidence of passing tests or a published release.

- **Mentions and multiline answers** (owner-directed 2026-12-31; details
  drafted in proposed
  [ADR 0377](docs/adr/0377-mentions-anywhere-and-multiline-answers.md)):
  in a private one-to-one chat mentions are references only; the chat's own
  bot answers with the chosen model and gets the original text and referenced
  bot identities. In private groups, mentions anywhere in user prose choose
  who answers, including right after Korean text, without cutting the prose.
  The picker and highlighting follow the caret and respect IME composition.
  Already mention-enabled chats with friends use any position too, without
  changing access, explicit recipients or literal modes. Typed commands and
  bots' follow-up routing keep leading-only addressing. Text question-card
  answers and "Something else" accept several lines in growing fields; their
  existing length limits remain. Owner-confirmed draft 11 applies to every
  free-input question card in the app, including Inbox: Enter and Shift+Enter
  add newlines; only the send arrow submits. IME confirmation never submits.
  OS notification quick replies and ordinary chat-message keyboard submission
  are unchanged. Owner-confirmed New chat draft 08 keeps the title and first
  text line in place before the first send; the field and send button grow
  downward, except on a phone, where the composer is at the bottom and grows
  upward ([0442](docs/adr/0442-new-chat-composer-and-the-phone-keyboard.md),
  owner-directed 2027-01-01). The text field caps at 384px desktop / 352px mobile, or earlier
  in short visible space, where only the text scrolls. After the first send
  the existing chat behavior stays unchanged. These approvals are separate
  from the chat designs in [0385](docs/adr/0385-bot-waits-full-replies-and-compaction-divider.md)
  and [0386](docs/adr/0386-quick-chat-from-a-desktop-shortcut.md).
  No migration; real AI, devices and native input methods remain unverified.

- **Scrolling and navigation** (owner feedback, 2026-12-31; choices drafted in
  proposed [ADR 0378](docs/adr/0378-scroll-and-navigation-without-surprises.md)):
  wide and tall Markdown tables scroll in their own bounded box, with Copy
  outside it; after the reader scrolls up, older chat pages load ahead of the
  top without restarting the opening animation. Wide Settings is a non-modal
  screen ([0384](docs/adr/0384-settings-as-a-wide-screen.md)) that temporarily
  replaces the address; the desktop bot profile and Inbox's hidden-channel
  approval or question dialog (at every width) keep it unchanged. These
  temporary views add no Back, Forward or recent-page stops and preserve
  Forward entries. Phone tab roots have no in-app back swipe; detail screens
  keep their back actions. Android system Back at a tab root backgrounds the
  app; browser-owned history gestures are not claimed blocked. The browser
  picture is centered on both axes like the computer's, without resizing
  Chromium for the panel. Real-device and native-shell behavior is unverified.

- **Desktop quick chat** (owner-approved 2026-12-31: Mac/Windows input and
  bot-picker designs and transcript alternative B; details drafted in proposed
  [ADR 0386](docs/adr/0386-quick-chat-from-a-desktop-shortcut.md)): a global
  shortcut opens a small window for a question and follow-ups, with only
  history scrolling. Option+Shift+Space on Mac, Ctrl+Alt+Space on Windows,
  changeable in Settings → Shortcuts; the app shows a message on OS refusal.
  Changing recipients starts a new chat. Open in app continues the same chat.
  Unsent text stays in the hidden quick window, not in the handoff, and is not
  saved across app restarts. Quick chat is text-first: tool calls, approvals,
  interactive questions and attachments need the full app. An awaiting turn
  can look unfinished; Open in app lets the user approve or answer.
  Real macOS/Windows compilation, shortcut registration, focus, window
  controls, input methods, scaling and two-window handoff are unverified.

- **Long bot messages and waiting data** (owner-directed 2026-12-31; details
  drafted in proposed
  [0379](docs/adr/0379-reread-bot-messages-and-wait-data.md)): the whole exact
  approval, including framing and all briefs, fits 16 KiB; full briefs are
  stored and replies stay in existing events. Read pages remain 12 KiB of
  JSON-escaped text. Cut previews include `/bots read` pointers so recipients
  reread their delivered brief and senders their briefs and finished results,
  without opening another chat's history. Migration `0171`.
  `BotWaitsList` gives paired apps delegated-job states from one source
  chat, hidden/archived included, with no brief or result and a
  `reply_truncated` flag set when a report preview is cut. Paired read-only
  `BotWaitReply` pages a delegated completed reply for
  the exact source chat only while source and report `ai_started` remain
  visible. Waits bind to `source_turn`, replies to `report_turn` with each
  target's name. Stored handoffs survive reloads; a report starting is not a
  finished report. The owner-confirmed chat designs
  ([0385](docs/adr/0385-bot-waits-full-replies-and-compaction-divider.md))
  show one grouped wait below the requesting message and a separate full-reply
  reader for each truncated target result below the reporting message.
  Reading never sends or reruns work; snapshots refresh after chat events and
  reconnect. A durable `context_compacted` event shows a quiet line only
  when shorter context actually takes effect, leaving earlier history
  readable. It joins the activity around it on one vertical line
  ([0398](docs/adr/0398-chat-on-a-phone-and-quiet-activity.md)).
  Update the engine and web client together. Real AI, full app transport
  from pairing through a live job, native apps and real devices are unverified.

- **Secrets in commands and MCP** (owner-directed 2026-12-31; details drafted
  in proposed [0380](docs/adr/0380-saved-secrets-in-commands-and-mcp.md);
  live-MCP-Login approval override accepted in
  [0387](docs/adr/0387-live-mcp-logins-follow-permission.md)):
  public-revision placeholders and fixed transforms are resolved after any
  required approval, only at execution. Commands need an explicit originless
  saved-item `commands` grant and direct argv on an upgraded node; MCP uses
  only a direct engine HTTPS server's exact origin, never node relays, app
  accounts, HTTP or stdio. Fresh unambiguous live 1Password/Dashlane Logins
  run without approval when the connection grants bot access, the exact HTTPS
  origin matches and MCP tools is not Manual. Manual category or any effective
  Ask saved item asks once for the exact template/target; saved-item defaults
  are unchanged. Live connections currently have no ask-each-time setting.
  Known raw, joined and transformed echoes are masked before
  capture/projection/storage. The node receives raw masks
  even for encoded arguments; onward exfiltration and partial/re-encoded echoes
  are outside that protection. [Paired API setup](README.md#secrets-in-commands-and-mcp)
  is available without new UI; command-grant visuals await design.
  No new migration. Real providers, nodes, MCP servers and model behavior
  unverified.

- **One Caddy in every Compose ingress mode** (owner-directed 2027-01-01;
  details drafted in proposed
  [ADR 0406](docs/adr/0406-one-caddy-in-every-ingress-mode.md), superseding
  0372): the service is always `caddy`. The base file keeps plain HTTP on
  loopback by default and the trusted-LAN `CROFFLE_BIND_ADDR` opt-in.
  Choose one additional file: `deploy/compose.https.yaml` for local-CA
  `https://localhost:8443`, or `deploy/compose.public.yaml` for the public
  domain in `CROFFLE_DOMAIN` with automatic certificates on ports 80/443.
  Public mode forces the remaining plain app HTTP to `127.0.0.1:8080`,
  regardless of `CROFFLE_BIND_ADDR`; port 80 is only redirect/ACME.
  Public clients still need `CROFFLE_ALLOW_PUBLIC=1`; proxy headers and
  engine policy are unchanged. Public certificates and the local CA stay
  on separate existing volumes, and public Caddy never mounts the local
  CA key. Compose 2.24.4 or newer is required for `!override`.
  Old `public`/`https` profile commands fail Compose validation; existing
  installations must [remove the legacy profile and add the chosen
  file](README.md#upgrade-an-existing-ingress-installation), keeping the
  same project, environment, images and every unrelated override, then remove orphaned
  legacy containers without deleting volumes. `CROFFLE_BROWSER_IMAGE`
  still selects a prebuilt browser image. Public ACME issuance, IPv6 clients
  and renewal remain unverified.

- **App languages** (proposed, [ADR 0350](docs/adr/0350-app-languages.md)):
  English and Korean, the system's or the one chosen in Settings → General →
  Appearance, changed at once without a reload. Alerts and the Inbox are
  written in the language each device reports; native menus, prompts and the
  server setup follow the system. One-to-one alerts name the chat before the
  bot. Not verified on real devices.

- Sign-ins outlive a browser restart
  ([ADR 0351](docs/adr/0351-sign-ins-outlive-a-browser-restart.md), proposed;
  details drafted): a bot's browser, the default one or a node's, keeps session
  cookies when it closes after 10 minutes or restarts. Its old tabs still don't
  come back. Needs a new browser image and node.

- Right-click menus and shortcuts (proposed, [ADR
  0355](docs/adr/0355-a-menu-on-every-right-click-and-shortcuts-to-change.md)):
  croffle's own menu opens on every right click, the menu key and Shift+F10, by
  what is under the pointer; the apps never show their webview's. This replaces
  the "Quick actions" and right-click notes of 2026-12-20. Settings → Shortcuts
  lists and changes the keyboard shortcuts on this device, among them new ones
  for moving between chats, Inbox, pin, archive, model, screen and stop. In
  control of a live browser a right click goes to its page. Since [0428](docs/adr/0428-chat-list-by-touch-and-a-menu-for-each-place.md)
  (owner-confirmed, 2027-01-01) each place has only its own actions: a message, a
  chat, a folder, a bot, the message field, a link, a picture or file, and code or
  a table. An empty place has no menu. Not verified in the real apps or on phones.

- **Titles first, tables to copy, failures of the last call**
  ([ADR 0356](docs/adr/0356-titles-first-table-copy-and-last-failure.md),
  proposed; owner-directed 2026-12-30, details drafted). One-to-one chats go by
  their title, then the bot or person, in the list, header, search, Inbox,
  Schedules and browser tab. Tables in messages have a copy button that writes
  HTML and tab-separated text. A bundle of tool calls looks failed only if its
  last call failed. Web only. Not tried with the real Slack or on a phone; the
  end-to-end selectors were changed but not run.

- **Replies and message times** (owner-directed 2026-12-30 with approved
  pictures; details drafted in proposed
  [0362](docs/adr/0362-reply-to-a-message.md) and
  [0363](docs/adr/0363-when-messages-were-sent.md)): Reply, also by swiping left,
  replaces "Quote reply". The quote leads to the original and is read from it
  each time; the bot gets it as untrusted data. Messages show when the engine
  stored them. In friends' rooms Reply needs a new version on every server
  ([0403](docs/adr/0403-friend-and-group-chats-in-the-chat-log.md), proposed).
  Needs only a new engine. Not tried with a real AI model or phone.

- A new browser view (proposed, [ADR 0367](docs/adr/0367-a-new-browser-view.md)):
  the bot's live screen is one window with tabs, address and buttons. On a
  desktop the large view stands beside the chat, with a width kept on the
  device, and covers it where there is no room; on a phone every button is at
  the bottom and the tabs are cards. Looking at another tab does not move the
  bot. In control the window is tinted. The page is never resized for a phone,
  since the bot shares it. A tab names the chat that has it and whether the bot
  works there now, and the view shows the open chat's own tab first
  (owner-chosen picture, 2026-12-31; details drafted in proposed
  [0401](docs/adr/0401-browser-view-with-a-tab-per-chat.md)). The window, its
  picture and the chat beside it change size together. Older browser services and nodes show other tabs only
  in control. Not verified on real phones or in the native apps.

- **Shared skills** (owner direction in chat, 2026-12-30: skills for all bots,
  chosen when a skill is made, or promoted and demoted afterwards; the rest
  drafted in proposed [0359](docs/adr/0359-shared-skills.md)): a shared skill
  reaches every bot of the account, later ones too, and stays when its original
  bot is deleted. A bot's own active skill of the same name wins. The app can
  make, edit and turn on skills in the profile. A new one is for its bot alone and
  an edit keeps what a skill has
  ([0408](docs/adr/0408-dangerous-buttons-ask-in-place-and-other-web-fixes.md),
  proposed, owner-directed). Since 2027-01-02 "Used by" on a skill's page and
  "Share" for several choose its bots
  ([0445](docs/adr/0445-share-skills-in-the-app.md), proposed; owner-directed
  with a confirmed draft). Settings → Skill management
  brings together one-bot, chosen-bot and all-bot skills (proposed
  [0384](docs/adr/0384-settings-as-a-wide-screen.md));
  bots do it with `/skill`, which asks only with "Skills" on Manual. On Auto one
  bot can so [put a procedure into all](docs/security.md#shared-skills). Skill
  Learning never changes shared ones. The engine/API now also support
  owner-only, chosen existing bots of the workspace (owner included), or all
  including future bots ([0381](docs/adr/0381-skills-for-chosen-bots.md),
  proposed; owner-directed 2026-12-31, details drafted). Grants govern ID
  reads and changes, prompt indexes, profiles and learning. Legacy app saves
  do not widen chosen audiences; older engines see them as owner-only.
  Skill management is one dense table with filters and bulk
  actions (alternative A chosen by the owner 2026-12-31; details drafted in
  proposed [0402](docs/adr/0402-manage-many-skills.md)). A skill opens on a page
  that is edited in place
  ([0430](docs/adr/0430-settings-pages-drawers-and-asking-back.md), proposed).
  Update the engine and web client together.
  Not verified with real AI models.

- **Background commands in the app** (owner-directed 2026-12-30 with an approved
  picture; Stop and names decided by the owner; details drafted in proposed
  [0366](docs/adr/0366-background-commands-in-the-app.md)): chips above the
  message field show what runs in the chat and open its log with Stop
  ([0436](docs/adr/0436-coding-work-beside-and-below-the-chat.md)), a line says
  how each ended, and the chat list shows a ring and the number. The bot names
  each command in `/job start`; the name and times are in `job_state` events, the
  command and output are not. Stop in the app starts no turn. Migration `0169`.
  Needs only a new engine. Not tried with a real AI model, node or phone.

- **Hidden chats** (owner-directed 2026-12-30; details drafted in proposed
  [0360](docs/adr/0360-hidden-chats.md)): a private chat can go on out of the chat
  list, unread counts and reply alerts, by hand or when a connected app or a bot
  starts it with `hidden`. It is no secret: Settings lists it and search finds it.
  Approvals, questions, failures and reminders still reach the user. The user's own message
  shows it again; schedules don't. Hidden work between two bots has a chat of its
  own. "Hide chats of apps and bots" is off by default. Migration `0162`.

- **Forks, edits and taking messages back** (owner-directed 2026-12-30 with
  approved pictures; details drafted in proposed
  [0364](docs/adr/0364-fork-a-chat.md) and
  [0365](docs/adr/0365-edit-and-take-back-messages.md)): a chat can be copied up
  to a message into a new one, and a message edited or the chat rewound to it,
  with undo until something new is said. Nothing is deleted: `croffle.events` is
  now a view of `croffle.event_records` without what was taken back. Files and
  sent messages stay. The bot goes on in a new CLI session. Migrations `0167`,
  `0168`. Needs only a new engine. Not tried with a real AI model or phone.

- **[Vault and secure forms](README.md#vault-and-secure-forms)** (proposed
  [0237](docs/adr/0237-vault-and-secure-forms.md),
  [0238](docs/adr/0238-vault-lock-and-browser-approvals.md),
  [0240](docs/adr/0240-vault-provider-browsing-and-device-approval.md),
  [0243](docs/adr/0243-onepassword-connection-grants.md),
  [0244](docs/adr/0244-live-onepassword-logins-in-secure-forms.md),
  [0245](docs/adr/0245-live-dashlane-logins.md),
  [0246](docs/adr/0246-vault-over-local-http.md),
  [0247](docs/adr/0247-vault-readers-per-workspace.md),
  [0248](docs/adr/0248-automatic-secure-login.md),
  [0257](docs/adr/0257-onepassword-usernames-and-item-edits.md),
  [0258](docs/adr/0258-direct-secure-fill.md),
  [0259](docs/adr/0259-one-time-login-for-another-site.md),
  [0260](docs/adr/0260-trusted-sites-for-secure-input.md),
  [0265](docs/adr/0265-ask-for-the-account-first.md) and
  [0270](docs/adr/0270-one-approval-per-sign-in-and-cached-login-names.md)):
  Settings → Vault manages items, provider references, grants, a persistent
  lock and Vault key rotation per workspace. Add item starts with Login;
  Item type selects the initial fields. Upgrading removes reusable templates
  but preserves each item's fields. Paired devices approve actions without
  a second factor. Upgrading removes Vault passkey registrations.
  Vault and secure forms allow HTTP from local client addresses only.
  Use it only on trusted networks: the app warns at credential entry
  but sends secrets in clear. Public clients still need HTTPS. This
  doesn't change the exact origin required for website logins.
  Website logins work on HTTP pages as on HTTPS ones, without a separate
  permission or warning (owner decision, 2026-12-31; details drafted in
  proposed [0401](docs/adr/0401-browser-view-with-a-tab-per-chat.md)). Scheme,
  host and port must all match, so a login for one is never used by itself
  on the other. HTTP is [not encrypted](docs/security.md#sign-in-over-http).
  Secure forms need the original workspace's default browser. In private
  direct chat, `/secrets` can fill visible editable fields on the top
  page or in a single sign-in frame (proposed 0284, below),
  including JavaScript sign-in steps, or send a separate
  same-origin POST. Neither requires saving. `filled` doesn't mean
  `submitted`: page scripts can read values immediately, but the bot
  must act separately to continue, except with `login` (proposed 0269,
  below). Neither status returns the entries
  or proves sign-in. Passwords to non-password fields require review
  even on Auto. The same holds in every turn, a scheduled one included (proposed
  [0336](docs/adr/0336-every-turn-has-the-same-abilities.md)).
  After a fill the bot sees the page with only filled passwords masked
  (proposed 0272, below).
  Secure fill or POST attempts and taking control protect that bot's
  entire default browser. Upgrade protects all existing bots' default
  browsers. Every turn of the bot, whatever started it, can use the protected
  profile (proposed 0336, below). Computer use on Auto lets
  the bot act on existing sign-ins without asking; Manual asks for each
  browser action ([0242](docs/adr/0242-browser-action-approvals.md), proposed).
  Lock stops new secure requests and access to protected
  profiles, not sessions at the site.
  Bots can also type a saved field into an app on a node with Computer Use
  (proposed [0266](docs/adr/0266-typing-vault-values-on-a-nodes-desktop.md)).
  Each item needs **Allow desktop typing**, off by default, automatic
  approval and Computer use on Auto. The bot isn't given the value, but
  nothing checks which app receives it and the screen isn't hidden: a bot
  can read what it typed into a visible field. Items linked to 1Password
  follow the connection's current bots. Not tried with a real Cua
  Driver, Mac or Windows computer.
  In non-isolated Compose, every local workspace can independently
  [connect installed 1Password and Dashlane](README.md#external-providers)
  with its own credentials and bot grants. Connections and saved items can
  be on **All**, which includes bots created later (proposed
  [0334](docs/adr/0334-all-bots-for-the-vault.md)); new ones start with no
  access. Only the original workspace
  gets the automatic `bws` reader or any explicit engine readers. An
  explicit list replaces all defaults, even for `op` and `dcli`
  ([0239](docs/adr/0239-one-cli-installer.md), proposed). `bw` requires
  explicit configuration and an authenticated profile. Readers resolve
  references on demand, not by sync. **View items** lists live 1Password
  items or Dashlane logins for one connection. Authorized bots can
  look up names, field labels and kinds with `/secrets` `catalog` in
  private direct chats and in answers to people in Discord or Slack. Both the
  user and the bot's AI can see 1Password
  Login usernames when available. Only paired users can [edit originals
  in 1Password](docs/security.md#editing-1password-items) with a writable
  connection. Each save requires checking the item has no passkey:
  JSON editing can erase one the CLI can't see. An exact allowlist
  permits testing but not browsing or editing.
  In private direct chats, `search` also returns live login names from
  both providers for the exact origin. A secure form without a
  specified item checks independently. With Computer use on Auto and a
  complete lookup, a single eligible match across saved and live items
  can fill or submit without asking. Existing connection grants permit
  this for compatible live logins. Saved items still need automatic
  approval and unambiguous input names matching the field IDs.
  Otherwise the form asks; choosing once doesn't save a login.
  `choose_login:true` without an item forces the picker even on Auto.
  In Discord and Slack there is no form: what would need one is refused.
  If in doubt, the bot proposes an email or username it already knows as
  `account`. The form then opens at once and asks the user about
  that account, even with a sole exact match. Only a matching login the
  user already trusts, or approved at an earlier step of the same sign-in,
  can still be used on Auto without asking. Meanwhile the engine looks in
  the background for that account at the exact site first, then at other
  sites. For these forms it keeps login names, never values, in memory and
  uses one list per connection for up to a day, refreshed while it is used
  (proposed 0270 and
  [0320](docs/adr/0320-one-list-of-1password-names-kept-up-to-date.md)). A lookup
  goes on when a form stops waiting, and 1Password is also listed ahead of any
  form. Nothing is used without asking from kept names. On Auto, one approval
  of a login can
  cover the next steps on the same exact origin in that chat for 10 minutes,
  each of username, password and code at most once. This is not a trusted
  site, nothing is saved, and the bot isn't told. The
  1Password reader gets details only for logins that may match the search
  text. Not tried with a real 1Password account.
  Only a paired user can ask a pending form without a specified item
  for other logins and confirm one fill or POST to the actual
  origin. This includes authorized live logins with no matching website
  and compatible saved items for another origin. They can also opt
  in to **trust this site for this login**, off by default and limited
  to that bot, exact origin and login revision. On Auto, later ordinary
  private requests can then use it without asking, including for passwords
  and codes, if it is the only eligible choice. Settings → Vault →
  **Trusted sites** lists and revokes this trust. Search, explicit item
  requests and schedules still require exact matches.
  Use a dedicated, limited Dashlane account:
  [service device keys](docs/security.md#browsing-dashlane) contain its
  master password. `dcli` is no longer available as a custom reader kind.
  Review existing 1Password links: those with
  an exact origin inherit automatic grants for the connection's
  current bots, even if previously set to Ask or fewer bots. See
  [limits](docs/security.md#vault-and-secure-forms); live providers and
  site sign-ins are unverified.

- **Dokploy** (proposed [0230](docs/adr/0230-direct-traefik-ingress-on-dokploy.md)):
  the [Raw Compose file](deploy/dokploy/compose.yaml) routes through
  Dokploy's Traefik without Caddy. It requires a compatible engine image
  and sets `CROFFLE_TRAEFIK_HOST` from `CROFFLE_DOMAIN`. Only trusted
  workloads may reach the engine; public clients are off by default.
  The template includes the original workspace's default [browser
  service](docs/adr/0079-browser-for-bots-on-a-node.md) (proposed 0079),
  not a node. The browser loads its seccomp filter from the image, not
  a host file. [Upgrade the Raw file and browser image together](README.md#quick-start).
  Chromium's sandbox requires unprivileged user namespaces. The
  [desktop shown to sites](README.md#browser-for-bots) is `linux` by
  default, before proposed 0299 `windows`. The browser image the template pins includes proposed 0261,
  0262 (next entry) and 0269, but predates 0272 and 0284; older images
  lack them all. Only
  the engine shares its [control socket](docs/security.md#browsers-for-bots).
  Protect the bots' saved sign-ins and restrict the browser network's
  LAN access with a host firewall.

- **Better browsing for bots** (the owner asked in chat to improve it,
  2026-12-28; details drafted in proposed
  [0261](docs/adr/0261-browser-answers-that-show-the-page.md) and
  [0262](docs/adr/0262-one-desktop-identity-for-the-browser.md)): with
  Computer use on Auto, each `/browser` action that worked answers with the
  page's elements or what changed. New are `hover`, `check`, `uncheck`,
  `select`, `type`, `wait`, `click_at` (a pixel of a screenshot) and
  `steps`, 2 to 10 actions in one call. `snapshot` and `read` give long
  pages in parts of up to 20 KiB. Manual stays at one approved action or
  look at a time. Scripts in the page and uploads stay out. More page text reaches the
  AI provider, and a run that stops can't be undone.
  `CROFFLE_BROWSER_PLATFORM` (`linux`, `windows` or `macos`)
  sets user agent, `navigator.platform` and client hints together. Chromium
  still runs on Linux and sites can tell that it is automated. `linux` is
  the default everywhere since proposed
  [0299](docs/adr/0299-the-default-browser-says-linux-everywhere.md): with
  `windows` Cloudflare's check refused even a person in control. Update
  engine and browser service image together, and nodes that offer a browser;
  with an older service or node, bots must look after each action as before.
  The service was tried in a real Chromium, the engine only against mocks;
  not tried with a real AI model or a node's browser.

- **Browser scripts** (owner direction in chat, 2026-12-29: several browser
  steps in one script for every bot, like OpenMausBot, a methodology reference
  only; details drafted in proposed
  [0325](docs/adr/0325-browser-scripts-in-one-call.md)): with Computer use on
  Auto a bot can send one short JavaScript program as `/browser`
  `{"type":"script"}`. It can decide, repeat and go on across pages. It runs in a
  confined process beside the engine, never in the page, and reaches only
  `page`, `sleep` and `console.log`. Each call of `page` passes the checks of a
  single action; a person taking control, a lock or Manual ends it, as do 65
  seconds and 100 calls. Manual refuses it. Needs only a new engine. Not tried
  with a real AI model or a node's browser.

- **Zoom in the live browser view** (owner direction in chat, 2026-12-29: ⌘
  with `+` and `-` must change the resolution; details drafted in proposed
  [0296](docs/adr/0296-zoom-in-the-live-browser-view.md)): while a user
  controls a bot's browser, ⌘ or Ctrl with `+`, `-` or `0` changes the page's
  resolution between 50 and 200 %. Only a person can do it, and the bot's next
  look sets it back to 100 %. Needs a new engine and browser service image,
  which the Dokploy template doesn't pin yet, and nodes that offer a browser
  need the update too.

- **Real-time live browser view** (owner direction in chat, 2026-12-29: make the
  slow view real time; details drafted in proposed
  [0305](docs/adr/0305-real-time-live-browser-view.md)): pictures of a bot's
  browser are pushed as the page changes, up to about 30 per second, also while
  a page loads or an action runs, and input no longer waits for them. Device,
  grant and Vault are still checked before each picture. The full speed needs a
  new browser service image, which the Dokploy template doesn't pin yet, or an
  updated node; older ones give about 10 per second and none during an action.
  Tried with the real service and a small client on one computer, not through a
  node, a proxy or on a phone.

- **Unused live browser views end** (owner direction in chat, 2026-12-29: a
  browser without activity for some minutes should become inactive by itself;
  details drafted in proposed
  [0310](docs/adr/0310-end-unused-live-browser-views.md)): after 10 minutes
  without an action of the bot or a person, the engine ends the view on every
  device and gives control back, also to a bot that waits for it. The small
  view closes until the bot's next action; the large one offers "Reconnect".
  Chrome then closes after agent-browser's own 10 minutes. Needs only a new
  engine. Not tried with a real agent-browser.

- **Live browser view comes back with its chat** (owner direction in chat,
  2026-12-29: open again after a look at another chat, but closed after a
  closing signal; details drafted in proposed
  [0324](docs/adr/0324-the-live-browser-view-comes-back-with-its-chat.md)): the
  page remembers per chat which browser was live, its size, pin, width and
  place, and connects again view-only. It stays closed once the user closed it,
  the bot's 30 seconds or the 10 minutes without use are over, or the browser
  is no longer offered. App only; computer screens are not remembered.

- **Previews show the last message** (owner direction in chat, 2026-12-29;
  details drafted in proposed
  [0309](docs/adr/0309-previews-show-the-last-message.md)): the chat list,
  push, live notices and Inbox show the start of the last message with words
  of a reply that steps or a steering message split, not the start of the
  whole reply. A step after the last words changes nothing, and words win over
  images. No migration. Not tried with real push services or phones.

- **Content blocks on Slack and Discord** (owner direction in chat, 2026-12-29:
  provide the use of content blocks; details drafted in proposed
  [0311](docs/adr/0311-content-blocks-on-slack-and-discord.md)): `rich` takes
  Block Kit on Slack, with a required `text` for notifications, and components
  or embeds on Discord. Only links can be clicked; other buttons, menus, inputs
  and mass mentions are refused, and a format the platform refuses is `invalid`.
  The `slack` and `discord` guides have an example to copy. Discord messages
  made of components are read as their text. Checked against mock servers only,
  not real Slack or Discord.

- **Copy button on code blocks** (owner direction in chat, 2026-12-29): every
  code block of a message has a "Copy code" button in the top right corner of
  its box. It copies the code exactly, without fences, also over plain HTTP.
  While a reply is still being written, it appears once the block is complete.
  Not checked on a real phone.

- **One-call sign-in** (the owner asked in chat to hide the automation flag
  and for sign-in behavior like OpenMausBot, 2026-12-29; details drafted in
  proposed [0269](docs/adr/0269-one-call-sign-in-and-no-automation-flag.md)):
  `/secrets {"op":"login"}` finds the sign-in fields of the page open in the
  default browser, fills and submits them and goes on with the next step on
  the same origin. Each step is still a request of its own, but one approval
  can cover the next ones for 10 minutes (proposed
  [0270](docs/adr/0270-one-approval-per-sign-in-and-cached-login-names.md)).
  Every turn, in Discord or Slack, for a webhook or a friend only where no form is
  needed (0279, 0336), with Computer use on Auto only; for
  unusual forms the bot uses `request` as before. The answer says what to do
  next and never proves a sign-in. Browser answers point out a Google
  refusal, a passkey step and a CAPTCHA, and an `/ask` card can open the browser
  for the user.
  `navigator.webdriver` is `false`; nothing else is disguised, and sites can
  still tell. **Google sign-in isn't shown to work**: use
  [Integrations](README.md#integrations-composio) for Gmail, Calendar and
  Drive. Update engine, browser service image and web client
  together; the image pinned in the Dokploy template includes this. Engine and
  service were tested together with a stored login on a local test site. Not
  tested that way: one-time codes, the approval card, live 1Password and
  Dashlane logins, real sites, Google included, a real AI model and arm64.

- **Emails and names entered by the bot** (owner direction in chat,
  2026-12-29: the AI may type values that are not passwords, such as an
  email, even when Vault manages them; details drafted in proposed
  [0292](docs/adr/0292-the-bot-enters-emails-and-names-itself.md)): the bot
  fills an email, name, address or URL with `/browser`, without a form or
  card, and uses `/secrets` for the password. With Computer use on Auto
  `/secrets` `read` gives it the email, text and URL fields of a saved item
  it may use automatically on that exact site, never other kinds, live logins
  or items set to ask. These values reach the AI provider and can end up in
  the chat history. Items granted before the upgrade are readable too. Not
  tried with a real AI model, site or 1Password account.

- **Masked secrets and one-time codes in chat** (owner direction in chat,
  2026-12-29: treat a page after a secure fill as OpenMausBot does,
  methodology reference only, let one-time codes typed in chat work, and
  don't hide so much from the AI; details drafted in proposed
  [0272](docs/adr/0272-masked-secrets-and-one-time-codes-in-chat.md)): after
  a direct fill the bot sees the page, including `read`, screenshots and
  waiting for a text. The browser service shows only what it filled into
  password fields as `••••••` in the text the bot gets, until it restarts.
  Codes, usernames and secrets filled into plain text fields stay readable.
  The engine no longer withholds credential-shaped text from what a browser
  answers, so an API key on a page the bot reads reaches the AI provider.
  Screenshots aren't masked. The bot picks the way to verify itself. In a
  private direct chat it may ask for a one-time code, also with `/ask`, and
  type it into the site it is for. The code stays in the chat history.
  Passwords, API keys, tokens, recovery codes, card security codes and
  pairing codes stay out of chat and cards. Seeing filled pages needs a new
  browser service image, which the Dokploy template doesn't pin yet, the rest
  a new engine, in either order. Not
  tried with a real site, Google included, or a real AI model. See the
  [limits](docs/security.md#after-a-direct-fill).

- **Secure fill in sign-in frames** (the owner reported in chat on 2026-12-29
  that a sign-in at Apple ends with `no_fields` and asked to fix it; details
  drafted in proposed [0284](docs/adr/0284-secure-fill-in-sign-in-frames.md)):
  if the page itself has no sign-in fields and exactly one visible frame
  does, `login` and `request` fill that frame. Lookup, trust and the card go by
  the frame's origin, not the page's. A login saved for another host, such as
  `apple.com` against `idmsa.apple.com`, still needs the user to pick it once
  or to trust it. Not filled are two sign-in frames on one page, HTTP frames on
  an HTTPS page or the reverse, and closed shadow roots. The separate POST
  still refuses pages with frames. Needs a new engine and browser service
  image, which the Dokploy template doesn't pin yet. Real Apple pages are not
  tested.

- **Public web research** (proposed [0199](docs/adr/0199-provider-web-search.md)):
  in direct and group chats a paired user starts with their own bots, and in
  answers to people in Discord or Slack (proposed 0279),
  each bot with Computer use on Auto at launch can search and read
  sources through its AI provider. Chat shows reported steps with a
  checked query and source sites where available. Manual disables those
  tools rather than asking after the fact. The [bot's browser](README.md#browser-for-bots)
  still handles interactive and signed-in work. Live provider behavior
  is unverified. See [operations](docs/ai-engines.md#provider-web-search).

- **Node home folder** (proposed
  [0233](docs/adr/0233-node-home-and-bot-import.md)): both the desktop
  node and `croffle run` use the home of the user running the node.
  [Review access before upgrading](README.md#self-hosted-nodes): Files
  can now reach personal documents outside a former working folder.
  Choosing a node by name in **Import a bot** checks ordinary exports,
  including `OpenManus`, and three hidden home folders: `.hermes`,
  `.openclaw` and `.openmanus`. It also lists each OpenMausBot bot from
  `.openmausbot` and `.openmausbot-server/data` by name (proposed
  [0281](docs/adr/0281-import-from-openmausbot.md)).
  Only [recognized import files](docs/security.md#bot-import)
  get this exception, not ordinary reads or writes. Update the engine
  and restart the updated node.

- **Node and channel CLI** (proposed
  [0189](docs/adr/0189-one-cli-for-node-and-channel.md)): `croffle-node`
  is the Cargo package, `croffle` the standalone executable. Use
  [`croffle channel`](docs/ai-engines.md#channel-tools) only during
  an authorized turn. The engine gives the AI a channel-only `croffle`.
  The operator still uses `croffle-engine`. Its node commands changed with
  0264 (next entry).

- **Direct node commands and background service** (owner direction,
  2026-12-28; details drafted in proposed
  [0264](docs/adr/0264-direct-node-commands-and-background-service.md)):
  `croffle pair` and `croffle run` replace the `croffle node` commands,
  without an alias. Pairing also installs and starts a
  [service for the current user](README.md#background-service), never as
  root or administrator: a systemd user unit, a LaunchAgent or a scheduled
  task. It comes back at sign-in, on Linux usually at boot too, with the
  settings saved at pairing. `--no-daemon` or `CROFFLE_NODE_STATE` installs
  none; `croffle daemon install|restart|status|uninstall` manages it. Nodes
  already paired keep their pairing. Approval in the app is still required.
  The desktop app's node is separate. Not verified on real macOS or Windows.

- **Local accounts** (proposed [0163](docs/adr/0163-local-accounts-and-friends.md),
  [0180](docs/adr/0180-member-invitations-in-settings.md) and
  [0183](docs/adr/0183-first-owner-setup.md)): one engine, up to 16 people.
  The operator issues the first owner's setup link with `croffle-engine
  pair device`. Only the owner and admins can invite members from Settings →
  Administration → Members. Both links default to one use for five minutes:
  choose a username and display name to finish signup and pair the first
  device. Extra devices pair without a profile step.
  Anyone signed in, including members, can choose **Settings → Connections →
  Devices → Pair another device** or search Settings for **Pair another
  device**. The same action is available under **Friends → Edit profile**.
  It shows a private [QR code and link](README.md#local-accounts) for the
  same account, by default good once for five minutes. Scanning is optional
  and local; check the address and confirm on the new device. This is
  not the public friend code. Camera use on real devices is unverified
  (proposed [0214](docs/adr/0214-device-pairing-qr.md)).
  The owner can also change roles and transfer ownership. The original
  workspace stays with its first user. Each further user has private rows
  in the shared PostgreSQL database, isolated by forced RLS
  ([0373](docs/adr/0373-workspace-row-security.md), proposed), not a new
  database. Unless stated otherwise, shared history, settings, USER,
  approvals, device management, bots and computers below are shared
  **only by the devices of one account**. See [upgrade and operation](README.md#local-accounts).
- **Delete bot** (proposed [0253](docs/adr/0253-delete-a-bot.md)).
  A paired device can retire a bot from General settings once work and
  assigned channels are clear. All private chats containing it, even
  archived groups, leave use permanently. Other bots and USER stay.
  Affected rooms with friends close without erasing shared history.
  [Deletion](docs/security.md#deleting-a-bot) retains records.
- **Bots are optional** (proposed [0186](docs/adr/0186-explicit-bot-creation.md)).
  New owner and member workspaces start with no bots or private chats.
  Pairing, `BotsList`, `ChatTreeGet` and connecting to `/rpc`
  never create one. Friends can message each other without a bot.
  `BotCreate` creates a bot from scratch. **New bot** opens a
  workspace page, not a dialog (proposed [0256](docs/adr/0256-new-bot-page.md)).
  A separate step on the same page offers
  [import from OpenClaw, Hermes Agent, OpenManus or OpenMausBot](docs/documents.md#import-a-bot)
  using local files or a connected node with Files access. A node preview
  sends matching content through the engine before review; history is off
  by default there. With history on, named nodes and detected desktop
  **Local** bots can preview [recent Hermes chats](docs/documents.md#hermes-history)
  from `state.db` up to 8 GiB. A stable nonempty write-ahead log up to
  512 MiB, a nonempty invalidated rollback journal or a database over
  64 MiB triggers a compact preview. Otherwise
  the database transfers whole. Manual selection requires a checkpointed
  standalone copy up to 64 MiB (proposed
  [0249](docs/adr/0249-large-hermes-history.md) and
  [0250](docs/adr/0250-hermes-write-ahead-log.md)).
  `POST /api/bots/import` creates a new bot with the
  selected personality, memory, skills, notes and one archived
  private chat per selected transcript. SOUL (including identity),
  MEMORY and each imported skill body hold up to 64 KiB each. You can
  edit SOUL and MEMORY in the profile at that size. The selected skills
  start enabled, whatever the bot's "Skills" approval says (owner
  direction, 2026-12-29; details in the proposed
  [0275](docs/adr/0275-learned-and-imported-skills-on-by-default.md)). Those
  over 8 KiB start disabled and need shortening first (proposed
  [0255](docs/adr/0255-long-bot-imports.md)). A Hermes `state.db` alone
  imports chats, [not profile documents](docs/documents.md#missing-hermes-profile).
  Each imported chat keeps the order, roles, text, inline PNG or JPEG
  pictures and known times of supported messages without starting a
  turn or learning from them. Both creation routes return the fresh,
  unarchived primary chat's `session_id`. Migration `0122` archives
  earlier imports once, even chats continued since import. Choose
  **Restore** in Settings → Archived chats to continue one
  with the same bounded context. Restores persist across restarts
  (proposed [0251](docs/adr/0251-archive-imported-chats.md)).
  Without restoring anything, the bot can
  [recall](docs/documents.md#recall-notes-and-other-chats) matching text
  from imported chats, earlier imports included (proposed
  [0254](docs/adr/0254-recall-imported-chats.md) and
  [0263](docs/adr/0263-recall-notes-and-other-chats.md)).
- **Friends across engines** (proposed
  [0210](docs/adr/0210-friends-across-engines.md)): add a friend by exact
  `mina@chat.example.com`, with no leading `@`. Share an address, link or
  QR code, not a pairing or invitation secret. Sending a request doesn't
  accept it. The same Friends and New chat work across engines. The
  creator's engine orders posts. Participating engines keep copies, check
  local access and run their own bots. Delivery can lag. There is no
  global directory or new local account. Federation is off by default.
  The owner or an admin sets the public domain and domain policy
  in Settings → Administration → Federation. Changing the domain ends
  friendships and shared chats with other servers after a confirmation
  (proposed [0301](docs/adr/0301-change-the-federation-domain.md)).
  Both engines need
  [HTTPS ingress](README.md#hosting-a-shared-room). See
  [operator trust](docs/security.md#federation).
- **Friends and Chats** (proposed [0159](docs/adr/0159-independent-accounts.md),
  [0163](docs/adr/0163-local-accounts-and-friends.md) and
  [0167](docs/adr/0167-friends-and-asking-a-shared-bot.md)): Friends is for
  profiles, requests, blocking and sharing bots. Add friend
  takes `mina` or `@mina` locally or a full address. Joining the engine
  doesn't make anyone friends.
  In New chat, choose friends and bots in any order. Across all engines,
  two to 16 mutual friends (including you) can chat with zero to eight
  bots total; more than eight need a new version on every server. Several or all can belong to one person
  ([0190](docs/adr/0190-several-people-and-bots-in-one-chat.md), proposed).
  New chat starts a separate conversation even with the same recipients.
  "Open existing chat" separately offers an exact match for the selected
  people and bots. With your own bots, it picks the visible chat with
  the same lead and latest activity. With friends, it picks the most
  recently created active matching chat with friends
  ([0203](docs/adr/0203-new-chat-starts-fresh.md), proposed).
  A private draft adds no bots automatically. No private history, draft,
  attachments or model choice go into the room. "Start new chat" opens
  it in one step. People can ask your selected bots in that room only.
  A friend's bot must already be shared with every other person. No new
  access in Friends, private Ask or other rooms. Existing grants stay unchanged
  ([0208](docs/adr/0208-bots-for-this-chat-only.md), proposed).
  In Friends, "Share bots" uses the same bottom sheet on phones and
  compact dialog on desktop as the New chat picker. Search bots, check
  one to eight and review the count and warnings about AI use and
  private memory. Only confirming "Share" grants the named friend access,
  without opening a chat
  ([0195](docs/adr/0195-share-bots-in-friends.md), proposed).
  Stop sharing one bot with one friend at a time. Set any limits in
  your own bot harness. Previous private instructions for friends and
  rooms remain stored but unused
  ([0226](docs/adr/0226-sharing-without-private-instructions.md), proposed).
  New and existing shares include questions through a
  friend's own bot. Room-only access includes the same choice within
  that room ([0223](docs/adr/0223-asking-through-your-bot.md), proposed).
  In rooms with other people everyone sees every post. You can edit your own,
  delete them and what your bots answered for everyone, and react to any.
  Select the title
  to see members and bot owners or add people and bots on the
  **Chat details** page. Any member of an active
  shared room can [add people and bots](README.md#add-people-or-bots-to-a-chat)
  without unanimous approval. New members see all earlier posts. The same
  friendship checks apply. Select people and bots, then choose **Add**
  once. The history notice appears with the selection.
  You can include your own bots for this room only. New recipients for
  other people's bots need prior sharing in Friends
  ([0198](docs/adr/0198-add-people-and-bots-to-a-chat.md), proposed).
  **Leave chat** in Chat details needs no confirmation and returns to
  Chats on success. It ends a two-person chat for both; in larger groups
  only you and your bots leave. You keep earlier history.
  Closed shared chats disappear from Chats. Settings → Archived
  chats offers **View history** for up to 32 closed shared chats, chosen
  by creation date rather than closure date. They can't be restored
  ([0221](docs/adr/0221-closed-shared-chats.md), proposed).
  Ordinary posts ask no bots. Matching `@` mentions anywhere ask bots for just
  that message (proposed 0377), keeping the full prose. Tap a bot's reply avatar
  to prefix its mention and continue writing without sending. In chats with
  friends, mention several bots or use `@all` for every bot, including your own.
  One question can have several public answers and separate follow-ups.
  Press a single eligible mention to choose to ask through your own
  bot. Review the private brief and audience, not the generated question
  ([0209](docs/adr/0209-mention-bots-in-shared-chats.md), proposed).
  Leaving a group keeps your history and takes your bots out. With two
  people, leaving closes the chat. The old 256-post limit applies only
  to [legacy invitation rooms](README.md#legacy-invitation-rooms).
  Those keep their history, fixed audience, at most one bot per person
  and one other person's bot per question. There `@all` is literal text.
  Nobody can create or join one any more, and the operator can
  [delete them all](README.md#delete-legacy-invitation-rooms). Earlier
  choices stay fixed. No friendship follows from membership.
  Private chats with one's own bots are distinct from both kinds of room.
  **Ask** as **Myself** in Friends opens a separate one-to-one chat
  with a friend's already shared bot
  ([0193](docs/adr/0193-ask-a-friends-bot-one-to-one.md), proposed).
  Every message asks that bot. **Ask multiple bots** opens a separate
  conversation for two to eight bots already shared by that same friend
  ([0196](docs/adr/0196-ask-several-of-a-friends-bots.md), proposed).
  Plain text asks all selected bots. Mentions anywhere choose a subset;
  `@all` asks all. Each bot has its own reply and confirmation. Its
  conversation context includes only questions addressed to that bot
  and their replies, not the other bots' exchanges.
  In either case the owner gets no conversation, history
  or activity in the app. Only a confirmed follow-up shares the question
  and requester's identity for review. The server stores the chat and
  the owner's AI processes it. Both operators can read it across engines.
  Asking as a bot still uses a shared room.
  The requester can choose **Add bots** to add more bots shared by that
  same friend in place.
  New bots don't get earlier exchanges with other bots. Inviting people
  or bringing in a different owner's bots uses "Start new chat" for a
  separate room. No private Ask history goes with it.
  In a private chat with one bot, a person can ask it to question a bot that a
  friend shared with them.
  It needs approval of the exact question and its chat even on Auto. The
  question goes into a private chat with that bot, new or continued, or into
  a shared chat if asked to. The answer comes back to the chat that asked
  as an automatic turn, which may not write memory. A shared bot reasons from
  private context. It replies normally to greetings, jokes, teasing and questions
  about itself. It has no model-selected `decline` form: when it cannot or
  should not help, it replies briefly in its own words, without revealing or
  hinting at private facts. Attempts to extract private information or bypass
  protections get no offer. Offers are only for answers needing private
  information or the owner's decision, not merely unknown public facts
  (owner-directed 2027-01-02; proposed
  [0438](docs/adr/0438-room-refusals-in-the-bots-own-words.md)).
  The bot calls `/ask_owner` when the requester wants the owner consulted,
  instead of selecting an `offer` answer. It writes the public confirmation
  question itself (proposed [0437](docs/adr/0437-ask-the-owner-by-tool.md)).
  Engine failure responses, internal-format blocking and the owner's own
  **Decline** action stay unchanged.
  Separately, only the requester's yes, on a card of the engine,
  sends a follow-up to its owner, who can approve the exact reply
  once, decline or answer in person.
  Trust the operator and host. A model can disclose too much; see the
  [security limits](docs/security.md#local-accounts). Public deployment
  and behavior with real AI providers are unverified.

- **Friend and group chats in the chat log** (owner-directed 2026-12-31; details
  drafted in proposed
  [0403](docs/adr/0403-friend-and-group-chats-in-the-chat-log.md)): these chats
  use the same list, screen, search, folders, pins, hiding and archive as chats
  with bots. They show how many have not read a post and who is typing.
  The engine sends live bot text and work only to the bot owner's devices
  in shared rooms (proposed [0416](docs/adr/0416-owner-only-room-progress.md)).
  They show there as in a one-to-one chat; friends see the finished answer.
  An answer quotes its question on one line, and not at all right below it
  (proposed [0443](docs/adr/0443-room-answers-look-like-one-to-one.md)).
  People can name the chat, reply, send images and files,
  edit, delete and react. Every new post alerts unless the chat is muted; in a
  private chat with a friend's bot, its answers follow the choice for replies.
  Up to 16 people can take part, eight with an older server. Whoever left
  can be invited again. Servers push posts over a live link and tell each other
  what they support; with an older server in the chat the app names whose it is.
  A bot can resume its provider session only within the same room
  (proposed [0417](docs/adr/0417-room-provider-sessions.md)). These chats
  do not feed learning or cross-chat recall. A turn that a friend or a room
  started changes nothing in bot memory.
  The earlier documents stay the truth. The engine copies them into the log and
  reads that only while all copies agree;
  [`rooms-in-log off`](README.md#pairing-and-operator-commands) goes back. Rooms
  by invitation code can no longer be made or joined. The command that deletes
  them has never run on real data.
  Two linked engines on one computer were tried with fake AIs, and the format of
  replies shown as they are written with both real CLIs. Not verified: a real
  older server, public proxies, phones and push. Update the engine and web client
  together.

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
    plain HTTP on loopback by default or a chosen LAN address; the optional
    internal-CA HTTPS profile is replaced by an override in
    [0406](docs/adr/0406-one-caddy-in-every-ingress-mode.md));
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
    workspace, readable by its active devices over a WebSocket with
    resumable cursors;
  - chat through an AI adapter (`echo` by default; Codex or Claude Code
    CLIs when configured, with credentials sealed in PostgreSQL), replaced
    in M6;
  - `/run`, `/write`, and `/read` actions classified by risk, with
    approval of risky ones by any active device. In M2 no node existed,
    so each action ended with a "node unavailable" result.
- M3, self-hosted nodes, with defaults in the proposed
  [0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md):
  - `croffle pair` (pairing link on stdin) and `croffle run`, a
    foreground program, since the proposed
    [0264](docs/adr/0264-direct-node-commands-and-background-service.md)
    normally run by a background service; it connects outbound to
    `/node` with an independent Apache-2.0 implementation of the node
    wire format and opens no listening port;
  - pending nodes approved per node with scopes `shell`, `files`, and
    `screen` (and `browser` since the proposed
    [0079](docs/adr/0079-browser-for-bots-on-a-node.md)), through
    `POST /api/nodes/{id}/scopes` from any active device
    or `croffle-engine grant`; the node limits itself further with
    `CROFFLE_NODE_SCOPES` (default `shell,files`, on macOS also `screen`
    since the proposed
    [0051](docs/adr/0051-built-in-screen-on-macos-nodes.md), and
    everywhere also `mcp` since the proposed
    [0102](docs/adr/0102-stdio-commands-entered-in-the-app.md); a value set
    there always wins);
  - `/run`, `/read`, `/write`, and `/computer` actions (optionally
    `@<node-id>`) sent as MCP `tools/call` tasks; shell commands in the
    node user's home folder (not a sandbox), file access confined to
    permitted paths there, and six input actions (since the proposed
    [0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md)
    also screen observations for the agent) through an operator-installed Cua
    Driver (off by default; every one needs approval; on macOS since the
    proposed
    [0069](docs/adr/0069-cua-driver-bundled-with-the-macos-node.md) also
    the bundled, signed Cua Driver app with `--computer-use`, since
    the proposed
    [0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md)
    from a ready-to-run Mac bundle);
  - a live screen relay `GET /api/nodes/{id}/screen` from a VNC server on
    the node's loopback, without an exposed VNC port. Unless
    `CROFFLE_VNC_PORT` is set, macOS (0051) and Windows
    ([0212](docs/adr/0212-windows-desktop-and-screen.md), proposed)
    nodes can serve the stream themselves, on Windows after local consent;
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
    OS credential store, on macOS instead in a private file (proposed
    [0150](docs/adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md));
    the app stores no chat history, though the system
    can keep [notification previews](docs/security.md#notifications);
  - `native/`: a Tauri v2 shell for one engine origin at a time, chosen in
    the app on iOS, macOS, and Windows (Server choice, below, with its own commands)
    and configured elsewhere, with
    device key commands, one command that opens Composio's key pages and
    sign-in links in the system's browser
    ([0095](docs/adr/0095-composio-pages-from-the-app-window.md),
    proposed), one for ChatGPT and Claude sign-in pages
    ([0232](docs/adr/0232-ai-sign-in-from-the-app-window.md), proposed),
    and two for signing in to MCP servers
    ([0134](docs/adr/0134-mcp-sign-in-from-the-app-window.md), proposed),
    links out of the app handed to the system: web pages to the default
    browser, on iOS to a Safari view over the app, and other apps' schemes
    only after a question
    ([0293](docs/adr/0293-links-that-open-from-the-app.md), proposed,
    owner-directed; not tried on a real device),
    plus dragging and
    zooming the window on macOS, where the page fills the window under the
    system's window buttons (directed by the owner on 2026-12-22), and on
    computers one that makes the page a step larger or smaller
    ([0392](docs/adr/0392-zoom-the-desktop-app.md), proposed).
    For notifications the shell offers `macos_notifications` and
    `macos_notify` on Mac, `ios_notifications` on iPhone,
    `android_notifications` on Android, and `notification_key`,
    `notification_open` and `set_unread_count` on all three (below).
    Windows has `windows_notifications`, `windows_notify`,
    `notification_open` and `set_unread_count` for local alerts only.
    iOS also has two commands, `ios_theme` and `ios_haptic`, that match the area
    around the page and the keyboard to the page's theme and play one of
    four haptics; on iOS the shell also removes the
    bar above the keyboard, which a tap on an empty area or a swipe up or
    down closes instead, at once also where it scrolls (owner direction,
    2026-12-29; not tried on an iPhone), and keeps the page as a whole from
    bouncing or scrolling. In addition to bottom tab taps, haptics mark a message
    the user sends, a row picked up
    with a long press, a menu opened by touch (the chat list's menu button
    also opens on a long press, and since 0428 so does a row, which a finger that
    moves on picks up), and the first
    pairing (approved by the owner on 2026-12-22; the missing bar, closing
    the keyboard, and its theme seen in the iOS 26.5 simulator; on a real
    iPhone the owner felt no haptic when picking up a row, which since has
    a firmer one of its own, not yet felt on an iPhone); a swipe from
    the left edge goes back from a chat or a new chat to the chat list, or
    from a page of Settings to its list. The tab roots themselves, including
    the Settings list, have no in-app back swipe (proposed
    [0378](docs/adr/0378-scroll-and-navigation-without-surprises.md), amending
    the earlier return out of Settings; not checked on a real iPhone); the
    macOS and iOS bundles allow plain HTTP on the local network; Android
    uses a fixed HTTPS engine and protects the per-origin device key with
    Android Keystore, with no plaintext or web storage fallback;
  - [native app updates](README.md#native-app-updates) (proposed
    [0174](docs/adr/0174-native-app-updates.md)): iPhone and Android can
    offer a store update below the engine release's minimum for that
    platform (both `0.0.0` for now). Direct Mac builds can opt into
    signed updates from the menu bar using GitHub Releases or a custom
    HTTPS feed. Windows adds a startup check on configured x64 NSIS
    installs and a tray check; installation needs local confirmation.
    Store flows, signed upgrades and GitHub delivery are unverified;
  - the app reads its key store before it redeems a pairing link, so a
    refused store leaves the link unused; if saving
    the new key fails, it revokes the new device, and if that revoke
    fails (for example without network) the device stays active until
    it is revoked from another device or the CLI;
  - a browser end-to-end demo and the offline image tests in the quality
    runner.
- M5, optional services, with defaults in the proposed
  [0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md):
  - Slack (Socket Mode), Discord (Gateway), and Telegram (long polling)
    channels, each off unless its tokens and one linked room are set in
    the environment. Intake waits for a bot in the original workspace,
    preferring an existing default bot and otherwise using the oldest
    bot there ([0186](docs/adr/0186-explicit-bot-creation.md), proposed).
    Messages are stored in its primary chat as untrusted `channel`
    events attributed to a sponsoring device and never reach the AI or
    trigger anything (shown in the app until the proposed
    [0087](docs/adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md));
    `/say` and `/react` from the
    app reply to the linked room, with approval only for risky text and
    the room bound to the approval (since M6 only the AI agent sends
    these; see below);
  - until the proposed
    [0107](docs/adr/0107-phone-notifications-without-an-account.md) removed
    it, an OLLO login with a push for each approval request;
  - telemetry and crash reporting: one choice per workspace, preselected on
    and asked on first paired use, changeable in settings; nothing is sent
    before the answer, after an opt-out, or without `CROFFLE_REPORT_URL`
    (unset by default, like every other M5 endpoint and token), and a
    report holds only the engine version and `app_open` or `app_crash`.
- M6, the AI rework, with defaults in the proposed
  [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  after the owner rejected the M2 AI design on 2026-12-20:
  - Codex and Claude Code run in the engine container, not from its
    image layers. Under [0227](docs/adr/0227-first-run-ai-clis.md)
    (proposed), production and development Compose fetch and verify
    pinned releases on first startup by default and reuse a dedicated
    volume mounted read-only by the engine. A failed download leaves
    that CLI unavailable without preventing engine startup;
  - `engine` and the one-shot `cli` service use one image, not one
    container ([0228](docs/adr/0228-one-engine-image.md), extended by
    [0239](docs/adr/0239-one-cli-installer.md), both proposed).
    Only `cli` writes the CLI volume; it gets no engine credentials
    or account profiles. Production uses `CROFFLE_ENGINE_IMAGE` (default
    `croffle-engine:local`) for both. The VM bundles that local image
    once and disables all CLI downloads for offline Compose startup.
    Development shares its own
    `croffle-engine:dev` image between the two services;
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
    concurrently across bots; a reply that runs away with tool calls is
    ended (user direction, 2026-12-24), but quick calls wait and failures in
    a row only tell the model (owner decision, 2026-12-31; numbers drafted in
    the proposed
    [0397](docs/adr/0397-tool-calls-wait-instead-of-being-refused.md));
    the CLI's own web searches and reads have already run when reported, so
    they count only toward the total of 1000 calls (0397; owner-approved,
    2026-12-29; proposed
    [0283](docs/adr/0283-native-web-operations-outside-the-burst-limit.md));
    closed tool lists show the count and status without rendering the rows,
    and the app groups consecutive live tool updates for display;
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
    typed in the app are plain chat for the AI; during a turn the agent can
    post, react, and read stored channel messages through managed `/discord`
    or `/slack` `recent` (marked untrusted; 20 per page by default, up to 40,
    with case-insensitive literal substring search and cursors) for the
    connection's current answering bot only, without a grant
    ([0128](docs/adr/0128-answering-bot-reads-stored-channel-messages.md)),
    through its `croffle` tool. Stored messages are subject to retention
    and trimming; `recent` does not fetch platform history. For rooms
    linked through the environment, the agent can use `/say`, `/react`
    and `/recent` on that tool or `croffle channel` over a private socket
    with a one-attempt credential. When required, approval is bound to
    the room; channel approvals left pending from M5 are expired by migration;
  - additional managed Discord and Slack typed and raw API actions default to
    allow for the answering bot within provider token scopes. Exact, longest
    prefix `.*`, `*`, then fallback all apply to API nodes; explicit denies
    remain effective. Other bots keep least-privilege fallbacks, including
    raw API denied unless granted. Raw API still requires all rooms and no
    blocked rooms, can reach non-channel resources and administrative actions
    within the token's authority, and follows the configured Channels
    approval mode (Auto: no prompt; Manual: normal paired-device approval);
    `app_tools` and platform/bot history opt-outs remain meaningful
    ([0132](docs/adr/0132-per-bot-channel-actions-and-file-transfer.md)).
    Uploads accept inline text/base64, public HTTPS, approved-node files,
    current-chat images, or the screenshot the AI got last in the same reply,
    named by its number and not stored for that
    ([0148](docs/adr/0148-upload-a-screenshot-the-ai-just-took.md),
    proposed), 1–10 files up to 10 MiB combined; node-file reads use
    checked raw `file_result` frames, 512 KiB maximum chunks (not base64),
    requiring existing node installations to update. In an answer to a person,
    typed actions without a `channel` mean its channel/thread; with one they
    reach any channel the connection allows, by the bot's grants, never a DM
    (proposed 0279). All sources and received files are untrusted;
  - while answering a person in Discord or Slack, the bot may write to its own
    MEMORY as it judges, and an allowed human may ask it to change its SOUL
    identity with `/doc` (for example "이제 네
    이름은 벨이야", not a platform account rename). Writes follow the existing
    document/approval policy, with no added channel-only gate. USER-profile
    opt-out does not disable bot MEMORY or SOUL writes; the connection MEMORY
    opt-out blocks MEMORY reads and writes, and `app_tools` off blocks document
    actions
    ([0133](docs/adr/0133-explicit-memory-from-channel-turns.md) and
    [0144](docs/adr/0144-discord-learning-without-account-linking.md));
  - node onboarding (owner direction, 2026-12-20; proposed
    [0022](docs/adr/0022-node-onboarding.md)): `croffle pair` and
    `croffle run` use a per-user default state file when `CROFFLE_NODE_STATE` is
    unset, the pairing link stays off the command line (stdin or a
    prompt), and the app's "Add node" dialog requests a one-time node
    link (`POST /api/nodes/pair`) and shows install-and-pair lines per
    OS that read it from the clipboard.
- M7, AI sign-in from chat, after the owner found no way to connect an
  AI in M6 (owner direction, 2026-12-20; defaults in the proposed
  [0025](docs/adr/0025-m7-ai-sign-in-from-chat.md)):
  - one-tap "Sign in with Claude" and "Sign in with ChatGPT (Codex)"
    that create an automatically named account ("Claude 1", "ChatGPT
    1"), renamed later with `POST /api/ai/rename`; they were on a
    "Connect AI" card in chat, which the proposed
    [0092](docs/adr/0092-default-model-in-settings-and-for-a-new-bot.md)
    removed, and are now on Settings → AI Accounts;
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
    "Getting started" hint (removed by 0092), and a chat confirmation
    ("Claude is connected.", later removed at the owner's request; the
    sign-in dialog's success step with "Done" confirms instead);
  - login fixes for the pinned CLIs (Claude Code's
    `claude.ai/oauth/authorize` link; Codex's profile directory created
    before its login), and a manual script that starts and cancels the
    real logins in a locally built image.
- Quick actions in the web client (2026-12-20; since the proposed
  [0355](docs/adr/0355-a-menu-on-every-right-click-and-shortcuts-to-change.md)
  one menu opens everywhere, also in text fields and on selected text, and since
  [0362](docs/adr/0362-reply-to-a-message.md) "Reply" takes the place of "Quote
  reply"; the rest of this item is from before): right-clicking, or the
  context-menu key or Shift+F10 on a focused row or message, opens one
  small "Quick actions" menu; on a message, so does touching and holding
  it (asked for by the user, 2026-12-22; not checked on a real phone), in
  place of the browser's own text selection there. Opened that way, the
  menu also offers "Select text", which selects the message's text for the
  browser's own selection handles and menu; a touch on a link, or on a
  message with text already selected, stays the browser's. A
  bot row offers "Open chat" (the same as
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
  absolute `http` and `https` URLs, and since the proposed
  [0293](docs/adr/0293-links-that-open-from-the-app.md) `mailto:`, `tel:`
  and app schemes that are not refused, become links; HTML
  is never interpreted, images written in Markdown are never loaded, and
  hidden characters
  are still spelled out (for example U+200B). Commands, approvals, and
  tool calls and their output stay literal
  text. A complete fenced `mermaid` block shows as its diagram, such as a
  flowchart or a sequence, in the colors of the theme (owner direction,
  2026-12-29; details in the proposed
  [0294](docs/adr/0294-diagrams-in-messages.md)): pressing it shows it large,
  and "Show code" shows what was written. A block still being written, with
  an error, with hidden characters or too large stays code, and nothing in a
  diagram links, loads or runs. Chats between people show all of this too,
  under the same rules (owner direction, 2026-12-29; proposed
  [0306](docs/adr/0306-one-chat-component.md)): one component draws the log,
  the messages and the message field of every kind of chat. Their Quick
  actions are "Copy message", "Reply" (0362, proposed) and, on touch, "Select text". A
  room keeps its unsent message while the page is open. Private briefs and
  private requests stay exact text.
  The composer's Bold, Italic, Strikethrough, Inline code, and
  Quote tools stay hidden until opened by right-clicking in the
  composer, pressing Shift+F10 or the context-menu key there, or, on a
  touch screen, tapping the small "Formatting" button. Each applies to
  the selected text and has a tooltip on hover and keyboard focus; using
  one closes the tools and keeps the cursor and selection in the draft,
  and Escape or a click outside closes them too. Each also has a
  shortcut (next item) that works while they are closed. They only
  edit the draft: it is sent exactly as typed, and nothing changes on
  the wire.
- Keyboard shortcuts in the web client and the native shell, which shows
  the same page (asked for by the user, 2026-12-22: more shortcuts that
  are easy to find, such as ⌘, for Settings, and ⌘N for a new chat; the
  other new keys are drafted, not owner-approved). With ⌘ on Apple
  systems and Ctrl elsewhere: `,` opens Settings, `K` focuses "Search
  chats" (on a phone it shows the list first), `N` starts a new chat, as
  does Shift+`O`, kept because a browser may take ⌘N or Ctrl+N for its
  own New Window. In the message field, `B`, `I`, Shift+`X`, Shift+`E`,
  and Shift+`9` apply bold, italic, strikethrough, inline code, and
  quote. Inside Settings, Ctrl+F and ⌘F both focus "Search settings" on
  every system. "Settings", "New chat" (both of its shortcuts, `N`
  first), and the formatting tools show their shortcut in a tooltip on
  hover and keyboard focus; the two search fields show theirs inside
  while empty, except on touch, and "Search chats" on wide screens only on
  hover. The first three work from the message
  field and "Search chats" but not from other fields, nor while a dialog
  or menu is open, and "New chat" only while its button is enabled. None
  acts during input method composition, and a computer or browser under
  the user's control keeps its keys. The browser or system may reserve
  other combinations too. Settings → Shortcuts lists and changes bindings
  on this device, with a visible reset beside changed bindings
  ([0355](docs/adr/0355-a-menu-on-every-right-click-and-shortcuts-to-change.md),
  [0384](docs/adr/0384-settings-as-a-wide-screen.md), proposed).
  In the desktop apps ⌘ or Ctrl with `+`, `-` or `0` zooms the app between
  50 and 200 %, unless a bot's browser under the user's control takes the key
  ([0392](docs/adr/0392-zoom-the-desktop-app.md), proposed); in a browser the
  browser zooms.
  Escape stops a running reply (next item).
  Backspace outside a field focuses the open chat's message field, asked
  for by the user on 2026-12-29, and never goes back a page.
- Stopping a reply in the web client (user direction, 2026-12-24; details
  drafted in the proposed
  [0141](docs/adr/0141-stop-in-place-of-send-and-with-escape.md)): while a
  reply runs in the open chat and neither text nor an image is entered, the
  composer's one main button is Stop; otherwise it is Send, and Enter never
  stops. Escape stops the reply, or the whole batch in a group, with or
  without a draft and keeps the draft, unless an input method is composing
  or Escape belongs to something open or to another control.
- Settings in the web client (owner-confirmed design, 2026-12-31;
  unspecified details in proposed
  [0384](docs/adr/0384-settings-as-a-wide-screen.md), amending
  [0026](docs/adr/0026-settings-window-and-autosave.md),
  [0168](docs/adr/0168-settings-navigation.md) and
  [0202](docs/adr/0202-mobile-tabs-and-new-chat.md)): a wide screen, not a
  modal, with a rail and page; closing returns to the same chat. General
  opens first with Appearance, chat organization, Privacy and Helper model.
  Automatic topic folders start on and leave chats the user moved alone.
  Notifications is separate; security-key-read alerts start off and never
  include the key value. Archived and Hidden chats sit together, as do Bot
  settings, Skill management, AI Accounts, Usage and Schedules. Choosing every
  current bot for a skill remains a chosen selection; only “All bots” includes
  future bots. Archive search matches titles, bots and folders by default;
  message search is opt-in and shows a short snippet of the newest matching
  message, not a transcript. A chat opens from there read only.
  Connections and Administration retain their account and device conditions;
  Members and Federation remain owner/admin-only. Integrations still combines
  MCP servers, Apps and App provider. Search by setting name, keyword or bot
  name opens and highlights its target without putting search terms in the
  URL. Phones show the grouped list first, then a page and its detail, with
  a way back. Every page keeps the shared headings, sections, tonal groups,
  rows and controls, held by design lint. Existing autosave, inline failures
  and retry, confirmations, permissions and device conditions stay in force.
  The engine contracts for chosen-bot skills, security notices and automatic
  naming/filing are recorded in proposed
  [0381](docs/adr/0381-skills-for-chosen-bots.md),
  [0382](docs/adr/0382-security-notifications.md) and
  [0383](docs/adr/0383-first-message-title-and-filing.md). Bot settings
  lists the bots first, with a search, and the sidebar has no shortcuts to
  them; pages have no introductory sentences; the theme is chosen from
  pictures of the app; and only 1Password has a connect button of its own in
  the Vault (owner decisions, 2026-12-31;
  [0400](docs/adr/0400-choose-the-bot-first-and-quieter-settings.md)). Update the engine
  and web client together for these features and archive metadata/search.
  Design confirmation is not a verification result.
- Select menus in the web client (asked for by the user, 2026-12-22;
  details drafted in the proposed
  [0105](docs/adr/0105-custom-select-menus.md)): every select, in Settings
  and elsewhere, opens croffle's own list in the app's theme instead of the
  browser's or system's menu, on phones too. Only choosing an option
  changes a setting; Escape closes just the list. Options, stored values,
  and saving are unchanged.
- Dialogs in the web client (owner decisions, 2026-12-31; details drafted in
  the proposed [0404](docs/adr/0404-one-dialog-and-one-bottom-sheet.md)): every dialog has one of
  three widths, a title and buttons that stay in place, and on phones comes
  from the bottom as a sheet. A press above it or a swipe down closes it. With
  unsaved changes it first asks whether to discard them. Dialogs for secrets,
  codes and approvals close by their buttons only.
  Since the proposed [0430](docs/adr/0430-settings-pages-drawers-and-asking-back.md)
  (owner direction with confirmed drafts, 2027-01-01), what may grow longer than
  the screen is no dialog: in Settings a page over the one it is opened from, and
  from a chat a drawer at the right, which fills a phone. Back with unsaved
  changes asks there too.
- Motion in the web client (smoother motion asked for by the user,
  2026-12-22): moving between views, opening menus, and interaction
  feedback use short transitions. They follow the device's reduced-motion
  setting, with which changes show at once. Chat history and reopened chats
  do not replay the arrival of their messages.
  Since a further request of the owner on 2026-12-28 (details drafted in the
  proposed [0268](docs/adr/0268-smooth-following-pane-slides-and-exits.md)),
  the thread glides after a growing reply until the reader scrolls up, long
  chats open on their latest rows, phone panes slide over their full width,
  and dialogs and sheets have an exit. Menus, and dialogs that show or take a
  secret, close at once.
  After the owner reported on 2026-12-29 that it still stutters, above all in
  the app (details drafted in the proposed
  [0291](docs/adr/0291-motion-that-holds-in-webkit.md)), a tap moves the panes
  before the chat has mounted, covered panes stay rendered, a sent message and
  a growing reply move the thread in one motion, text flows evenly, and the
  keyboard no longer restyles the whole page. On wide screens another chat
  shows at once, without a fade. An iPhone app built from here on can slide
  at 120 Hz. Checked in headless Chromium and WebKitGTK, not on a real device
  or in the apps.
- Page addresses in the web client (asked for by the user, 2026-12-22):
  the URL names the open page, so a copied address, a reload, or a new
  window opens it directly, and the browser's Back and Forward move
  between opened pages. Desktop Settings temporarily replaces the URL; its links
  stay copyable. The desktop bot profile and Inbox's hidden-channel approval or
  question dialog (at every width) keep the address unchanged. These layers are excluded
  from Back, Forward and recent pages; opening, navigating within or closing
  them preserves the Forward branch. Back and Forward dismiss the layer and
  traverse underlying pages instead. Direct Settings links still open Settings;
  closing one replaces it with the background or start page. Phone Settings and
  detail-page navigation remain (proposed
  [0378](docs/adr/0378-scroll-and-navigation-without-surprises.md)).
  Pages are paths, and only the bots of a new chat
  are a query parameter (below): `/`
  picks the page to show, `/chats/<chat number>` is a chat, `/chats/new` a
  new chat, `/chats/new-bot` bot setup,
  `/chats/<chat number>/messages/<cursor>` a chat at one message
  (see Message links below), `/chats` the chat list on a phone,
  `/settings/<page>` a Settings page,
  `/settings/bot-settings` the list of bots,
  `/settings/bot-settings/<bot number>` one bot's page, and
  `/settings` the page list on a phone. Since a further request of the
  user that day, `/settings/<page>/<ID>` names the channel, node, device,
  AI account, MCP server, or Integrations account open on its page, a last
  part its tab or panel (`/settings/channels/<ID>/access`), and `new` in
  place of the ID a form for adding one (Channels, AI Accounts, and MCP
  servers). An entry that no longer exists gives way to its page. Pending
  confirmations and typed values are never in an address, and opening one
  starts no change or sign-in. The desktop layer's background, or on a phone
  the browser's history entry, keeps the previous screen; the Settings address
  does not. Also asked for by the user
  that day:
  - `/settings/bot-settings/<bot number>/<part>` names a part of a bot's
    page (`model-order`, `asking`, `learning`, `approvals`, `permissions`,
    `channels`, `connected-apps`, or `app-inbox`) and opens the tab that
    holds it, and `/settings/<page>/items/<item>` a setting opened from
    "Search settings", by its fixed ID and never the typed search;
  - `/settings/notifications` is a separate page, with item links
    `reply-finished` and `security-key-read`;
    `/settings/general/items/reply-finished` still reaches the moved setting.
    General gains `auto-topic`. `/settings/skills` opens Skill management,
    retaining its existing skill detail and new-skill links (0384);
  - `/chats/new?bots=7,3` names the bots of a new chat by number, 1 to 64
    different ones separated by commas, the lead first. The plain
    `/chats/new` stays valid. This is the only query parameter of a page;
    it holds bot numbers only, never draft text;
  - `/chats/<chat number>/screen/<node number>` and
    `/chats/<chat number>/browser/<node number or default>` open the
    **floating screen** on that source, `default` being the default
    browser. `/bots/<bot number>` after a browser names a group member
    other than the lead. This is the manual, view-only preview, pinned,
    never takeover or browser control, also after a reload or Back. The
    address names a view only while the user keeps it pinned: unpinning or
    stopping it leaves the chat's own address, and a view that opens on
    its own does not change the address unless pinned, nor does a live
    browser that comes back with its chat (0324). No address holds a
    browser's tab or site, so none is restored.

  Chat, bot, node, device, and AI account numbers are positive decimals
  without leading zeros, up to 9007199254740991. The engine serves the app
  at these paths only. A query string on one of them is dropped with a
  `303` to the bare path, and the app keeps none either. The exception is
  one valid `bots` list on `/chats/new`: it stays, in the order given and
  with plain commas (`%2C` is accepted), while other parameters beside it
  are dropped; an invalid or repeated `bots` is dropped as well, which
  leaves `/chats/new`. There is no
  fallback page for other paths, and the API and `/assets/` treat a query
  as before. A link gives no access: it works
  only in a browser paired with the same engine at the same origin. It
  carries no title, message, or draft, so an unsent new chat stays in the
  page where it was typed. The link of an archived chat opens it read only
  (proposed [0432](docs/adr/0432-archived-chats-open-read-only.md)). No API
  change.
- Message links in the web client (asked for by the user, 2026-12-22):
  "Copy message link" in a message's quick actions copies
  `<origin>/chats/<chat number>/messages/<cursor>`, for user and bot text
  in direct and group chats, with a link for each part of a split reply;
  on a touch screen the menu opens by touching and holding the message.
  Tool calls, approvals, and notes have none. The cursor is the message's
  event cursor, a positive decimal signed 64-bit integer without leading
  zeros. Opening the link loads the needed part of the chat's history,
  centers the message, and marks it for a moment (the mark fades, and no focus
  ring stays unless the keyboard is in use; the same for a question or approval
  that the inbox or a notification opens,
  [0408](docs/adr/0408-dangerous-buttons-ask-in-place-and-other-web-fixes.md),
  proposed); a failed load offers
  "Retry", and a message that is not found is reported. "Jump to latest"
  removes the message from the address. In an archived chat the message opens read only; nothing
  is restored by that. An unknown chat gets "Message unavailable"
  without guessing why, and no other chat opens.
  Without the Clipboard API (plain HTTP on a LAN address) the app tries
  the browser's older copy command;
  if copying fails either way, a dialog shows the link selected for
  copying by hand. The access rules of page addresses apply. The engine
  serves the app at this path too; no API change.
- Theme on this device (user-reported bug, 2026-12-20; storage drafted
  in the proposed [0033](docs/adr/0033-remember-theme-on-this-device.md)):
  a light or dark choice survives a reload on the same browser or
  device, on the pairing page, in the workspace and Settings, and in the
  design previews. In browsers it is one `localStorage` entry,
  `croffle.theme`, written only when the user switches; every app keeps it
  in its own file (see Desktop settings below). Since the proposed
  [0297](docs/adr/0297-light-dark-and-system-on-every-device.md) there are
  Light, Dark and System everywhere. System is the start without a valid
  choice and follows the device live. A change fades the page, except at the
  start and with reduced motion. Not verified on real phones; the iPhone,
  Android and Linux apps need a new build to keep the choice. Disconnect
  leaves it in place, and it is never sent to the engine. Both themes use
  neutral grays, the user's bubbles included (proposed
  [0300](docs/adr/0300-calm-floating-chat-layout.md)).
- Resizable workspace panes (asked for by the user, 2026-12-20; controls
  and storage drafted in the proposed
  [0043](docs/adr/0043-resizable-workspace-panes.md)): on desktop widths
  (64rem and wider) the bot list and the screen panel each have a
  divider, "Resize bot list" and "Resize screen panel", dragged or moved
  16 CSS pixels with Left and Right, Home and End for the narrowest and
  widest width, and a double click back to the default, 17.5rem since the
  proposed [0300](docs/adr/0300-calm-floating-chat-layout.md). The
  bot list is at least 14rem (22rem with the Inbox in its place, proposed
  [0327](docs/adr/0327-the-inbox-beside-the-chat.md)), the screen panel 17rem,
  and the conversation 23rem; a saved width is kept while the window is too
  narrow for it. Changed sides are kept in one `localStorage` entry,
  `croffle.pane-widths` (optional `roster` and `screen`, positive
  integer CSS pixels), written only on a change or reset and removed
  when both sides are reset. Narrow screens and Settings do not change;
  the widths stay through Disconnect and are never sent to the engine.
  Since the proposed
  [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) only
  the bot list has a divider, and a stored `screen` width is ignored.
- Clicking another chat with a mouse puts the cursor at the end of its
  draft without scrolling the page. Keyboard and touch still focus
  "Back to chats" on narrow screens (proposed exception to 0027 item 3:
  [0173](docs/adr/0173-focus-when-switching-chats.md)).
- Calm floating layout, pastry avatars and a Korean font (owner direction,
  2026-12-29: the app should feel more premium; the floating layout with
  croffle-shaped avatars and folders as cards chosen from rendered variants;
  details drafted in the proposed
  [0300](docs/adr/0300-calm-floating-chat-layout.md)): on wide screens there
  is no bar across the top. The chat pane is an inset surface a tone apart
  from the list, without the border of
  [0162](docs/adr/0162-one-frame-around-the-chat-pane.md). Its heading floats
  as a pill in the middle, the model, notifications and Screen at the right,
  and messages fade out below them. Chats with one bot show no avatar beside
  messages on wide screens. A bot without a photo is a small pastry with a
  face, one of 56 looks picked from its name. Pretendard is bundled for Korean
  letters only and loaded in parts. Phones keep their structure. Seen in
  headless Chromium only, not on a real iPhone, Android phone or Mac window,
  nor in Safari. The proposed
  [0307](docs/adr/0307-customize-a-bots-picture.md) lets the user choose the
  shape, color and accessories of a pastry instead. Since the proposed
  [0328](docs/adr/0328-bots-show-how-they-feel.md) (look approved by the owner,
  2026-12-30) the pastries are matte, have one of six personalities, from the name
  or chosen, and show what the bot is doing. They move in the chat header,
  in the profile and, while the bot is at work in that chat, in the chat list
  ([0352](docs/adr/0352-motion-that-carries-on.md), proposed). Status text and icons stay.
  Livelier since the proposed [0441](docs/adr/0441-livelier-characters.md)
  (owner-directed 2027-01-01, drafts confirmed), with larger eyes and rosy
  cheeks, they hold still beside messages, and are larger in the chat list:
  36 pixels in a row with two lines (54 on a phone), 24 in one with a single line.
  Not verified in Safari or on real phones.
- Model choice (owner direction, 2026-12-20; defaults in the proposed
  [0029](docs/adr/0029-per-conversation-model-choice.md)): a bot's
  saved model is its default, shown as "Auto" when empty (the CLI picks;
  croffle never sends `auto`); set it under Settings → Bots → the bot →
  General → Model order. A "Model for this chat" picker under
  a direct chat's composer overrides it for that conversation, in page memory on that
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
  replaces only the first step's model and only for its provider.
  Settings → Bots → a bot shows one numbered "Model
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
  engine memory per account. Adding `"refresh":true` asks the CLI
  again; concurrent requests for that account share the probe. Without a
  list the app offers "Auto", saved values, and custom IDs only.
  Efforts are checked only for shape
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
  chat shows a button to set that up (see "Default model" below).
- At-a-glance UI (owner direction, 2026-12-20; defaults in the proposed
  [0032](docs/adr/0032-at-a-glance-ui-and-first-view-review.md)): every
  new or changed UI gets a
  [first-view review](docs/quality.md#first-view-review) of its rendered
  screens before it is reported done, a review rather than user
  testing. Its first example, the "Connect AI" card, is gone (next item).
  Text that only explains, repeats, or always warns is removed, above all in dialogs
  (owner direction, 2026-12-29; what stays is drafted in the proposed
  [0282](docs/adr/0282-less-text-in-the-app.md)).
- Default model in Settings, and a model for a new bot (asked for by the
  user, 2026-12-22; details drafted in the proposed
  [0092](docs/adr/0092-default-model-in-settings-and-for-a-new-bot.md)):
  no "Connect AI" card, "More accounts" dialog, or "Getting started" hint.
  While no signed-in account can answer a bot, not even a fallback, one
  small button stands where the chat's model does otherwise: "Sign in to AI in Settings"
  (AI Accounts) while no account is signed in, else "Select model" (asked
  for by the user, 2026-12-24; details drafted in the proposed
  [0137](docs/adr/0137-select-a-bots-default-model-in-chat.md)). That opens
  a dialog in the chat, drafts and a group's one addressed bot included,
  with one list of every signed-in account's "Auto" and models, where "Set
  default" saves the choice as the first step of the bot's "Model order",
  for all its chats, with the saved steps kept as fallbacks. The engine
  refuses it when the order changed meanwhile or something already answers
  the bot (improvements asked for by the user, 2026-12-24; details drafted
  in the proposed
  [0147](docs/adr/0147-one-model-list-and-a-guarded-default.md)). A group
  still has no choice of its own.
  "New bot" optionally takes one signed-in account and "Auto", a model
  its CLI reports or a custom ID. Choosing an account or "Refresh models"
  requests a fresh list, including for an import (proposed
  [0234](docs/adr/0234-refresh-models-and-choose-a-custom-id.md)).
  The choice is stored as the bot's only step in the same request (`POST
  /api/bots` with `ai` `{"account_id","model"}`); without it the bot
  follows the engine's default as before. There is no new engine-wide
  setting.
- Nodes in Settings and a floating screen (owner-approved direction,
  2026-12-22; details drafted in the proposed
  [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md)): the
  workspace is the chat list and the conversation, without a screen panel.
  Settings → Connections → Nodes lists each node's name, state and who uses
  it, those that wait for approval apart, and "Add node" as the last row.
  Since the owner's confirmed drafts of 2027-01-01 (proposed
  [0434](docs/adr/0434-nodes-on-the-devices-page-and-a-page-for-each.md)),
  Devices shows the nodes too, below the devices and "Pair another device",
  and a node opens as one page over either list: its name, its update, what
  bots may do as explained switches, which bots, facts about the computer,
  and "Withdraw all permissions" and "Revoke", which act on a second press.
  Changes count once saved; "Review" opens the page of a node that waits,
  and only "Approve node" there grants anything. Addresses are
  `/settings/nodes/<ID>`, also with `/scopes`, and `/settings/devices/<ID>`.
  No node ID shows; nodes of
  the same name are numbered, "Studio (1)" and "Studio (2)".
  While a node waits for approval, a badge
  beside Settings opens that page directly on wide screens. Narrow
  screens show the count on Settings and a shortcut to Nodes inside
  Settings. "Screen" in the open chat's
  header, at every width, opens the floating screen over the chat, which
  offers "Preview" and, with several nodes, a choice of node, and shows the
  live screen in the same place once pressed. It is
  view-only, about 320 px wide (resizable, and nearly full width on a
  phone, since the proposed
  [0082](docs/adr/0082-one-screen-for-computer-and-browser.md)), rests
  wherever it is dragged to, moves to an edge with the arrow keys, and has
  "Pin screen", "Stop preview", and "Close screen"; a click or tap on the
  picture, or Enter on it, expands it, full screen on a phone; only there is
  "Take over" offered. When a bot
  in the open chat really uses a node's screen, the engine writes an
  `ai_screen` event (`<ai_started cursor>:<node id>`) and that screen
  opens on its own, only for an event that arrives live in a visible,
  focused window. It closes 30 seconds after the turn ends (5 before the
  proposed [0082](docs/adr/0082-one-screen-for-computer-and-browser.md))
  unless pinned or expanded, and at once when the page is hidden; "Stop
  preview" and "Close screen" keep it from opening again for that turn.
  Shell and file work, waiting
  approvals, and replayed events never open it.
  Leaving the chat ends the viewer; a node another device is viewing
  shows a quiet note without a retry. The relay, the `screen` grant, and
  one viewer per node are unchanged.
- Bots chosen for each node (suggested by the user, 2026-12-22; everything
  else drafted in the proposed
  [0117](docs/adr/0117-choose-which-bots-may-use-a-node.md); usage in
  [README.md](README.md#which-bots-may-use-a-node)): "Bot access" beside a
  node's scopes takes all bots, later ones included (the default, also for
  existing nodes), or selected ones, which may be none, through the
  checkboxes of the proposed
  [0145](docs/adr/0145-one-all-checkbox-for-bot-access.md). It is stored with
  the grant (`bot_ids`, migration `0067`) and holds for all of its scopes.
  The engine checks the bot that acts, for typed commands, the agent's
  tools, MCP servers the node calls, and a bot's browser there. Managing
  nodes and the desktop view belong to people and are not limited, the
  default browser stays open to every bot, and it is no sandbox: bots on one
  node share it, and a bot can still hand work to one with access.
- One Screen for computer and browser (asked for by the owner,
  2026-12-22: both in one screen in the Computer Use design, a switch
  below the picture, the screen the AI is working on by default, and a
  later moment to hide it; details drafted in the proposed
  [0082](docs/adr/0082-one-screen-for-computer-and-browser.md)): the chat
  header has only "Screen", and "Computer" and "Browser" below the
  picture, small or large, choose between a node's desktop and a bot's
  browser. Each `/browser` action that was sent also writes an
  `ai_screen` event (`<ai_started cursor>:browser` for the default browser,
  `<ai_started cursor>:<node id>:browser` for one on a node), so a
  browser opens on its own too, view-only. A view that opened on its own
  follows the AI between the two and closes 30 seconds after the work
  ends, counted anew when the bot goes on; a pinned or expanded one stays
  as it is. With nothing open, "Screen" in the header pins and shows the view on
  standby. On a live view it makes it large and pins it, and makes a large
  one small again (owner-reported 2026-12-31; details drafted in proposed
  [0401](docs/adr/0401-browser-view-with-a-tab-per-chat.md)). "Pin screen" in
  the menu pins or unpins, and unpinned means automatic again, also for a
  view the user opened. Switching by hand pins. Stopping a view keeps the running turns that
  used it from opening either source again. Only one source is connected
  at a time, and an unavailable one says why. When a node offers a browser
  too, "Browser to view" chooses between it and "Default browser" on
  standby, and "Node to view" between several computers, there and in a live
  view of either size.   The title of a live browser opens a compact dropdown under the title,
  over the picture, with bot and browser choices, in both viewer sizes
  (proposed
  [0126](docs/adr/0126-chat-list-and-live-viewer-controls.md)); the
  Computer/Browser source switch is unchanged.
  The earlier "Change browser: …" / "Choose browser" layout is superseded
  by proposed 0125.
  (asked for by the owner that day); another choice pins and starts
  view-only. Taking over is part of the expanded view only; the small
  one is for watching (the owner first asked for it there too and dropped it
  the same day). It leaves the pin as it is and differs as before: taking
  over a computer does not stop the bot, control of a browser does, once
  granted ("Cancel takeover" while waiting). Shift+Esc, minimizing,
  switching, stopping, and closing end it, and the next view starts
  view-only. "Stop preview" ends only the connection and goes back to
  standby in the same place and width; the `×` is "Close screen" in every
  state (both asked for by the owner that
  day). Connections, scopes, and approvals are unchanged. The small view can be resized and
  is nearly as wide as a phone's screen (both asked for by the owner that
  day): below 40rem it starts 12 px from each side, from 40rem up 20rem
  wide. "Resize screen preview", the picture's side edge toward the
  middle of the page, is dragged or moved 16 CSS pixels with Left and
  Right, Home and End for the narrowest and widest width, and a double
  click back to the default. It stays between 12rem and 40rem, within the
  window, and narrow enough for a short one. A chosen width lasts while
  the chat is open, in page memory only, for both sources and through
  expanding, minimizing, stopping, and closing. The small view starts at the
  top right, 8 CSS pixels below the safe area (moving further up, no button to expand
  on the picture, and a smaller switch were also asked for by the owner);
  below 40rem it starts clear of the chat header until the user moves it up.
  Dragged, it rests exactly where it is let go, also in the middle or at the
  very bottom over the message field, without snapping to a corner (asked
  for by the owner that day). It stays wholly in the visible window, 8 CSS
  pixels from the top and bottom, above an open keyboard, and 16 from the
  sides (12 below 40rem). An arrow key moves it to that edge and
  leaves the other direction as it is; the place lasts until the view is
  closed or the chat is left.
  "Screen" is hidden while the view covers it; "Pin screen" does the same.
  On standby, before "Preview", it is the same view without a connection
  (also asked for by the owner that day, instead of a popup that another
  component replaced): it is moved ("Move screen preview" from the
  keyboard) and resized in the same way, and keeps its exact place and
  width when it connects. The large view has no border either, with its
  controls outside the picture, and zooms from the small picture and back
  (both asked for by the owner that day), at once with reduced motion.
  On a phone (narrower than 40rem or lower than 32rem) the large view is
  one opaque dark surface over the whole visible screen, with its controls
  in full-width rows at the top and bottom and the picture uncropped
  between them; a browser's tabs and navigation show there only in control.
  An empty tab, at `about:blank` with an entirely white picture, shows a
  "New tab" start screen in both sizes, drawn by the app without touching
  the page (a better large view on a phone and something for an empty tab
  were asked for by the owner that day).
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
  An action on an element needs a new look once the bot moved to another
  page; on Auto the page shown after an action is one (proposed
  [0261](docs/adr/0261-browser-answers-that-show-the-page.md)).
  After the user had control of the browser, `open` and `new_tab` too need
  a new look first. The guidance tells the AI to look for its window or
  tab before it opens a page or repeats a search. No picture is sent to
  the model on a timer. Approvals and scopes are
  unchanged; the log holds only a fixed result for an input to a window.
  Engine, browser service, and nodes must be updated together. Not run
  against a real Cua Driver, desktop, browser, or model.
- The AI's screenshots in the chat (asked for by the owner, 2026-12-22: no
  checkbox; since the user's direction of 2026-12-24 inside the tool call
  instead of openly in the chat, the proposed
  [0154](docs/adr/0154-ai-screenshots-inside-their-tool-call.md); how they
  are delivered is drafted in the revised, proposed
  [0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md) item
  10): the exact image the AI got from `/computer` or `/browser` shows once
  the user opens the list of tool calls and then its step, or, for an
  approved call, a line in the approval card that is closed at first. This
  works whether or not "Screen" is open; a click enlarges the image in the
  borderless viewer that chat images use too. The engine passes it on once,
  live, over `GET /api/sessions/{id}/screenshots` to paired devices that show that
  chat at that moment, and logs none and stores none but one that the AI
  then sends with `/images` (next item); the page keeps the
  newest 12 in memory until the chat is left or reloaded. Images are not
  filtered. The engine also keeps the last one in memory until the reply
  ends, so that the AI can upload it to Discord or Slack when the user asks
  (user direction, 2026-12-24; details drafted in the proposed
  [0148](docs/adr/0148-upload-a-screenshot-the-ai-just-took.md)).
  This replaces "Step screenshots in chat", which copied the live view.
- Images in chat (owner direction, 2026-12-22: send images to the AI and
  have the AI show images, several at once in both directions; everything
  else drafted in the proposed
  [0113](docs/adr/0113-images-in-chat-in-both-directions.md)): in direct and
  group chats a message holds up to 6 PNG or JPEG images, each at most 4 MiB
  and together at most 8 MiB, with or without text. "Attach images", pasting,
  and dropping add them; they are uploaded only when the message is sent.
  Tapping an image, unsent, sent, or shown by a bot, opens it uncropped and
  without a frame, centered over the dimmed app at its own size or smaller to
  fit, not full screen (asked for by the owner, 2026-12-24, with zooming,
  moving, and closing by one tap); an unsent one is not uploaded for that.
  Pinching, the wheel or trackpad, or "Zoom in" and "Zoom out" zoom it, and
  dragging moves a zoomed one. With several images in an unsent or sent
  message or a bot's gallery, the viewer's buttons and the arrow, Home, and
  End keys show the others of that message, each fitted again; one tap on the
  image or beside it, also when zoomed, the X, or Escape closes it, a drag or
  pinch does not. The CLIs get them as image input,
  also in a message that steers a running reply. A bot shows a gallery when
  its CLI reports a picture as part of the answer, or with the agent's
  `/images`, for which the engine fetches public
  `https` addresses itself. When the user asks for it, one `/images` call
  also shows the screenshot the AI took last in that reply, as
  `{"screenshot":<number>}`; only then is it stored, with whatever is visible
  on that screen, also in backups (user direction, 2026-12-24; details
  drafted in the proposed
  [0157](docs/adr/0157-show-a-screenshot-the-ai-just-took-in-the-chat.md)).
- Files in chat (owner direction, 2026-12-29; details drafted in the proposed
  [0318](docs/adr/0318-files-in-chat.md)): a message also takes text and code,
  CSV, `.xlsx` and PDF files, at most 6 images and files together. Files and
  images can be dropped or pasted anywhere in the chat. The app reads the text
  of `.xlsx` and PDF files on the device and turns other image formats into
  JPEG there. The bots get names and text as untrusted data, up to 16 KiB with
  the message and the rest through the agent's `/files`. Every paired device
  can download the original. File text is not checked for secrets, and a file
  can't be deleted yet. Tested with fake CLIs only.
  Every bot can have pictures made through a
  connected Codex account, as set for it, and show image files of a node
  ([0358](docs/adr/0358-images-from-nodes-and-every-bot.md), proposed). These **chat images** are stored in
  PostgreSQL and read by paired devices; events hold only their number.
  Images in Discord, Slack, webhooks, and connected apps are not covered. Not
  run with a real AI CLI.
- Asking (the user agreed to the design on 2026-12-22; names on the wire,
  limits, storage, and wording drafted in the proposed
  [0116](docs/adr/0116-the-ai-asks-the-user-with-ask.md)): with `/ask` a bot
  puts one card with 1 to 12 questions into the chat, with the original 17
  input types and six presentations, and its turn goes on with the answer.
  The backend adds the separate `photo` type in
  [0435](docs/adr/0435-images-in-question-cards-and-photo-answers.md), with
  an input of its own in the app. It works in every turn,
  whatever started it (proposed 0336); a card from a channel, webhook or friend's
  turn shows in the app under "Channel approvals", and people there are asked in
  plain text. An
  answer is never an approval. A person can leave a question to the bot, or
  skip it. Stop cancels the turn's card. By default it survives a turn ending
  or an engine restart; a late answer starts one continuation for that bot.
  An explicit timeout remains limited by the turn (owner direction 2027-01-01;
  [0431](docs/adr/0431-questions-without-a-deadline.md), proposed). The
  first valid answer of any device wins. A chat message sent instead closes
  the chat's waiting cards without an answer (owner direction, 2026-12-29;
  [0271](docs/adr/0271-a-message-closes-a-waiting-question.md), proposed).
  Text answers and free "Something else" answers accept several lines in
  growing fields. In every free-input question card in the app, including
  Inbox, Enter and Shift+Enter add newlines on physical and virtual keyboards;
  only explicit activation of the send arrow submits. IME confirmation never
  submits. OS notification quick replies stay unchanged (owner-confirmed
  2026-12-31; details in proposed
  [0377](docs/adr/0377-mentions-anywhere-and-multiline-answers.md)).
  The existing limits remain: text 500 characters by default, explicit maximum
  up to 1000; textarea 4000 by default, up to 8000; other 500; all answers
  together 32 KiB. Defaults use the same validation as submitted answers.
  Bots are told to use cards even for one question. In a private direct chat,
  the bot can remember selected preferences in the turn receiving them without a
  checkbox ([0178](docs/adr/0178-question-cards-and-remembered-preferences.md),
  proposed). Each bot has an **asking mode**, `balanced` by default, shown in its
  settings as "How often it asks back" with a sentence for each choice. Routes
  `GET`/`POST /api/asking` and `/api/ai/asking`, migrations `0065`, `0066`
  and `0220`, plus `0221` for photo answers. Paired devices can list a bot's
  saved answers and forget one by [RPC](docs/rpc.md) (owner direction 2027-01-01;
  [0429](docs/adr/0429-individual-remembered-answers.md), proposed).
  The bot's settings list them, with a button that forgets one on a second press
  and a page with all of them
  ([0430](docs/adr/0430-settings-pages-drawers-and-asking-back.md), proposed).
  Hiding the timer on untimed cards is separate client work.
  Not run with a real AI CLI.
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
  node", and the one viewer per node stay workspace-wide and the same for
  every bot; no engine or API change. Since the proposed
  [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) there
  is no such panel or pane and no node management in the chat.
- Account and model for this chat (owner direction, 2026-12-20: remove
  the AI account switch from the chat header and choose the account
  below the message field, accounts first, then that account's models;
  defaults in the proposed
  [0040](docs/adr/0040-account-and-model-for-this-chat.md); on wide screens
  the choice moved to a pill at the top right with the layout the owner chose
  on 2026-12-29, proposed
  [0300](docs/adr/0300-calm-floating-chat-layout.md)): in a
  direct chat (never a group chat, see group chats below) one
  model button, on phones under the message field, opens "Accounts for this chat" with
  "Default" (back to the saved settings, effort and Fast mode included),
  the signed-in accounts as "<account> · <provider>", "Sign in <account>
  again" where relevant, and "Add account"; choosing an account shows
  its models in the same popup ("Back to accounts", "Auto", the CLI's
  models), and only choosing a model changes anything. On phones, the
  model and effort labels stay readable in full, with account names in
  the picker. Effort and Fast mode stay beside the model; effort and
  Fast mode carry over only within the
  account that answers by default. A picked model is sent with
  `ChatModel.account_id` and runs on that account alone, never on the
  saved steps or a fallback; a missing, other-provider, signing-in, or
  signed-out account, or a bot with only the unbound step, fails the
  message (`unauthorized`) without reaching another account. Engines
  announce support with `Ready.chat_account_override`, and the app keeps
  a pinned message unsent for an engine without it. The choice stays in
  page memory for that conversation and ends on a reload, "Default", a
  change of the default account or provider, or removal of the picked
  account. Picking a model here does not save a setting.
- **[Context in long chats](docs/ai-engines.md#context-in-long-chats)**
  (proposed [0191](docs/adr/0191-context-compaction-in-direct-chats.md)):
  in an existing private direct chat, `/context` shows the CLI's last
  reading when available and `/compact` requests compaction. Auto Compact
  and Keep Warm are separate settings for the bot, both on by default.
  The engine prefers native compaction, can prepare a shorter context
  while idle, and can recover a lost or full provider session once before
  output or tool use. It keeps the chat log intact. When rebuilding, it
  uses a summary or excerpts, up to six recent completed exchanges in
  their original words as space allows, and open task references. This
  can use paid quota and is separate from learning. Real provider
  compaction and cache behavior are unverified. An activity line
  ([0385](docs/adr/0385-bot-waits-full-replies-and-compaction-divider.md),
  drawn as in [0398](docs/adr/0398-chat-on-a-phone-and-quiet-activity.md), proposed) marks a durable `context_compacted` event only when shortened
  context is actually applied, not when it is prepared; older messages remain
  readable.
- **[Recall notes and other chats](docs/documents.md#recall-notes-and-other-chats)**
  (the owner approved recalling other chats by default with a switch per
  bot, 2026-12-28; details drafted in proposed
  [0263](docs/adr/0263-recall-notes-and-other-chats.md)): with each turn
  in a private direct app chat, whatever started it (proposed 0336), the engine
  quotes up to four
  learned topic notes and up to four excerpts from this bot's other private
  direct chats, up to 6 KiB in all. Imported chats, the primary chat and
  archived chats are included. In groups, Discord and Slack the
  engine quotes nothing, but the bot may look itself with `/history` `recall`,
  unless the connection withholds MEMORY or USER from the sender (proposed
  0279). What was said in groups, channels, chats of connected apps, chats that
  ever had notes of their own and automatic turns is never found. **Older private
  text can so reach the AI provider without a separate request.** Turn it
  off per bot in a chat's **Context**, which also stops notices between chats
  (below). The agent can look further in those
  chats with `/history` `recall`. Automatic chat and note matches now need
  two distinct exact content terms covering at least half the retained
  query, or an exact structured identifier. Korean grammatical endings
  are supported; arbitrary substrings, broad single topics and
  embedding-only note matches are not. Explicit discovery remains broader.
  Excerpts carry safe source titles, dates and NOT-this-conversation
  begin/end markers; learned notes are identified as notes, not exact
  chat quotations (proposed 0413). Behavior with real AI providers is
  unverified.
- Bot documents (owner direction, 2026-12-20; defaults in
  the proposed
  [0031](docs/adr/0031-bot-documents-memory-and-search.md); reference in
  [docs/documents.md](docs/documents.md)): every note a bot keeps is one
  row of `croffle.documents` (no paths, no files, no memory table), with
  front matter in columns (title, summary, tags, aliases, status, JSON
  metadata) beside a Markdown body, links by document ID, versions with
  a version check on every write, and sources pointing at events. Every
  bot has SOUL and MEMORY linked through `croffle.bot_contexts`. They
  start empty unless imported. Both are given to each new direct chat
  session and refreshed in a resumed one after a change. For long
  documents the bot gets the start and can [read on with `/doc`](docs/documents.md#soul-and-memory).
  Devices use `POST /api/documents`; the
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
  Since the proposed
  [0135](docs/adr/0135-built-in-guides-read-when-needed.md) that text is a
  short core (talking with the user, where things belong, memory basics,
  safety rules); the details are in 16 built-in guides that
  the agent reads by name with `/skill` when it needs them, not counting
  `manage` and those of the channel providers
  ([docs/documents.md](docs/documents.md#built-in-guides)). Two of the 16 are
  about work rather than one feature (proposed
  [0276](docs/adr/0276-built-in-guides-for-help-and-project-checks.md)):
  `croffle-help` for questions about croffle and `verify-project` for proving
  how a user's project runs and saving that as a skill. Guides grant
  nothing and change no approval. Answers to people in Discord and Slack with
  app tools do not get the core; since the proposed
  [0151](docs/adr/0151-built-in-guides-for-discord-and-slack-answers.md) a
  short tool description names the guides there, `manage` included (proposed
  0279). Answers without app tools read no
  guides. Not run with a real AI CLI.
- Capture, Consolidation, Skill Learning, and notes for one chat
  (on 2026-12-22 the owner agreed, as a direction, to six questions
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
  model. **Skill Learning**: after 10 successful tool steps in a chat a run
  of its own may write one skill or improve its own draft. It never changes a skill
  that the user made, edited, or enabled. How the three are set is in the
  next item. None of the three writes SOUL, USER, or tasks, or reads group
  chats or tool output, nor channels except answered Discord conversations
  ([0144](docs/adr/0144-discord-learning-without-account-linking.md),
  proposed; described below). With `/thread` the agent keeps up to
  4 KiB for one direct chat only, when the user asks for that; such a chat
  is left out of automatic learning for good. Migrations `0052` to `0054`.
  Not run against a real Codex or Claude Code CLI.
- Automatic learning on by default and set per bot (owner direction,
  2026-12-22: remove the environment variables, turn everything on, and make
  it a setting per bot, also whether a learned skill starts active or
  disabled; everything else drafted in the proposed
  [0109](docs/adr/0109-automatic-learning-on-by-default-and-set-per-bot.md);
  reference in [docs/documents.md](docs/documents.md#settings)):
  `CROFFLE_IDLE_REVIEW`, `CROFFLE_SKILL_REVIEW`, and
  `CROFFLE_SKILL_REVIEW_STEPS` are gone. Under Settings → Bots → the
  bot → "Automatic learning" each bot has `memory` (Capture and
  Consolidation, also required for Dream), `dream`, `dream_hour` (0 to 23,
  default 3), `dream_zone` (IANA name, default UTC), `skills` (Skill
  Learning), `skill_steps` (3 to 100, 10 by default), and `auto_enable`.
  All switches default to on. The policy is stored as
  `bot.<id>.learning` and applied without a restart. With `auto_enable` on,
  a new learned skill is active at once, unread, also while the bot's
  "Skills" approval is Manual (owner direction, 2026-12-29: on by default;
  the rest drafted in the proposed
  [0275](docs/adr/0275-learned-and-imported-skills-on-by-default.md));
  otherwise, and for every improvement, it stays disabled.
  Nothing that already exists is enabled. While a review is off, nothing is
  sent for it, and turns from before it is on again are never sent. `GET` and
  `POST /api/ai/learning`; the AI uses `learning` and `set_learning` of
  `/manage`, if the bot has that permission. After the upgrade everything is
  on, also where a variable had
  turned it off, and Capture never reads chat from before it (migration
  `0063`). Not run against a real Codex or Claude Code CLI.
- **Dream** (direction endorsed 2026-12-26; proposed
  [0160](docs/adr/0160-nightly-dream.md) and
  [0164](docs/adr/0164-dream-evidence-and-ideas.md)): each idle bot can
  complete one review per local day, from 03:00 UTC by default, with up to
  two retries. It compares separate episodes for one speaker, even in
  one chat, with related learned notes as context. It can correct MEMORY,
  merge equivalent notes with their sources and retire old weak patterns.
  [Ideas](docs/documents.md#ideas) appear for up to 24 hours. Review them
  grouped by bot in [Inbox](README.md#inbox) → All. A device
  paired to that account can defer or dismiss one, or review and confirm
  a recurring prompt or a disabled skill draft. `/manage` covers only the
  settings. See [Dream](docs/documents.md#dream) for limits and consent.
- **Bot profile and memory browser** (user direction, 2026-12-26;
  defaults in the proposed
  [0166](docs/adr/0166-bot-profile-and-memory-browser.md)): the bot's
  picture or name in a direct chat, Profile in a new chat with just that
  bot and Settings → Bots → the bot → General → Open profile
  lead to the [same view](docs/documents.md#bot-profile).
  Edit its display name, photo, bio and personality, and the shape, color,
  personality and accessories of its drawn picture (owner direction, 2026-12-29;
  details drafted in the proposed
  [0307](docs/adr/0307-customize-a-bots-picture.md) and
  [0328](docs/adr/0328-bots-show-how-they-feel.md)). A SOUL edit in
  response to the user's own direct chat can also explicitly rename it.
  After a rename the direct-chat context includes `bot_name`, even if
  the documents are empty.
  See current Dream ideas, search memories, browse by topic, follow
  document links on a map, inspect skills and see changes over time.
  A memory can lead to a source message, not proof of a particular fact.
  Edit the text or forget it by archiving the document or clearing MEMORY
  or USER. Versions and sources stay; USER changes affect all your bots.
  Only active devices of the account have this view, not friends with
  access to a shared bot. Learning and approvals stay in Settings.
- One USER profile shared by every bot (owner direction,
  2026-12-20; defaults in the proposed
  [0060](docs/adr/0060-one-user-profile-shared-by-every-bot.md);
  reference in [docs/documents.md](docs/documents.md#user)): one USER
  document per workspace (migration `0029`, no `bot_id`, at most 8192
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
  answers in Discord and Slack get it only where turned on and for people
  the user chose, at first the user alone (proposed
  [0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md) and
  [0097](docs/adr/0097-open-defaults-and-live-context-in-channels.md)),
  and automatic learning never sees or touches it. It is "About you"
  in the bot profile, not the contact profile in Friends.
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
  that since the proposed
  [0100](docs/adr/0100-safe-details-and-elapsed-time-of-tool-steps.md)
  also says which kind of memory it was, without ID or content;
  `/doc context` gains only the fixed scope `context`, and every other
  `/doc` label, ordinary documents, search, and history included, are
  unchanged, as are approvals, `document_changed`, `ai_boundary`,
  permissions, HTTP, and the wire schema. Since the user's request of
  2026-12-22 (defaults in the proposed
  [0096](docs/adr/0096-tool-calls-always-counted-and-listed.md)) the app
  no longer hides those three labels and `/doc context`: they show, live
  or replayed, and split the reply like any other tool step, in fixed
  words that may tell the kind of memory, never with what was read or
  saved. Older `/doc edit` steps are not
  guessed to be memory. How bots speak is unchanged: they still do not
  announce routine memory work.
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
  channel tools. These are not user commands. Skills can be read
  in the bot profile and, since the proposed 0359, made, edited and enabled there.
- Scheduled reminders and prompts (asked for by the user
  on 2026-12-20 as the second phase: reminders, scheduled execution,
  and recurring routines; one shared agent tool, PostgreSQL storage,
  and no new push are drafted defaults in the proposed
  [0044](docs/adr/0044-scheduled-reminders-and-prompts.md); reference
  in [docs/documents.md](docs/documents.md#agent-tool-schedule)): the
  agent's `/schedule` tells the time (`now`) and creates, lists, and
  cancels schedules of the turn's own chat, at most 64 per chat in
  `croffle.schedules` (migration `0024`). A schedule is a reminder
  (text posted as a `reminder` event, no AI) or a prompt (a `scheduled`
  event, then a normal turn of the bot on its own model order with the
  usual tools and approvals and no `user` event), at a local time in an
  IANA zone or after a delay, once, daily, on weekdays, weekly, or at an
  interval of 1 minute or more (15 minutes until the user asked on
  2026-12-22 for less, in the proposed
  [0110](docs/adr/0110-schedules-repeat-from-every-minute.md)), or by a
  five-field cron expression (cron jobs asked for by the user on
  2026-12-22; prompts and reminders in the same chat, no shell commands,
  no field for it in the app, syntax, and mechanics drafted in the proposed
  [0120](docs/adr/0120-cron-expressions-for-schedules.md)). In manual
  mode every create waits for an approval
  showing the exact text and timing (by default it is stored at once),
  and a passed time is refused; cancel needs
  none. Every turn may create and cancel; what automatic turns create is bounded
  (proposed 0336, below). When work is over, the bot
  is told to cancel the schedules that were only for it, without being asked
  (owner direction, 2026-12-29; rules drafted in the proposed
  [0286](docs/adr/0286-cancel-reminders-of-finished-work.md), not tried
  with a real AI CLI). A worker delivers each
  occurrence at most once, a missed one once late, skipping missed
  repetitions; revoking the approving device deletes its schedules.
  One that runs in an archived chat brings the chat back into the list
  (owner direction, 2026-12-29), out of an archived folder to the top level
  without the folder's other chats (drafted in the proposed
  [0295](docs/adr/0295-schedules-bring-archived-chats-back.md)).
  A prompt may instead open a new chat for each run (owner direction,
  2026-12-30: a choice between the existing chat and a new one; `new_chat`,
  migration `0143`, and all details drafted in the proposed
  [0329](docs/adr/0329-schedules-in-a-new-chat.md), not tried with a real AI
  CLI): with the same bots and folder, one run at a time, and in the
  existing chat while fewer than 1024 places for chats are left.
  Settings → Schedules shows every schedule of the account, soonest first,
  with its last 20 runs (owner direction, 2026-12-30: a page to manage them,
  with a simple "New schedule"; drafted in the proposed
  [0330](docs/adr/0330-a-page-to-manage-schedules.md)). A paired device can
  create a prompt there, edit, pause, resume, run once now and delete, without
  the AI, through `GET` and `POST /api/schedules` (migration `0144`). From a
  Dream idea,
  a paired device can approve a new recurring prompt in the bot's
  primary direct chat, or in a new chat for each run, through
  `POST /api/ai/dreams`. The app shows
  `reminder` and `scheduled` events as its generic small event line.
- Check-back reminders and work between bots (asked for by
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
  delegate is one approval in manual mode. Recipients see their brief and
  source chat ID/safe title/date, not source history or documents beyond
  the brief; both briefs and results have explicit other-chat boundaries
  (proposed 0413). Automatic turns start handoffs only within
  limits (proposed 0336, below), and
  revoking the approving device drops what
  has not started. One worker launches every automatic turn, at most 4
  at once per workspace; the app shows the four event kinds as
  expandable plain-text entries ("Reminder", "Message from another
  bot", "Delegated task", "Task results"). Three chat designs were confirmed
  by the owner on 2026-12-31 (proposed
  [0385](docs/adr/0385-bot-waits-full-replies-and-compaction-divider.md)):
  alternative A places one quiet reply-wait line grouping targets under the
  requesting bot message; a separate full-reply action for each truncated job
  result under the reporting message opens it for reading only; applied
  compaction has a line of its own in the log.
  The app needs an upgraded engine with the paired wait and reply APIs.
- Notices between chats (owner direction, 2026-12-29: a chat's AI tells
  another chat a fact as agents do in Paseo, without being asked, also from
  scheduled turns, shown lightly and never like the user's own message;
  details drafted in the proposed
  [0278](docs/adr/0278-notices-between-chats.md); reference in
  [docs/documents.md](docs/documents.md#agent-tool-notify)). The agent's
  `/notify` lists the other chats that qualify and sends one a text of up to
  1024 bytes. The target is always a private direct app chat, the source any chat
  (proposed 0336); a group never
  receives notices (owner decision, 2026-12-29). Neither may be archived
  or have notes of its own, and recall must be on for the
  sending bot and the target's bot. This is checked at
  sending and again before the target's AI gets the text. No approval between
  chats of the same bot; "Bot handoffs" decides for another bot's chat. In a
  group the member that sends counts, not the lead. A
  notice shows at once and reaches the AI with that chat's next turn. A
  waking one starts a turn there. Model input marks the text as another
  chat's untrusted data, with source chat/title, UTC date or unknown, and
  explicit NOT-this-conversation begin/end boundaries (proposed 0413).
  A notice causes no alert or unread mark. In the app it is one faint row in the bot's lane
  that opens to the full text, and consecutive notices fold into one row
  (chosen by the owner, 2026-12-29). Nothing was run with a real AI CLI.
- Several tool calls at once, background commands, and resumed and nested
  delegation (all directed by the owner on 2026-12-29; every number and
  detail drafted in the proposed
  [0302](docs/adr/0302-parallel-tool-calls.md),
  [0303](docs/adr/0303-background-commands.md), and
  [0304](docs/adr/0304-resumed-and-nested-delegation.md)): calls of one
  reply that cannot affect each other run at the same time, not in Discord
  and Slack replies. With `/job` a bot starts a command on a node that
  goes on after its turn, for up to 24 hours or the 1 to 168
  hours the bot asks for ([0353](docs/adr/0353-background-commands-for-days.md),
  proposed), and the chat takes one
  automatic turn when it ends unread. Work between bots that an engine
  restart cut gets at most one more start, subject to the
  [restart safety checks](docs/adr/0419-engine-updates.md), and a delegated
  job may delegate parts of itself.
- Every turn with the same abilities (owner direction, 2026-12-30: unlock
  everything, on the assumption that only trusted places are processed, and let
  changes to croffle's settings happen when it is on Auto; mechanics and numbers
  drafted in the proposed
  [0336](docs/adr/0336-every-turn-has-the-same-abilities.md); risks and the
  switches that narrow it in
  [docs/security.md](docs/security.md#everyone-you-let-in-acts-as-you)): a
  schedule, a check-back, another bot, a notice, an ended command, a person or bot
  on Discord or Slack, a webhook, a connected app, a friend or shared room, and a
  guest start turns with the tools, permissions and approvals of the user's own.
  `/manage` changes run at once with the new approval category "Croffle settings"
  on Auto. What turns start without the user ends after 4 steps and 24 items,
  counted anew for each run of a repeating schedule, and turns of bots, webhooks
  and friends have an hourly cap. Not possible: secure forms where the app shows
  no chat, schedules by a guest, and `/thread` in groups. Not run with a real AI
  CLI, Discord, Slack or a friend's engine.
- Automatic approval by default, engine only (owner direction,
  2026-12-20: keep the approval system but allow everything by default
  without asking; the event shapes are drafted in the
  proposed [0046](docs/adr/0046-automatic-approval-by-default.md);
  reference in [docs/security.md](docs/security.md#approval-mode)):
  the bot's mode for each category decides whether to ask. In Auto, risky typed
  commands and `/computer` take the allowed route, the agent's risky
  node and channel calls are ordinary `ai_tool` calls, its SOUL changes
  ordinary `/doc` writes, and `/skill enable` and `/schedule create`
  take effect at once (`ai_tool` `/skill enable` or `/schedule create`
  and `result` `ok`) with an approved row bound to the turn's device
  and time; no approval event, card, or push is made, also in scheduled
  turns nobody watches. Authentication, pairing, node grants, the
  secret guard, validation, cancellation, revocation, and the scheduled
  turns' ban on schedule changes are unchanged; requests already
  pending stay pending. Independent mandatory approvals still apply.
- Approval settings per bot (owner correction, 2026-12-20: the approval
  mode must be configurable per bot, "Bot AI" becomes "Bot settings"
  with a list of bots, and choosing a bot manages its AI model order
  and detailed approvals, automatic approval staying the default;
  categories, storage, route, and layout drafted in the
  proposed [0053](docs/adr/0053-approval-settings-per-bot.md);
  reference in [docs/security.md](docs/security.md#approval-mode)):
  each bot has one policy of ten fields, all required, each `auto` or
  `manual`: `commands` (risky `/run`, `/read`, `/write`, and since the
  proposed 0303 `/job start`), `mcp` (every
  `/mcp call`, connected accounts included, and `/mcp tools` of a server
  entered as a command) and `mcp_setup` (MCP server setup, integration
  settings lookup and app account renaming),
  both split off in the proposed
  [0140](docs/adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
  `manage` (all other changes with `/manage`, 0336, proposed), `computer`
  (every `/computer`, and since the proposed
  [0079](docs/adr/0079-browser-for-bots-on-a-node.md) every `/browser`),
  `channels` (risky `/say`, `/react`), `soul`
  (SOUL `edit`, `link`), `skills` (`/skill enable`), `schedules`
  (`/schedule create`, `upgrade`), and `bots` (`/bots send`,
  `delegate`, and `/notify send` to another bot's chat, 0278, proposed). It is
  stored as `bot.<id>.approvals` through the
  settings registry with a `settings_changed` event, separate from
  `bot.<id>.ai`. Without a saved policy, all ten categories are `auto`,
  including `mcp_setup` and `manage`. Independently, without saved permissions, `manage`
  is true ([0252](docs/adr/0252-bot-access-defaults.md), proposed). This
  includes existing bots. Review both before resuming channel access:
  with app tools, anyone the bot answers in Discord or Slack can have it
  act with its full reach (proposed 0279), such as
  add a remote server and send data there without a prompt.
  A policy stored with the earlier seven fields reads `mcp` as
  its `commands` and `mcp_setup` as `manual`; one without `manage` reads that as
  `auto` only if all it stores is `auto`. The risk classifier runs
  first in both modes for
  typed commands and the agent's node and channel requests; what it
  allows runs without reading a policy, and every action that could be
  gated reads the bot's policy afresh, so a change applies to the next
  engine action, also within a running turn. Provider web tools are set
  at launch instead. Switching to Auto never releases
  a pending request. `GET /api/ai/approvals` →
  `{"bots":[{"bot_id","approvals"}]}` lists every bot's effective
  policy in ID order; `POST /api/ai/approvals` `{"bot_id","approvals"}`
  → `{"ok":true}` saves a whole policy; `GET /api/ai` and
  `POST /api/ai/settings` are unchanged. Bot settings opens on a list of
  every bot, and choosing one opens its page, titled with its name (owner
  decision, 2026-12-31;
  [0400](docs/adr/0400-choose-the-bot-first-and-quieter-settings.md)). Since
  2026-12-24 (the user asked for a simpler structure instead of more
  switches; the tabs are drafted in the proposed
  [0136](docs/adr/0136-bot-settings-by-task.md)) that page has four
  tabs: "General" with "Model order", "How often it asks back" (once "Asking"),
  "Remembered answers" and "Automatic learning"
  (proposed
  [0109](docs/adr/0109-automatic-learning-on-by-default-and-set-per-bot.md));
  "Access" with the approvals and "Manage croffle" (proposed
  [0118](docs/adr/0118-permission-to-manage-croffle-per-bot.md));
  "Channels" with what the bot may do on one chosen Discord or Slack
  connection; and "Apps" with connected accounts, connected apps, and the
  app inbox. No permission or default changed with it. Choosing Auto or
  Manual in "Approval mode" sets all ten categories for that bot. Any
  mix shows "Custom"
  ([0241](docs/adr/0241-approval-mode-for-all-nine-categories.md), proposed).
  Each category has its own choice below it ("Commands and files", "MCP tools",
  "MCP setup", "Croffle settings", "Computer use", "Channel messages", "SOUL changes", "Skills",
  "Schedules", "Bot handoffs"), each change saved at once.
  Searching "Model order" or "Approvals" opens the
  open chat's bot (else the first; not offered without bots) on the tab
  that holds it. Auth,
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
  batch). [Restart recovery](docs/adr/0419-engine-updates.md) can pick
  up queued direct messages. It never replays typed node actions or
  answers for a revoked device. A socket starting at
  cursor 0 gets the latest 100 events, up to 40 pending approvals, and
  running turns' starts plus their assignment and last image event when
  needed for notifications ([0127](docs/adr/0127-notifications-on-mac-iphone-and-web.md)),
  instead of the whole log;
  `POST /api/chat/history` returns up to 40 earlier or later events of
  one session. After the reader scrolls upward, the app prefetches within two
  view heights of the top (160–1200px), once per unchanged older edge. Delayed
  pages and dropped rows keep the visible message anchored, preserving the
  reader's motion; expensive prepends join in bounded text-cost chunks without
  the opening delay or entrance animation. Message links and search reveal the
  target window at once (proposed
  [0378](docs/adr/0378-scroll-and-navigation-without-surprises.md)). It keeps a
  bounded window of the open conversation that loads newer pages again on the
  way back down, and saves no history pages on the device. When the latest messages begin
  partway through a list of tool calls, the app loads back toward the
  question even if the view already scrolls. Calls, their screen markers
  and results, and pieces of a streaming reply have room beyond the usual
  240 events, up to 720 events in all, so the text before and after the
  calls can stay in place. If that window fits without scrolling, as with
  a long list of closed tool calls, the latest messages
  stay in view and buttons load earlier or newer messages a page at a time.
  Composer feedback sits above the field, out of the layout flow.
- Sent messages shown at once (owner direction, 2026-12-28, an exception for
  chat messages only; defaults drafted in the proposed
  [0267](docs/adr/0267-show-sent-messages-at-once.md)): a message shows in
  its chat before the engine confirms it, "Sending…" appears after a second,
  and one that failed or stayed unconfirmed after a reconnect says "Not sent"
  with "Retry", "Edit" and "Discard". A banner names the chat only while that
  chat is off screen. Nothing is resent automatically. Retry
  can run a turn twice if the engine had the message after all. Unconfirmed
  messages are in the page's memory only, so a reload loses them. Posts in
  shared rooms show at once too; if one fails, its text returns to the field.
- Steering a running reply (user request, 2026-12-20: a message sent
  during a reply should steer it, not only wait in a queue; defaults in
  the proposed [0065](docs/adr/0065-steering-a-running-reply.md)): a
  plain chat message sent over the WebSocket, still stored at once as
  its `user` event, is offered to the running turn when that turn
  answers the message directly before it in the queue, sent over the
  WebSocket from the same still active device with the same account and
  model choice (a group has none), and the message addresses exactly that bot (in a group,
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
  admitted client address and label; each authenticated `/rpc` device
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
  the list holds all direct and group chats side by side, each with
  its bots' avatars, names, title, and live state, "Pinned" ones first. A
  chat with one bot goes by the bot, and its own title follows unless it is
  "General". "Pinned" is the only heading that is not a folder. Below it,
  chats and folders stand in the user's order (owner direction, 2026-12-29;
  proposed [0300](docs/adr/0300-calm-floating-chat-layout.md)), after a thin
  line. An open folder is a card around its contents. A closed one is only
  its head, with up to three faces of the bots inside, and has no fill
  unless it holds the open chat (line and folders directed by the owner,
  2026-12-30; proposed
  [0326](docs/adr/0326-folder-heads-and-a-line-under-pinned.md)). An
  archive icon archives a chat, on mobile (narrower than 64rem, or touch)
  only "Archive" in its menu (owner direction, 2026-12-22;
  proposed [0103](docs/adr/0103-compact-mode-for-the-chat-list.md)). On touch
  screens the "…" button is gone: holding a chat or folder opens its menu and
  moving on drags it, and the ring for a bot at work is on the chat's picture
  ([0428](docs/adr/0428-chat-list-by-touch-and-a-menu-for-each-place.md), owner-directed 2027-01-01);
  "Undo" in a notice that floats at the bottom of the list, directly above
  "Settings", brings it back, and `×` only dismisses the notice (owner
  correction, 2026-12-22). A bot's
  unused "General" chat stays hidden until something happens in it,
  handoffs included but channel messages not. Optional folders hold chats
  of any bots and change nobody's context. New folders start at the top
  level; moving a folder can nest it up to eight levels deep.
  The engine keeps one manual order per account across devices. Drag
  shared rooms before or after other rooms, private chats or folders at
  any level (on touch hold and move on), or choose "Move to folder" in a chat's
  menu. Drop on the middle of a folder to
  move inside, or beside a top-level item to move back out. This changes
  no other account's list and posts nothing in the room
  ([0222](docs/adr/0222-private-order-for-shared-rooms.md) and
  [0224](docs/adr/0224-private-folders-for-shared-rooms.md), proposed). Shared
  rooms can be pinned, hidden and archived like other chats, and a new name is
  for everyone in them (proposed 0403).
  Move private chats and folders by dragging or Ctrl+X/⌘X and Ctrl+V/⌘V, and
  Alt+Up and Alt+Down reorder; there is still no Move button, menu
  item, or dialog. The line that divides "Pinned" from the other chats is
  stronger while a private chat is dragged; with nothing pinned, both appear
  only then. Dropping a private chat just above the line pins it and just
  below unpins it, without changing its folder or order (asked for by the user,
  2026-12-22). A move, pin, or unpin shows at once, without waiting for
  the engine, and the rows glide to their new places, or jump there with
  reduced motion (asked for by the user, 2026-12-22). So do archiving, its
  Undo and restoring, for chats and folders (asked for by the user,
  2026-12-31); an open chat that is archived is left at once. All of these
  are sent in the order made. When the engine refuses one, an error shows and the item
  goes back; of a move with several steps, such as unpinning and then
  changing folder, the steps already accepted stay, and only the refused
  one and those after it are taken back. When no clear answer comes
  (connection lost, 15 seconds passed, or an engine error), the item
  stays where it was dropped until the list is read again and then shows
  as the engine has it; if that read fails too, the steps without an
  answer are taken back. The error shows in both cases. "New chat" with
  no recipients opens the searchable recipient list. On mobile the private
  draft sits at the bottom of the visible screen rather than in the center.
  "To" and "Add people" both show checkboxes for friends and bots in a
  bottom sheet on phones or a dialog on desktop.
  In both New chat and Share bots, "Selected" shows just the checked
  entries for review and removal.
  "To" preselects the draft's bots. "Add people" at the end of the
  "To" row starts empty.
  Adding the first friend clears the preselected bots; check them again
  to include them in the shared chat. For a private chat, confirm one or
  more bots with "Write message". Only single-bot drafts show an account
  and model choice. In the message of one, Tab and Shift+Tab step "To"
  through the user's own bots, in the list's order and with the draft
  kept; Escape first gives Tab back to moving focus (owner direction,
  2026-12-29; details in the proposed
  [0298](docs/adr/0298-tab-changes-the-bot-of-a-new-chat.md)).
  For a private group the first selected bot leads. "To"
  starts with the open chat's bot, or all bots of an open group chat, the
  lead first and the others in the chat's order (asked for by the user,
  2026-12-22; proposed
  [0101](docs/adr/0101-new-chat-keeps-the-bots-of-the-open-group.md)),
  and without an open chat with the one bot used last; a draft that has
  text or is being sent stays as it is. A private bot group exists
  only as a conversation, not in the app or the database besides (owner
  direction, 2026-12-22): choosing the same bots again always starts a
  new, independent chat. The chat is created only when the
  first message is sent, and a failed send keeps the text; the draft
  lives in page memory. In the owner-confirmed New chat draft 08, the title
  and first line stay put while the text field grows downward and the send
  button moves down; on a phone the composer is at the bottom, right above the
  keyboard, and grows upward ([0442](docs/adr/0442-new-chat-composer-and-the-phone-keyboard.md)).
  The text field grows to at most 384px on desktop or
  352px on mobile, with earlier text-only scrolling when visible space is
  short, including above the keyboard. After the first send the existing
  chat layout and composer behavior stay unchanged (proposed
  [0377](docs/adr/0377-mentions-anywhere-and-multiline-answers.md)).
  Creating a bot ("New bot", or "Create a bot"
  while there is none) opens this draft on that page only, with just the
  new bot under "To" and the cursor in the message field; text not sent
  yet stays, and "Chats" shows no row for the bot until the first message
  is sent (asked for by the user, 2026-12-22). A failed creation, or a bot
  made on another device, does not change the open page. The account and
  model can be chosen on the setup page (0092, 0256).
  Automatic first-message naming and filing of new private bot chats share
  an account-wide switch, on by default, through `AutoOrganizeGet`/
  `AutoOrganizeSet` (`{"enabled":bool}`, setting `chats.auto_organize`).
  Off disables both, not manual Organize. The one title request can pick
  an existing folder or create a root folder with at least one related
  eligible chat, and may move earlier machine placements (owner direction,
  2027-01-01; drafted details in proposed
  [0412](docs/adr/0412-persona-aware-organize-and-automatic-filing.md),
  amending 0383/0391). It adds no helper request, but existing folder paths,
  bounded other-chat titles and bot identity hints now reach the helper's
  provider. It does not sort or overwrite manual placement. Invalid or stale
  filing leaves a valid title intact. Automatic filing records have their
  own undo IDs, exposed newest first as optional
  `ChatTreeGet.auto_organize_undo_ids`, usable for one hour with
  `ChatTreeChange` `{"op":"undo_organize","id":…}`. The latest manual undo
  survives automatic filing; changes to its result can make undo conflict.
  No automatic-undo UI is added. Settings → General keeps the existing
  combined switch (0384). No real-model verification is recorded here.
  The engine names each new chat, direct or group, in the background
  from its first message while that switch is on, once; a rename by hand always
  wins, and until it has a title the chat shows the start of its first
  message. The agent's `/chat` action is removed. "Organize" asks for a
  second press before it starts (asked for by the user, 2026-12-22):
  the first expands the button to the left to show "Organize", its icon
  staying in place, with no separate prompt or cancel button
  (owner-directed, 2026-12-24); Escape, an outside press, or blur cancels.
  A separate press runs Organize (proposed
  [0126](docs/adr/0126-chat-list-and-live-viewer-controls.md)). It files loose
  or previously machine-filed eligible chats by their titles, bounded bot
  identity hints and short excerpts of the user's messages
  ([0155](docs/adr/0155-organize-with-bounded-chat-context.md)), reusing
  saved chat topics and considering the topics of chats already in folders
  ([0176](docs/adr/0176-organize-by-chat-and-folder-topics.md), both proposed).
  Organize files into an existing folder, up to eight levels deep, only when
  the project, product or topic is clearly the same; broader groups only make
  new top-level folders
  ([0225](docs/adr/0225-organize-into-existing-subfolders.md),
  [0391](docs/adr/0391-strict-filing-and-a-folder-with-the-title.md), proposed).
  It also puts folders before
  chats once at every level, keeping pins separate. Folders keep their
  relative order. So do shared rooms and private chats together at each
  level after filing. Organize never offers shared rooms to the
  helper or files them. Undo restores the exact previous order including
  rooms, even without filing
  ([0211](docs/adr/0211-organize-folders-first.md), proposed).
  For filing it considers at most 150 eligible chats,
  "New chat" and used "General" ones included, never pinned, hidden or
  archived ones (archived ancestry included), channel-only ones, or chats
  ever placed by hand. Manual Organize may offer connected-app chats by
  safe title and bot/profile only, never their messages or derived topics;
  automatic filing excludes them. One chat is enough for an existing
  folder; a new one needs two and can group loosely similar subjects.
  The latest manual Organize can be undone for an hour; original parents
  are restored, not assumed to be the root. Undo is atomic and conflicts
  after a conflicting placement/order change, pin, hide or archive, or
  when a required current/previous folder is no longer visible. Undo checks
  exact parent IDs, not saved preexisting ancestor titles or paths.
  Chats the helper leaves out are then grouped in the
  engine into new folders by telling words their shown titles share, also when the helper is
  not connected, fails, or answers unusably; its error shows only when
  nothing changed (drafted, not owner-approved). The notice "No related
  chats found" goes away after three seconds (asked
  for by the user, 2026-12-22); every notice with "Undo" has a
  bottom progress strip that shrinks and disappears after six seconds,
  or 2.5 for an archived item (owner direction, 2026-12-29),
  pausing while hovered or focused so Undo is usable (proposed
  [0126](docs/adr/0126-chat-list-and-live-viewer-controls.md)). Both jobs use one **helper model** per workspace,
  Settings → General → Helper model (`GET`/`POST /api/ai/helper`, setting
  `ai.helper`): Automatic prefers a signed-in Codex account that offers
  Luna, then any signed-in account's default model; a chosen account is
  never replaced by another. So each new chat's opening message with the paths of
  existing folders, bounded other-chat titles and bot profiles and, for
  Organize, titles, up to 3 bot profiles and up to 3 excerpts of at most
  200 characters of each offered chat also go to the helper's account,
  which may be another provider than the bot's. Profiles contain the name
  and SOUL description/personality/instructions as untrusted data, not
  MEMORY or USER. Organize includes keywords from the user's messages
  across each eligible chat and from saved titles of recent chats directly
  in the offered folders. Migration
  `0095_organize_topics.sql` stores chat keywords for reuse. Organize excludes
  bots' replies, tool output, channel text, commands, connected apps'
  messages and text the secret guard refuses. All archived bot chats
  are listed, to restore, in Settings → Archived chats.
  Owner-requested 2026-12-31, a separate read-only engine
  [`POST /api/chat/archived`](docs/security.md) now lists archived private
  bot chats, including descendants of archived folders, with bot names,
  folder paths, creation/message/archive dates, counts and the tree's previews.
  By default it searches titles, bot names and folder paths with literal Korean
  substrings; `search_messages:true` additionally searches message text and
  returns a matching snippet. The existing latest-message preview remains
  available. It filters by bot, immediate folder, archived ancestor, kind and
  dates, and offers bounded keyset pages and sorts, including archive date in
  either direction. Hidden, channel-only, deleted and retracted records stay out.
  Migration `0179` records future archive transitions; old unknown archive
  times stay unknown. The latest known current chat/ancestor archive marker
  supplies an inherited archive date. Settings → Archived chats uses this
  discovery for its details, filters and opt-in message search (0384).
  Restoration and ordinary chat search stay unchanged; the API details are
  drafted defaults, not separately approved.
  Migration `0039_flat_chats.sql` keeps every chat, member, and history
  and flattens the folders; `0040_chat_organized.sql` stores the last
  Organize for its undo; `0048_independent_chats.sql` drops the group
  record and name behind group chats, keeping every chat, member, and
  history (one still titled "General" takes its group's name).
  `0081_organize_context.sql` lets that record hold a single chat and marks
  the chats of connected apps.
  `0217` adds prior-parent arrays and an automatic flag to existing undo
  rows, without a new table; older root-only undo rows remain readable.
- Chat-list controls and live browser choices (owner-directed, 2026-12-23;
  details in proposed
  [0126](docs/adr/0126-chat-list-and-live-viewer-controls.md)): in both
  live viewer sizes the title opens a compact bot-and-browser dropdown under
  the title over the picture; the Computer/Browser source switch is
  unchanged. The chat-list actions are Organize, New folder, and Chat list
  options; on wide screens the first two are in the last, at the foot of the
  list (proposed [0300](docs/adr/0300-calm-floating-chat-layout.md)).
  Organize requires a distinct second press.
- On wide screens the list starts with "Search chats" and round New chat and
  New bot buttons, and Back and Forward are a quiet pair at the top left of
  the chat pane. In the native Mac app the pair stands beside the window
  buttons, in a strip above the list. That strip and the empty parts of the
  chat's top row move the window. Navigation stays within the current
  workspace in this tab (proposed
  [0182](docs/adr/0182-workspace-navigation.md), its toolbar superseded by
  [0300](docs/adr/0300-calm-floating-chat-layout.md)).
  Focusing search expands a panel over the chat with unread chats,
  drafts and recent places. Typing narrows the results without changing
  the list. Narrow screens keep search in the chat list and filter it
  in place (proposed [0185](docs/adr/0185-chat-search-panel.md)).
  Both also find what messages say, through `POST /api/chat/search`: the
  user's messages, stored replies and imports of every chat in the list, and what
  anyone wrote in shared rooms (proposed 0403), not of archived chats or chats
  only a channel uses. Words match literally, also inside other words (proposed
  [0317](docs/adr/0317-search-message-contents.md)).
- Below 64rem, a bottom bar switches between Friends, Chats, Inbox and
  Settings (proposed [0200](docs/adr/0200-mobile-messenger-navigation.md)
  and [0202](docs/adr/0202-mobile-tabs-and-new-chat.md)). Only the current
  tab has a solid icon. The four main screens share a background and
  use consistent heading and list text sizes. New bot, Organize, New folder
  and Chat list options sit beside the Chats heading above search. New chat
  floats at the bottom right above the bar. Detail pages align Back
  at the top left. The bar stays on the Settings
  list and under the two-pane Settings view, but not on phone detail
  pages, conversations or new chats. When the on-screen keyboard takes
  up space, the bar gives its row to the list. It returns when the
  keyboard closes, even if search still has focus. A hardware keyboard
  alone leaves the bar visible. Each tap, including a repeat tap,
  requests native
  selection feedback in the iOS app or a short vibration where supported.
  Checking or unchecking entries in New chat or Share bots, changing
  Inbox filters and changing a chat's model, effort or Fast setting also
  request this feedback. It has not been verified on physical devices.
- Compact Mode for the chat list (approved as a feature by the user,
  2026-12-22; storage, tree field, and counting drafted in the proposed
  [0103](docs/adr/0103-compact-mode-for-the-chat-list.md)): "Chat list
  options" holds one switch, "Compact Mode". On keeps one line per
  chat; off shows larger avatars and a second line with the start of the
  latest message, without its Markdown marks, and on phones its time. The line
  never shows a command's arguments, tool steps, approvals, or channel
  messages. With no saved choice it is off at every width (owner-approved,
  2026-12-29; proposed
  [0300](docs/adr/0300-calm-floating-chat-layout.md)). `localStorage` keeps
  `croffle.compact-chats`
  (`true` or `false`) across widths and through Disconnect, never sent
  to the engine. The apps keep their own preference. A chat in
  `GET /api/chat/tree` may have `last_message` (at most 120 characters),
  used only for chats without a message among the events the app
  holds. In both views a badge counts finished replies and other devices'
  messages that came in while the chat was not being read, since the page
  was opened; per-chat counts stay in page memory and are not shared
  between devices.
  Open and closed folders show the total unread messages in the chats
  listed inside, never how many chats they hold (owner direction,
  2026-12-29; proposed [0169](docs/adr/0169-unread-messages-on-folders.md)).
  Closing or opening a folder applies at once on all of the account's
  devices and is kept (owner direction, 2026-12-31). A folder that opens to
  show the chat just opened does so on that device alone (drafted in the
  proposed
  [0399](docs/adr/0399-closed-folders-on-every-device.md)).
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
  /api/chat/tree` read and change the list for the account's devices (titles 1 to
  80 characters through the secret guard, at most 4096 chats and 1024
  folders), and each change is a `chat_tree` event without text; the app
  stores nothing about chats on the device. Archiving only hides, never
  deletes: an archived chat, or one in an archived folder, is absent
  from the list and search until it is restored or a schedule runs in it, and
  is read only when opened from Settings → Archived chats (proposed
  [0432](docs/adr/0432-archived-chats-open-read-only.md),
  [0295](docs/adr/0295-schedules-bring-archived-chats-back.md)).
  This is a view rule of the app, not access control (asked
  for by the user on 2026-12-20; defaults in the proposed
  [0057](docs/adr/0057-archived-chats-in-settings.md)). A private bot group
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
  chat shows no step for a call unless it failed. A user's prose message may
  instead name bots anywhere: `@Name`, `@#<id>`, or `@all` (exactly
  lowercase, every member, lead first; a member named `all` is reached
  by ID).
  Every addressed member answers once, in order of first mention and
  all at the same time (owner direction, 2026-12-20: `@all` and
  several mentions, with real concurrent replies; defaults in the
  proposed
  [0064](docs/adr/0064-several-group-members-answering-at-once.md)).
  An unknown or ambiguous leading mention refuses the whole message; unknown
  inline mentions are ignored for routing. Matching uses the longest exact
  case-sensitive name, with no restriction before `@`, Unicode whitespace or
  the end after it, and common trailing punctuation. A period is a boundary
  only before whitespace or the end, never a prefix of an email domain
  (proposed [0377](docs/adr/0377-mentions-anywhere-and-multiline-answers.md)).
  The full prose, including mention identities, reaches the addressed bots.
  The message is stored once, and its replies run as one batch that is the
  chat's one current reply: later messages queue until all of it ends,
  each reply fails or expires on its own, and Stop stops the whole
  batch ("Stop all replies" while several run). A typed node command
  never goes to several members. Every bot in a group, the lead and one
  mentioned alone included, always answers with its own saved default
  model: a group chat shows no account and model choice, effort control,
  or Fast mode button and nothing in their place, while the composer
  keeps its height (owner direction, 2026-12-22; defaults in the proposed
  [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md)), and the
  engine refuses a group message carrying such a choice with `invalid`.
  In the app, typing `@` at any caret position, including right after Korean
  text, lists the matching participants above the field, then "Everyone (@all)"
  (arrow keys and Enter pick one, Escape closes; IME confirmation does neither);
  each matching mention has a soft blue background in the field and messages.
  A pick keeps surrounding text and separates the mention from following
  prose. In the model's place stands at most the button
  to Settings, while no account answers the one bot addressed; with
  several, a
  typed command cannot be sent ("A command goes to one participant.
  Mention only one.", above the field); and a leading
  `@` that names no bot shows no error but cannot be sent ("No
  matching participants" when nothing matches); unknown inline `@`s remain
  text. Typed commands use only their leading mentions, never mentions in
  arguments, and inline prose never becomes a command. The original picker
  was asked for by the user on
  2026-12-20; drafted notes in the proposed
  [0047](docs/adr/0047-chat-explorer-and-group-chats.md), amended by 0377.
  A bot that alone answers a user's message may also ask other members in the
  room by starting its finished reply with their mentions (or `@all`, itself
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
  policy. Schedules made in a group are delivered there and
  run as the bot that made them; `/bots` briefs go to the target bots'
  primary chats, and the report returns to the group. In a scheduled or other
  automatic turn of a group the bot may bring others in too (proposed 0336).
  On any screen, select a private group chat's title to see all bots
  with the lead marked. **Back to chat** restores the draft and reading
  position. On phones, Back from the thread returns to Chats unless
  the conversation opened from Inbox. The screen preview starts over
  per chat. Older engines assume one session
  per bot: stop them before creating a second chat or a group chat.
- References in one-to-one chats and guests in private groups (owner
  clarification, 2026-12-31; proposed
  [0377](docs/adr/0377-mentions-anywhere-and-multiline-answers.md), amending
  [0288](docs/adr/0288-mention-any-of-your-bots-in-any-chat.md); risks in
  [docs/security.md](docs/security.md#guest-bots)): a private direct chat always
  keeps its own answering bot and model choice. Mentions are references; the
  AI gets the original words and resolved identities, including IDs and
  aliases, as data. They start no guest and disclose no chat to that bot.
  In a private group, any-position mentions may name other bots of the account
  as guests: they answer once without joining, on their own model, tools and
  approvals, but can't create schedules there (proposed 0336). The longest
  exact name wins; of equal names a bot of the chat wins, otherwise the
  mention names nobody. Unknown leading group mentions are refused; unknown
  inline ones route nothing. `@all` still means group members only and is
  literal in a direct chat. Connected apps follow the same direct/group
  distinction. Learning and recall leave guest exchanges out; historical
  direct-chat guest exchanges remain readable and can still be supplied as
  quoted catch-up data. Not tried with a real AI CLI.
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
  (on wide screens only in groups, 0300)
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
  at startup (no tool replay; see [recovery](docs/adr/0419-engine-updates.md)),
  and `unavailable` keeps its other meanings. After a
  successful build, `pnpm dev` now sends the engine `SIGUSR1` and waits:
  the engine keeps serving, answers what is pending and messages sent
  meanwhile, starts no scheduled or automatic turn, and exits once
  nothing is pending. `SIGTERM` and Ctrl-C use a separate bounded drain.
- Grouped tool steps, display only (the user asked on 2026-12-22 that
  three or more tool calls, grouped and closed since an earlier
  suggestion that day, no longer be hidden, that their number always
  show, and that reading and changing memory be easy to see among them,
  and later that day that every list start closed and be closed again on
  return to the chat; everything else drafted in the proposed
  [0073](docs/adr/0073-grouped-tool-steps.md),
  [0096](docs/adr/0096-tool-calls-always-counted-and-listed.md), and
  [0108](docs/adr/0108-tool-call-lists-closed-until-opened.md)): every
  run of tool steps, also of one or two, has a line with its count
  ("1 tool call", "3 tool calls") and a list of the steps in order below
  it, closed until the user opens it by click or keyboard, also while a
  call runs or after one failed. Only steps of one bot with
  nothing visible between them form a run: messages, date dividers,
  approvals, and any other entry end it. Memory steps count like any
  other; a `/room call` that is not shown does not. The line also tells
  whether any call is running or failed, and
  never presents a stopped, unknown, or not loaded outcome as a success.
  When the number of calls grows, it rises softly into place, and the
  line widens or narrows smoothly as a status such as "Running…" comes or
  goes; nothing moves when the group first shows or with reduced motion.
  A list stays open or closed, as the user left it, as it grows and while
  the chat stays in view. All lists are closed again when the user comes
  back from another or a new chat, from the chat list on a narrow screen,
  or from Settings, or after the app or tab was in the background; losing
  only the focus closes nothing. Approvals show also while a list is
  closed; the AI's screenshots show only inside their opened step (since
  the proposed [0154](docs/adr/0154-ai-screenshots-inside-their-tool-call.md)).
- Tool steps in plain words, display only (the user asked on 2026-12-22
  for more descriptive steps, without who ran them and without croffle's
  internal commands shown as commands that were run; everything else
  drafted in the proposed
  [0081](docs/adr/0081-tool-steps-in-plain-words.md)): computer and
  browser steps name the action ("Checking the screen…", then "Checked
  the screen" or "Couldn't check the screen"), with a general phrase for
  an unknown one. No step shows its internal command, the bot, or the
  node. A step with nothing more to read is a plain line, except where it
  has details or a time (next entry); a file, a
  message sent to a linked room, channel output (external text still
  marked untrusted), the reason of a failure, or a missing result can be
  opened.
  Approval cards, node actions typed in chat, events, and logs are
  unchanged, except as the next two entries say.
- Tool steps with their target and time (owner-directed on 2026-12-22 as a
  direction: compact rows that name the actual operation and target, a
  click for details with the time taken, and only a summary without
  original inputs and outputs in the shared log; the rest drafted in the
  proposed
  [0100](docs/adr/0100-safe-details-and-elapsed-time-of-tool-steps.md)):
  `ai_tool` texts of `/mcp tools` and `call`, of `/memory`, and of the
  browser's `open` and `new_tab` may end with a small JSON object of fixed
  fields: the service with the tool or page, the kind of memory (`soul`,
  `user`, `memory`, or `thread`), or the host name of a public site
  without a subdomain but `www`, for example
  `/mcp tools {"service":"Gmail","page":2}` (a search by `query` names no
  page and never the query). A field that is unknown or
  fails its check is left out; arguments, answers, IDs, account names, and
  the rest of an address are never added. An MCP tool that reports a
  failure of its own is logged as `MCP tool failed`, and memory steps and
  `/doc context`, now logged as `/doc context {"scope":"context"}`, log
  `ok`. The chat names these in the row, and opening it
  lists them with the status and the time between the call's two events,
  waiting included; it shows no time where that is unknown or the outcome
  cannot be matched. Calls that waited for an approval and file actions are
  as before, shell labels have details of their own (next entry), and older
  calls get no details. Every paired device sees the added names, and they
  cannot be removed from the log.
- Shell commands the AI runs on its own, kept out of the shared log (the
  owner said on 2026-12-22 that long commands are unreadable and asked
  whether secrets could be exposed; the answer is drafted, not approved,
  in the proposed
  [0088](docs/adr/0088-shell-commands-kept-out-of-the-shared-log.md)): a
  `/run` of the AI that needs no approval is logged as `ai_tool`
  `/shell <op>` (`tests`, `build`, `lint`, `status`, `diff`, `search`,
  `list`, or `command`) and a `result` `Command succeeded`, `Command
  failed`, or `Command finished`, or an `error` fault code, without the
  command, its arguments, the node, or any output. Since the owner's
  complaint of 2026-12-29 that every command reads "Ran a command" (the
  answer drafted, not approved, in the proposed
  [0285](docs/adr/0285-purpose-and-programs-of-shell-commands.md)) the label
  can also hold a small JSON object: `purpose`, one sentence that the bot
  writes as a comment line above the command and the engine removes before
  classification, approval, and dispatch; `programs`, up to four names from a
  fixed table in the engine, such as `pnpm install`; and `more` when these do
  not name every part. The purpose is the bot's claim, not proof, and can
  hold private text its checks do not recognize. The chat shows, for
  example, "Ran tests" or "Ran a command", then the purpose or else the
  programs, and hides the command and output of older steps, which stay
  general, as far as it can match them. In logs without
  `call_id`, steps that overlapped
  a command read "outcome unknown", without their results, since the app
  cannot match these. The command runs as before, and the AI gets its
  output as before. A `/run` typed by the user, one that waits for an
  approval, file actions, and the AI's own replies are stored and shown as
  before. Records from before the change are not rewritten or deleted and
  still reach paired devices. The exact command cannot be read later. Not
  tried with a real AI model.
- Built-in screen on macOS nodes (owner direction, 2026-12-20: a Mac
  node needs no VNC server; it captures the screen with ScreenCaptureKit,
  takes the user's "Take over" input as `CGEvent`s, and builds the RFB
  stream itself for the existing relay and noVNC viewer, while the AI
  agent keeps Cua Driver and the Linux VM keeps VNC; defaults in the
  proposed [0051](docs/adr/0051-built-in-screen-on-macos-nodes.md)):
  on macOS without `CROFFLE_VNC_PORT`, `croffle run` answers a
  granted screen stream from the primary display, scaled within
  1280 × 800 points (RFB 3.8, security None, Raw or Zlib, no
  clipboard), and offers `screen` when `CROFFLE_NODE_SCOPES` is unset;
  the app's Screen grant is still required. Each viewer checks Screen
  Recording silently on open and Accessibility on first takeover input;
  without Accessibility the stream ends and nothing is posted. The node
  asks only once per missing permission per run (proposed
  [0231](docs/adr/0231-mac-screen-permission-checks.md)).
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
  unless the user pairs or runs it with `--computer-use` (macOS only,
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
  `croffle-node-<version>/` with `croffle`, `CuaDriver.app`,
  `LICENSE`, and `licenses/` for one processor type, instead of the
  earlier source package. `./croffle pair --computer-use` uses the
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
  connection, not from pairing. Migration `0034` keeps both; a
  reconnect replaces the host name and never the user's name, which
  Nodes and Devices under Settings → Connections change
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
  agent-browser, `/browser` for the AI, a persistent profile per bot, a
  live view with take and return of control, provided through Docker
  Compose; and, corrected by the owner the same day, a default browser that
  is not a node, while a node may still have a browser of its own where
  Chrome is installed; the rest drafted in the proposed
  [0079](docs/adr/0079-browser-for-bots-on-a-node.md)): the service
  `browser` of `deploy/compose.browser.yaml`, also started by `pnpm dev`,
  runs `croffle-browser` with agent-browser 0.45.0 and Debian's Chromium.
  The engine reaches it over a Unix socket; nothing is paired, granted, or
  listed as a device, and `GET /api/nodes` says with the header
  `X-Croffle-Browser: 1` that it is available. `/browser` always means this
  browser. `/browser@<node>` means the browser of a real node with the
  scope `browser` (bit 8, migration `0041`), which a node set up
  by hand offers only when told to; since
  [0143](docs/adr/0143-nodes-with-everything-on-by-default.md) approving a
  node preselects it. Neither stands in for the other. The agent works on page
  elements (`snapshot`, `click` `@e1`, `fill`, and so on; more, and the page
  in each answer on Auto, since the proposed
  [0261](docs/adr/0261-browser-answers-that-show-the-page.md)) under the bot's
  "Computer use" approval, with additional access restrictions for
  [protected profiles](docs/security.md#protected-browser-profiles).
  Events record only the action's type, the node
  if one was named, in some cases the host name it was told to open
  (proposed
  [0100](docs/adr/0100-safe-details-and-elapsed-time-of-tool-steps.md)),
  and whether it worked, and since the proposed
  [0082](docs/adr/0082-one-screen-for-computer-and-browser.md) that it
  was sent (`ai_screen`). "Browser" in the switch of "Screen" shows the
  same browser through `GET /api/browser/{bot}` or
  `GET /api/nodes/{id}/browser/{bot}`, view-only until "Take control" in
  the expanded view, which makes the bot's browser actions wait until
  "Return control". The
  desktop Screen, its takeover, and Cua Driver are unchanged. Not tried
  with a real AI model or a sign-in to a real site.
- Date dividers (the user asked on 2026-12-20 for a date divider when
  the day changes in a chat; defaults in the proposed
  [0052](docs/adr/0052-date-dividers-and-event-times.md)): migration
  `0027` adds `created_at_ms` to `croffle.events`, the database clock
  in Unix milliseconds when an event is appended. Only imported
  messages take the time from the source instead
  ([0206](docs/adr/0206-import-chat-history-and-read-from-a-node.md),
  proposed). Missing dates and events from before the migration read
  0 (unknown); nothing is backfilled or guessed.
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
  16px with tighter spacing and margins. The chat header starts at 56px
  below `sm` and on touch screens below `lg`; a status that would crowd
  out the title on a phone can take another line. The chat list puts
  its actions on one row on wide,
  short phones so search results stay within reach. In a conversation,
  the log shrinks before the composer and the message field scrolls
  when it reaches its height limit. Enter still sends
  and Shift+Enter adds a line; on an iPhone or iPad Enter adds a line and only
  the button, ⌘Enter or Ctrl+Enter sends
  ([0442](docs/adr/0442-new-chat-composer-and-the-phone-keyboard.md),
  owner-directed 2027-01-01), while on Android the Return key reads "Send"; an
  Enter that only ends a composition sends nothing; on desktop Mac, one
  Enter after committing Hangul sends the message (or completes an active
  mention), without changing the phone behavior; tapping Send, Stop or "Jump
  to latest" keeps focus and the keyboard where they were. Group chats on a phone and
  direct chats on the narrowest phones put the buttons under the field.
  Image previews can sit beside the field on short screens, as can the
  model picker in landscape. Long quick-action menus scroll above the
  keyboard. On a real phone only the "New chat" screen of the native
  iPhone app has been seen with the
  keyboard open; not tried in Safari.
- MCP servers assigned to bots (owner request, 2026-12-20: register MCP
  servers in Settings and assign each to some bots or to all bots;
  everything else drafted in the proposed
  [0062](docs/adr/0062-mcp-servers-assigned-to-bots.md); reference in
  [docs/documents.md](docs/documents.md#agent-tool-mcp) and
  [docs/security.md](docs/security.md#mcp-servers)): Settings →
  Integrations → MCP servers lists the registered remote MCP servers;
  "Add server" opens the page "Add MCP server" over the list, for a
  name, an endpoint URL, and access. Access, also changed in a
  server's details (see "MCP servers and app accounts as short rows"
  below), is one list of checkboxes, "All" above the bots (next item);
  a new server starts without "All", and one with no bots is kept but
  disabled. Assignments save at once; removing asks
  first. The engine keeps them
  in the setting `mcp` (migration `0030`; at most 32, names unique,
  IDs random and never reused) behind
  `GET`/`POST /api/mcp`, with a `settings_changed` event `mcp`. The
  engine itself is the MCP client over Streamable HTTP, without
  authentication or local (stdio) servers, and the CLIs' own MCP
  configuration stays unused: the agent's `/mcp` action lists the bot's
  assigned servers (`list`), reads one's tools (`tools`), and calls a
  tool (`call`). Every call follows the bot's "MCP tools"
  approval (Auto by default; Manual shows server, URL, tool, and exact
  arguments), and the assignment, turn, and devices are checked again
  right before each request. Only public HTTPS servers connect, with
  their resolved addresses checked and pinned, unless the operator lists
  an exact private URL in `CROFFLE_MCP_ENDPOINTS`. Tool answers are
  bounded, filtered, untrusted data and never stored in events.
  Finding a tool (user report, 2026-12-22, of a bot that opened the browser
  for GitHub pull requests and then read page after page of tools; details
  drafted in the proposed
  [0111](docs/adr/0111-find-service-tools-by-query-before-the-browser.md)):
  every normal turn names the acting bot's services in a
  `<croffle-services>` block, the built-in guidance puts their tools before
  the browser and screen, and `tools` takes a `query` that answers at most
  5 matches of one server or connected account, marked `truncated` when
  some may be missing. For an account, a few general words go to Composio's
  tool catalog.
- Editing MCP servers (owner request, 2026-12-29: there is no way to edit
  one; everything else drafted in the proposed
  [0273](docs/adr/0273-edit-mcp-servers.md); usage in
  [README.md](README.md#edit-an-mcp-server), reference in
  [docs/documents.md](docs/documents.md#edit-a-server)): "Edit" in a server's
  dialog changes its name, address or command, and caller, with the checks
  for adding one; ID, place in the list, and bots stay. A new address,
  command, or caller forgets the sign-in, also one under way, and the form
  warns before that; a pure rename keeps it, and works also when the server
  can no longer be used. `POST /api/mcp` takes `update` for it, and a bot can
  ask for it through `/manage`, always with an approval, also when asked in
  Discord or Slack (proposed 0279). Calls and approvals waiting during an edit
  are refused, and the later
  of two saves wins. No migration. Not run against a real MCP server.
- One "All" checkbox for bot access (user direction, 2026-12-24: no
  confirmation for all bots, and checkboxes instead of the buttons "Selected
  bots" and "All bots"; details drafted in the proposed
  [0145](docs/adr/0145-one-all-checkbox-for-bot-access.md)): MCP servers,
  connected accounts, and nodes show "All" above one checkbox per bot. "All"
  includes bots created later; checking every bot one by one does not.
  Clearing "All" leaves no bot, and clearing one bot under it keeps the other
  current ones. Existing servers and accounts change at once, new ones when
  added, nodes with "Approve node" or "Save". Removing, disconnecting,
  withdrawing, and revoking still ask first. No engine or API change.
- OAuth sign-in for MCP servers (owner request, 2026-12-20: support
  authentication tokens for these MCP servers, based on OAuth; the
  owner's rule that no token reaches PostgreSQL stays; everything else
  drafted in the proposed
  [0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md); reference in
  [docs/security.md](docs/security.md#mcp-servers)): a registered
  server may be signed in from its details in Settings → Integrations → MCP
  servers ("Sign-in"), optionally with a public client ID and scopes,
  through the OAuth authorization code flow with PKCE `S256` in a new
  browser tab, or from the app window (next item); servers without a
  sign-in work as before. The engine
  discovers the authorization server (RFC 9728, RFC 8414, OpenID
  Connect), checks issuer and resource, registers itself as a public
  client when no client ID is given, and receives the code at
  `/api/mcp/oauth/callback` on its own `https` or loopback origin when a
  browser signs in. One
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
  of a signed-in call says so. A user report of 2026-12-24 that connecting
  Notion failed led to a failed code exchange: access tokens with characters
  such as `:` were refused. They may now be 1 to 8192 visible ASCII
  characters without spaces, like refresh tokens
  ([0140](docs/adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
  proposed). That Notion's token has such a form is inferred, and a new
  sign-in there was not tried.
- MCP sign-in from the app window (owner direction, 2026-12-24: a better
  approval card than one with a bare ID, and a local server in the app that
  passes the sign-in on; everything else drafted in the proposed
  [0134](docs/adr/0134-mcp-sign-in-from-the-app-window.md); usage in
  [README.md](README.md#sign-in-to-an-mcp-server), risks in
  [docs/security.md](docs/security.md#mcp-servers)): the card with which a
  bot asks for a sign-in shows the server's registered name and address, and
  the exact request with its ID on demand. A rebuilt **native shell** opens
  the provider's page in the system's browser (on iOS in the system's Safari
  view over the app), takes the callback on a
  one-time port of `127.0.0.1`, and passes it to the engine, which remains
  the OAuth client. So it also works with an engine on plain HTTP in the
  LAN, where that traffic stays unencrypted. Browsers sign in as before, and
  an older shell points to a browser. Not verified with a real provider or
  an installed app; on iPhone it is open whether the callback still arrives
  after an interruption, such as switching apps.
- MCP servers called by a node (owner request, 2026-12-22: choose at
  registration whether the engine or a paired node calls, so that stdio
  and local HTTP servers such as Figma's work; everything else drafted in
  the proposed
  [0099](docs/adr/0099-mcp-servers-called-from-a-node.md); setup in
  [README.md](README.md#mcp-servers-on-your-own-computer-figma-and-stdio),
  reference in [docs/documents.md](docs/documents.md#through-a-node) and
  [docs/security.md](docs/security.md#mcp-servers-through-a-node)):
  "Connect from" in "Add MCP server" picks "Engine", as before, or a node
  with the new scope `mcp` (bit 16, migration `0060`), which by itself needs
  no `shell` and since
  [0143](docs/adr/0143-nodes-with-everything-on-by-default.md) is preselected
  when a node is approved. A node calls
  HTTP servers on its loopback, other addresses its operator lists in
  `CROFFLE_NODE_MCP_ENDPOINTS`, and stdio programs, entered in the app (next
  item) or named by its operator in `CROFFLE_NODE_MCP_STDIO`; of the latter
  only the names reach the engine. Neither
  caller stands in for the other, and node entries have no OAuth sign-in.
  Assignment, approvals, and `/mcp` are unchanged. Not run against the
  real Figma app or another real MCP server.
- Stdio MCP servers entered in the app (owner request, 2026-12-22: why
  environment variables, make it possible directly on the web; everything
  else drafted in the proposed
  [0102](docs/adr/0102-stdio-commands-entered-in-the-app.md)): for a node,
  "Stdio" takes a "Command" and "Arguments", one per line, with no variable
  to set and no restart. This needs `shell` as well as `mcp`, granted and
  offered; without `shell` the form shows both fields disabled, says to
  allow Shell for the node, and adds nothing. The form offers no other way
  to choose a program (owner correction, 2026-12-22): names set up on a node
  remain for saved entries and the API, and need only `mcp`. A node now offers
  `mcp` unless `CROFFLE_NODE_SCOPES` is set without it, as the VM image
  does; it must still be granted. The node starts
  the program without a shell, only when a bot lists or calls its tools, and
  in Manual both ask, showing the exact command. The command
  must hold no secrets and is visible on every paired device, to bots only
  through a `/manage` read.
  Not run against a real MCP server.
- Optional integrations through Composio (owner approval, 2026-12-22, of
  [0070](docs/adr/0070-optional-integration-providers.md), with the
  project API key typed directly in Settings; finer details drafted;
  usage in [README.md](README.md#integrations-composio), reference in
  [docs/documents.md](docs/documents.md#connected-accounts) and
  [docs/security.md](docs/security.md#integrations)): Settings →
  Integrations → App provider takes a Composio project API key and a
  name, then signs in to apps on Composio's page in the user's browser,
  also from the native shell, which opens only Composio's key pages and
  sign-in links there; an installed shell without that command offers the
  address to open by hand
  ([0095](docs/adr/0095-composio-pages-from-the-app-window.md), proposed,
  owner-directed). Several projects and several accounts of one app fit
  side by side (at most 16 and 64), and each account has its own label and
  bots. In `/mcp` every account assigned to the acting bot has its own
  local ID. Several accounts of one app work in the same turn, including
  on a schedule, and one left after removal needs no confirmation.
  No picker, default or fallback: checking two inboxes takes two calls.
  "MCP tools" on Manual still asks for each call; on Auto a bot can now
  use all its assigned accounts without waiting. [Review assignments
  before upgrading](README.md#integrations-composio) (proposed
  [0235](docs/adr/0235-use-assigned-app-accounts-by-id.md)).
  The engine is the only client, pins each call
  to one account and one tool, and seals each API key with a key derived
  from the **engine secret key**
  ([0078](docs/adr/0078-one-engine-secret-key.md), proposed) in
  `integrations/` on the `ai-profiles` volume. The key can be entered over
  plain HTTP too, with a note in the app
  ([0084](docs/adr/0084-integration-and-channel-credentials-over-http.md),
  proposed). Every connection the project already has is listed, with the
  reason beside those that cannot be added; the others can be added
  without a new sign-in, one by one, each with its own label and bots;
  croffle checks their owner and only ever forgets them, never revokes,
  deletes, or reconnects them
  ([0091](docs/adr/0091-use-existing-composio-connections.md), proposed,
  owner-directed). A user API key (`uak_…`) instead of a project key makes
  a **Composio For You** profile, a separate kind that lists only the
  person's own connections in the organization they choose, with no
  exchange between the kinds
  ([0094](docs/adr/0094-composio-for-you-connections.md), proposed,
  owner-directed). Migrations `0035`, `0037`, and `0055` hold metadata
  only. Without a profile nothing is contacted.
  Written from Composio's documentation and not run against a real
  project or account; stage 1 of the ADR (showing isolation with two real
  accounts) is outstanding.
- MCP servers and app accounts as short rows (user reports, 2026-12-24: on
  mobile these pages and the approval of an MCP request only grow
  downwards, and in a wide window opening a server inside the list looks
  bad too; the layout below is drafted, not owner-approved): each MCP
  server at every width, and each app account in windows narrower than
  48rem, where Settings shows one page at a time, is one compact row, a
  single button with its name, its address or identity, its bot access, and
  its status or any problem. It opens the details on a page over the list
  (since [0430](docs/adr/0430-settings-pages-drawers-and-asking-back.md)), with "Bot access", "Sign-in" (servers the
  engine calls), and "Edit". "More actions" (⋯) in its header holds
  "Remove" (servers and imported accounts), "Disconnect", or "Forget" (other
  accounts), which still ask first.
  The page addresses are the same, and one Back returns to the list, also
  after changing between the parts; closing does the same, and Back
  does not open a closed page again, "Add MCP server" included. The exact
  request of a card with which a bot asks to change croffle, an MCP sign-in
  included, opens in a drawer there, before and after the decision; the
  sign-in card there has "Deny", "Approve", and an icon for the request.
  Wider windows keep opening app accounts and these requests in place. No
  API, permission, or approval change. Not checked on a real phone.
- Channel connections (owner direction, 2026-12-22: one Discord or Slack
  bot is one croffle bot and receives for it, other bots may post through
  it when allowed, platform actions are internal agent commands taught by
  a skill, webhooks are one-off channels, answering rules are easy to set
  per provider, and a bot can write first; everything else drafted in the
  proposed [0076](docs/adr/0076-channel-connections-owned-by-one-bot.md);
  setup and reference in [docs/channels.md](docs/channels.md), risks in
  [docs/security.md](docs/security.md#channel-connections)): Settings →
  Connections → Channels holds any number of Discord and Slack bots   and incoming and outgoing webhooks, each with one owner bot, its allowed
  rooms and people, and send and react grants for other bots. The current
  owner alone can read retained messages with `recent`, without a grant.
  What a new connection starts with is described below. Rules, per connection or per
  room, set what triggers an answer (mention, reply, keywords, or every
  message), where it goes (same place, thread, or channel), and how long a conversation
  continues without a new mention; a tester shows what a message would do
  without sending. An outside message gets one AI run of its own
  on the connection's own instructions, and the engine posts the answer. For
  people, other bots and webhooks alike it has the bot's app tools, SOUL,
  MEMORY, and USER unless turned off
  ([0129](docs/adr/0129-open-memory-and-full-context-by-default.md) and
  [0336](docs/adr/0336-every-turn-has-the-same-abilities.md), proposed).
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
  steps described below or the status "입력 중…", and Slack outside threads
  a message "입력 중…" that the answer replaces. No `channel` event, old or
  new, of a connection, a webhook, or a linked room is sent to the app, and
  chats made only for a channel (`channel_only`, migration `0050`) are not
  listed. The engine keeps all of it for answers in context and `recent`.
  So the results of incoming webhooks, and answers that failed or were held
  back, are visible nowhere. What the user starts in the app, tool steps
  included, stays visible.
- Memory in channel answers, and changing the answering bot (owner
  direction, 2026-12-22: a bot connected to a channel has to be able to
  read the owner's memory, and the bot that receives a channel's events
  has to be changeable; the rest drafted in the proposed
  [0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)):
  for Discord and Slack, two switches, separate for
  each room with its own rules, give an answer the answering bot's MEMORY
  and the USER profile. They were off by default at first and are on since
  the proposed
  [0129](docs/adr/0129-open-memory-and-full-context-by-default.md), for
  everyone the bot answers or only for people listed by ID.
  Whoever reads the conversation can learn what they say; the app
  warns of that. Discord, Slack, and incoming webhook connections can be
  given to another bot without entering secrets again. That keeps grants,
  rooms, people, and rules, both switches and whom they are for included
  (since the proposed
  [0144](docs/adr/0144-discord-learning-without-account-linking.md); before,
  it turned them off), turns "Read platform history" off, ends
  running conversations, removes the messages kept for quoting, and drops
  waiting messages and events. No migration. Not run against real Discord
  or Slack.
- Open defaults and live context in Discord and Slack (owner direction,
  2026-12-22: the defaults were too closed, all channels and all users as
  a switch, and a bot noticing what else happens in the channel while it
  works; the rest drafted in the proposed
  [0097](docs/adr/0097-open-defaults-and-live-context-in-channels.md)):
  a new connection answers mentions, replies, and direct messages of
  everyone in every channel its platform bot can use, except blocked
  channels, people, and Discord roles, or only listed ones when a switch
  is off. An empty list still means nobody. Answers have no limit at first;
  one can be set per person and in total, as a number of messages in a number
  of minutes, and the answering bot of a new connection may send and react on
  its own (owner direction, 2026-12-30, in the proposed
  [0332](docs/adr/0332-channel-send-and-limit-defaults.md); existing
  connections keep theirs). Up to 30 earlier messages count as context, those
  that start nothing for an hour, and so do messages of other bots and
  platform webhooks and edits; none of these starts an answer, except a
  bot's direct mention where that is turned on. If something arrives while
  an answer is written, the engine writes it anew, at most once, and posts
  only the last one.
  Since the proposed
  [0129](docs/adr/0129-open-memory-and-full-context-by-default.md) MEMORY,
  USER, and the bot's app tools are on for everyone it answers; confirming
  one's own account is gone (next item). Migrations `0057`, `0059`, and
  `0074`. Not run against real Discord or Slack.
- Learning from Discord, and no account linking (owner direction, 2026-12-24:
  remove the verification of the user's channel account and the restrictions
  around it, let the AI judge by default who is speaking and what to remember,
  let Discord conversations take part in automatic learning, and add no new
  restrictions; the rest drafted in the proposed
  [0144](docs/adr/0144-discord-learning-without-account-linking.md); usage in
  [docs/channels.md](docs/channels.md#what-the-bot-learns-from-discord), risks
  in [docs/security.md](docs/security.md#channel-connections)): an answer gets
  the sender's platform ID and, in Discord, the display name as context, which
  prove and permit nothing. A person's message in Discord that was answered,
  in a server or directly, counts for Capture, Dream and Skill Learning under
  the bot's own "Automatic learning" switches, for Capture and Dream only where the
  connection allowed MEMORY for that person. Notes about people carry their
  Discord ID and are not kept apart by person or place, so something said in a
  direct message can come up elsewhere. Slack, messages only read along,
  failed answers, other bots, webhooks, and exchanges from before are left
  out. Settings on "Only me" became a list with the once linked account or
  nobody (migration `0079`); `0080` adds `croffle.discord_turns`. The messages
  stay out of the app. Not run against real Discord or a real AI CLI.
- Progress in Slack threads, and Discord threads opened first (owner
  direction, 2026-12-22: Slack's agent features show what is happening
  while the bot works and uses a tool, and a new Discord thread is opened
  when the message arrives, with typing and answer in it; the rest drafted
  in the proposed
  [0106](docs/adr/0106-progress-in-slack-and-early-threads-in-discord.md)):
  while the bot answers a person in a Slack thread, the engine sets the
  agent session to working and, if it takes longer, streams a plan of fixed
  Korean steps without any content; the finished answer is added once, after
  its checks. If the Slack app is subscribed to `agent_session_stopped`, the
  engine takes a stop only from the person who asked. If Slack closed the
  stream without such a stop, the answer is posted once as an ordinary
  message. Where Slack refuses the session, the status or
  message "입력 중…" is used. With "Keep up while answering" on, the AI
  answering a person in Slack may read the same, already allowed
  conversation again, at most twice, through the
  parameterless `/channel-context`. On Discord the thread is
  opened before typing and the AI, also with typing off; if that fails, there
  is no answer. "Show the bot typing" covers the progress; there is no new
  setting, scope, or migration, and the user declares the Slack app as an
  agent and adds the event by hand. Not run against real Discord or Slack.
- Older messages in Discord and Slack (owner direction, 2026-12-22: the AI
  reads earlier messages, those from before the connection included, with
  the commands `history`, `thread`, `message`, `around`, and `search`; the
  rest drafted in the proposed
  [0115](docs/adr/0115-read-older-discord-and-slack-messages.md)): they are
  internal operations of `/discord` and `/slack` that ask the platform when
  the AI calls them, page by page, and store or log nothing of the result.
  `search` filters one page at a time. Two permissions, independent of each
  other: the rule "Read platform history" lets an answer to a person read its
  own channel, thread, or direct messages, at most four times, what everyone
  else wrote in that channel included; the grant "Read
  history" lets a bot in the app, and since the proposed 0279 also in an answer
  that names a channel, read the allowed channels, never direct
  messages. Both are on for a new connection, the grant for its answering bot
  only (owner direction, 2026-12-23: on by default; the rest drafted in the
  proposed
  [0122](docs/adr/0122-older-messages-readable-in-new-connections.md)).
  Existing connections keep their settings, and a field missing in the
  engine means off. Messages of people who may not use the bot are left out, and
  those of other bots and webhooks unless the bot reads them. No migration,
  no extra scope for reading a known Slack channel unless the app can also
  read group direct messages. Not run against real Discord or Slack.
- Finding Discord and Slack channels from the app (proposed
  [0125](docs/adr/0125-find-discord-and-slack-channels.md)): the agent can
  look for a question and its answer without first asking for an ID.
  `channels` keeps the configured choices, adds hints from retained activity
  for the answering bot or platform-history bot posts, and with **Read
  history** looks up names on one connection at a time. The list can be incomplete. A parent message from
  the platform can point to a thread to read separately. No new access
  for replies to outside messages. [Slack setup](docs/channels.md#slack)
  includes separate scopes for listing channels. No migration or UI change;
  not run against real Discord or Slack.
- Discord and Slack messages with the permissions of the app (owner direction,
  2026-12-29: talking to any of the bots on Slack or Discord opens every
  permission, as if the owner were talking to the bot, by croffle's existing
  permission system; everything else drafted in the proposed
  [0279](docs/adr/0279-channel-messages-with-the-apps-permissions.md); usage in
  [docs/channels.md](docs/channels.md#what-people-can-have-the-bot-do), risks in
  [docs/security.md](docs/security.md#people-in-channels)): in an answer to a
  person on a managed connection with app tools on, the bot may do what it may
  do for the user in a private direct chat. That includes other channels under
  its grants, every `/manage` operation, provider web search, protected
  browsers, sign-ins that need no form, `/friends`, and `/history` `recall`
  where MEMORY and USER are not withheld from the sender. Approvals, grants,
  Access lists, rate limits, "Manage croffle" and Vault rules decide, without
  a new switch or migration. **Everyone the Access tab lets in has this reach,
  and on Auto, the default, nobody is asked.** An approval waits under "Channel
  approvals", with one fixed notice per answer in the conversation. Since the
  proposed 0336 other bots and webhooks that get an answer have the same reach,
  with an hourly cap. Secure forms and `/room` need the app's chat, and later results of `/schedule` and `/bots`
  are not posted by themselves. Not run against real Discord, Slack, an AI CLI
  or a provider.
- Connected apps (owner direction, 2026-12-22: AI apps outside croffle
  talk to a bot, sign in through OAuth instead of a pairing token, and
  use exactly one address, `/mcp`, with the bot chosen while approving;
  the bot answers them from what it already knows, without notes written
  a second time, and exactly as in an ordinary conversation with it;
  everything else drafted in the proposed
  [0077](docs/adr/0077-external-ai-apps-connect-to-a-bot.md),
  [0093](docs/adr/0093-connected-apps-read-the-bots-live-knowledge.md),
  and [0098](docs/adr/0098-connected-apps-chat-with-the-bot.md);
  usage in
  [README.md](README.md#connected-apps-other-ai-apps-talking-to-a-bot),
  risks in [docs/security.md](docs/security.md#connected-apps)): the
  engine is an MCP server and its own OAuth authorization server. An app
  given `<engine origin>/mcp` opens croffle's consent screen, where a
  paired device picks one bot and the permissions. That bot is fixed for
  the connection; connecting again is the way to change it. The app can
  then, as permitted, send messages, read those sent to it, chat with the
  bot, submit information, search what the bot knows, and request tasks
  and read their results. With `questions:ask`, its questions are messages
  in an ordinary direct chat of the bot, one per connection, titled
  "MCP ·" and the app's name and visible in Chats: with SOUL, USER, MEMORY,
  the conversation so far, skills, tasks, documents, automatic learning,
  tools and the bot's approval settings, so actions run without asking
  where they do for the user, `/manage` and `/friends` included (0336,
  proposed). That permission starts unchecked and
  is accepted only with an explicit `enable_chat`; migration `0058` turned
  it off for connections made before. `knowledge:read` is for direct
  searches only and does not limit the chat: `search_knowledge` finds the
  bot's current MEMORY and its knowledge documents, and
  no tasks, skills, archived documents, or other bots. Migration `0056`
  turned it off for connections made before, when it covered notes only.
  The user can turn both on again. Messages, information, and
  tasks wait for the user under Settings → Bots → the bot → "Apps"
  → "App inbox" and never run or change anything by themselves. That tab also
  shows the address, narrows permissions, and disconnects. Directed by the
  user the same day: no separate profile or published notes, first in
  Settings (proposed
  [0112](docs/adr/0112-no-profile-or-notes-for-connected-apps-in-settings.md))
  and then in the engine (proposed
  [0119](docs/adr/0119-no-separate-profile-or-notes-for-connected-apps.md)):
  `get_profile`, open to every connection, returns only the bot's real name.
  Migration `0068` turns each published note into an ordinary document of the
  same bot and drops the stored profiles; older engines must be stopped first.
  Works over `https`, or over
  plain HTTP only straight to an engine on the same computer, so the Compose
  stack needs `deploy/compose.https.yaml` for localhost TLS or
  `deploy/compose.public.yaml` for its public domain. An app's sign-in returns
  to a registered `https` address or to `http` on `localhost` or a loopback IP address;
  only with a loopback IP address may the port differ from the registered
  one, and custom URL schemes are not supported. Migrations `0046`,
  `0047`, `0056`, `0058`, and `0068`. Not run against a real AI app.
- The AI using croffle's own features (owner direction, 2026-12-22: the AI
  has to be able to use every feature directly, such as registering MCP
  servers and setting up Slack and Discord; everything else drafted in the
  proposed [0104](docs/adr/0104-the-ai-manages-croffle-itself.md); operations
  and examples in [docs/documents.md](docs/documents.md#agent-tool-manage),
  risks in [docs/security.md](docs/security.md#the-ai-managing-croffle)):
  through the agent's `/manage`, a bot manages bots, chats, nodes, devices,
  AI accounts, model orders, approvals, automatic learning, MCP servers, app
  accounts, channels, and connected apps, and changes the look or the open
  page of the app, with the same engine code as the app and a fixed list of
  operations. Only a bot with the permission "Manage croffle" may (Settings →
  Bots → the bot → "Access"; a permission setting directed by
  the owner the same day, the rest drafted in the proposed
  [0118](docs/adr/0118-permission-to-manage-croffle-per-bot.md)): now on
  unless disabled by a paired device, never changed by the AI, and
  in every turn, whatever started it (proposed 0336). `GET`/`POST /api/ai/permissions` read and store it as
  `bot.<id>.permissions`; turning it off ends the bot's waiting requests.
  Lookups need only the permission, in the app and from Discord or Slack
  (owner directions, 2026-12-29 for the bot list and 2026-12-30 for cards like
  "Read the channels"; that it covers every lookup is drafted in the proposed
  [0331](docs/adr/0331-lookups-without-a-card.md)). A change runs at once with
  "Croffle settings" on Auto (owner direction, 2026-12-30, proposed 0336); on
  Manual it waits for one approval on an active paired device. Tokens, API keys, and codes are
  typed in the approval card, never in the chat, and sign-in links and codes
  appear only on the approving device. Signing in and consenting at a
  provider, pairing a device, and approving stay with a person. The event log
  holds `/manage <op>`, for a change on Auto also what was changed, and `ok` or a
  fault code. No migration. Not run
  with a real AI CLI or against real Discord, Slack, Composio, or MCP
  servers.
- MCP setup without a card, and from Discord and Slack (user direction,
  2026-12-24: a confirmation has to be a choice in the approval settings, and
  connecting has to work from Discord too, without a custom UI there; the
  rest drafted in the proposed
  [0140](docs/adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md);
  usage in [docs/channels.md](docs/channels.md#connect-an-mcp-server-from-the-channel),
  risks in [docs/security.md](docs/security.md#mcp-setup-without-a-card)):
  "MCP setup" on Auto (the default) lets a bot with
  "Manage croffle" read the MCP servers and their sign-in status, add one by
  URL, and choose the bots of one that the engine calls, without an approval.
  Auto also covers the `integrations`
  settings snapshot and `change_integrations` `rename`, with the device's
  settings access, not limited to accounts assigned for tool use
  ([0235](docs/adr/0235-use-assigned-app-accounts-by-id.md), proposed), and
  looking up apps and existing connections at Composio (proposed 0331).
  Manual asks for each. Account assignment, removal, credentials and
  sign-in stay outside Auto. For MCP servers,
  editing, removing, anything on a node, and disconnecting still ask, and the
  user always starts a sign-in with the button on its card. An allowed person in
  Discord or Slack can ask in plain words for the same (0140 allowed two
  requests, the proposed 0279 allows all); that needs app tools and "Manage
  croffle", and what asks waits under "Channel approvals". A server added
  without naming bots is for the answering bot alone. What Auto covers
  skips the approval for everyone the bot answers there
  ([0144](docs/adr/0144-discord-learning-without-account-linking.md),
  proposed). While a request waits, one fixed notice in the
  conversation says that it needs an OK in the app. No link, code, or token
  goes to the bot or the channel. No migration. Not run with a real AI CLI,
  Discord, Slack, or MCP server.
- The AI continuing after an MCP sign-in (user direction, 2026-12-24: the AI
  is told of a successful sign-in and goes on by itself; the rest drafted in
  the proposed
  [0142](docs/adr/0142-the-ai-continues-after-an-mcp-sign-in.md)): the
  `/manage` request with which a bot starts a sign-in, in the app or from
  Discord or Slack, waits for exactly that sign-in. The user has 10 minutes
  to come back from the provider, and saving can take a minute more. It then
  answers `{"status":"connected"}`, or `unavailable` or `conflict` when the
  sign-in failed or was cancelled, and the same reply goes on with the task.
  The approving device gets the provider's page at once, as before. A stopped
  reply is not resumed, and a sign-in started in Settings tells no bot. No
  migration. Not run with a real AI CLI, provider, Discord, or Slack.
- **[Inbox](README.md#inbox)** (proposed
  [0172](docs/adr/0172-personal-inbox.md)) is personal to a local account,
  separate from App inbox and the unread message counts in Chats. It
  groups recent replies by conversation, shows seven days of activity
  and keeps pending items first even when read. On wide screens and phones,
  the bell counts pending items or, if none, unread Inbox items. It hides
  zero and shows **99+** from 99 up (proposed
  [0218](docs/adr/0218-inbox-bell-count.md)). Read marks sync across
  that account's devices. A focused conversation counts as read; Inbox
  itself does not mark the list read. Neither view needs alerts enabled.
  From 64rem it takes the chat list's place in the rail, at least 22rem wide,
  and an item's chat opens beside it with its message field (chosen by the
  owner from rendered variants, 2026-12-30; proposed
  [0327](docs/adr/0327-the-inbox-beside-the-chat.md)). The history entry
  remembers that a chat was opened from Inbox, so Back, Forward and a reload
  keep both; the arrow, the bell and the search shortcut bring back the chat
  list as it was. Rows name who wrote, the chat and the unread number. Simple
  questions, friend requests, failures and approvals whose complete action
  the feed gives (`action`, at most 2000 characters) can be settled in the
  list; `/manage` requests and the rest only open.
  Unread only sits beside the Inbox title and filters any view.
  Coming back from a conversation keeps the view and Unread only setting.
  In All with Unread only off, Ideas sit between Needs attention and
  recent activity, without alerts, badges, read marks or pending counts.
  Above Pinned, the chat list previews only a pending approval or bot
  question: the newest unread one, otherwise
  the newest still pending (proposed
  [0184](docs/adr/0184-inbox-ideas-and-chat-blockers.md)).
- **Read chats on every device** (owner direction, 2026-12-29; details drafted
  in proposed [0287](docs/adr/0287-chats-read-on-one-device-are-read-on-all.md)):
  reading a chat or shared room on one device clears its unread count in the
  chat lists, folders and running app icons of the account's other devices.
  Other members of a shared room see up to which post someone has read (proposed
  0403). A new page still starts at zero, and a closed app keeps its icon count
  and alerts until it is opened.
  Update the engine first; an older web page just doesn't share. Not tried on
  a real iPhone and Mac.
- Notifications (owner direction, 2026-12-23; proposed
  [0127](docs/adr/0127-notifications-on-mac-iphone-and-web.md),
  [0130](docs/adr/0130-notification-previews-and-opening-the-chat.md) and
  [0131](docs/adr/0131-automatic-notification-previews.md); quick actions,
  user direction, 2026-12-24, proposed
  [0139](docs/adr/0139-notification-quick-actions.md)):
  Settings → Notifications → "Notify this device" is off by
  default per paired device. Only turning it on can request system
  permission; a denial points to system or site settings and a retry.
  Under 0172, a new opt-in starts with important activity only. Ordinary
  and scheduled replies are separate choices, both on for upgrades of
  opted-in devices. New posts in friend and group chats alert whatever the
  categories are. A chat can follow the default, always alert or be
  muted. Suppress alerts for the focused chat and all alerts while Inbox
  has focus on that device. Important activity includes mentions, friend
  requests, shared bot requests and offers, failures needing attention,
  a waiting question
  ([0116](docs/adr/0116-the-ai-asks-the-user-with-ask.md)) and since the proposed
  [0140](docs/adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  a waiting approval of any turn, not for reminders themselves, nor otherwise
  for bot assignments or channel conversations. Values that a bot sent from
  Vault or a secure form only show in Inbox (proposed
  [0322](docs/adr/0322-no-alerts-for-sent-private-values.md)), and only with
  workspace security notices enabled.
  - **Workspace security notices** (owner-directed 2026-12-31, default OFF;
    API and retention details drafted in proposed
    [0382](docs/adr/0382-security-notifications.md)): active-device
    `GET`/`POST /api/notifications/security`, `{"enabled":bool}`, controls
    Vault use rows and their unread bell contribution, not audit activity,
    approvals, requests or failures. Successful `/secrets` reads made while
    enabled also get the existing Vault kind and can alert under Important
    activity; sent values still never alert. Off-time uses get no notice.
    Earlier opted-in rows and their read marks return on re-enable within
    retention, but never alert again; repeated choices are idempotent.
    Migration `0177`. Settings → Notifications exposes this account-wide
    choice as the security-key-read alert (0384).
    Not verified with real AI models, providers, push services or devices.
  - **Test notification** (owner decision, 2026-12-31; details drafted in
    proposed [0393](docs/adr/0393-send-a-real-test-notification.md)):
    Settings → Notifications sends one real push to the calling device through
    its stored registration, whatever its alert choices, and says why one was
    not sent. "Sent" means the push service took it, not that it was shown.
    An open phone app drops pushes, so the engine waits 8 seconds; who stays
    sees it in the app, who left learns the result on return (0411). At most
    one every 30 seconds per device. A Mac or Windows app and an HTTP tab show
    the test themselves. Not tried on real devices.
  - **Alerts in an open phone app** (owner directions, 2027-01-01; details
    drafted in proposed
    [0411](docs/adr/0411-alerts-in-an-open-phone-app.md)): the iPhone and
    Android apps show what comes in with the notice of an open tab, except for
    the chat on screen. The view of a phone that keeps its chat quiet ends with
    its connection, so a reply after going to the home screen is pushed.
    Not tried on real devices.
  - **Phone after the computer** (owner direction, 2026-12-29; details
    drafted in proposed
    [0308](docs/adr/0308-hold-phone-alerts-while-using-a-computer.md)):
    phone alerts wait while a computer that alerts for them is in use, and
    go out after 1, 3, 5 or 10 minutes without input there (one setting per
    workspace, `phone_after`, 3 by default). Input in the chat or in Inbox
    on any device after the event confirms an alert, which then never
    reaches the phone; a read mark does not. Replies come as one alert per
    chat; questions and approvals wait too, but stay separate. Holds are in
    the database for at most 24 hours (migration `0136`). A browser sees
    only input in its own page; the Mac and Windows apps tell the page of
    input anywhere with the event `croffle-input`. Phones register with
    `push_only`, browsers on them too. Bot pictures in notifications are
    later work. Not tried on real devices.
  - **App icons** (proposed [0170](docs/adr/0170-unread-messages-on-app-icons.md)):
    on iOS, Android and macOS, with notifications enabled and system
    permission, the badge uses the unread total for accessible, unarchived
    direct chats, group chats and shared rooms. While the page sleeps or
    is closed, delivered authenticated reply pushes can increase the
    estimate. On resume the page replaces it; a new page starts at zero.
    Android 8 or later requires an active “Unread messages” notification
    and may show only a dot. Older Android versions have alerts only.
    Real-device badge behavior is unverified.
  - An approval alert says "Approval needed" and names the bot, never the
    action, and only leads to the request: to its chat, or for one from
    Discord or Slack to "Channel approvals" (session `0`; the hidden chat's
    number stays in the engine). It cannot approve, deny, or reply. The
    gateway still sees the kind `answer_needed`. Mac and iPhone apps have to
    be rebuilt for the label and for channel approvals.
  - Previews are automatic, including on existing devices that previously
    hid them. There is no separate switch. The engine names the bot, adds
    the group chat title where applicable and marks scheduled replies or
    waiting questions. It takes the start of the reply or first question
    as plain text without Markdown (up to 120 Unicode scalar values, no AI).
    The lock screen and notification history can show it. Clicking opens
    the chat only for the matching pairing. Paired
    `GET /api/notifications/binding` returns just the non-secret
    **notification binding** as `{"binding":"<BINDING>"}`.
  - **Quick actions.** A Mac alert (local or authenticated Apple push) and
    the notice in an HTTP tab take a reply inline, or the answer to a card
    with one simple question that fits in the alert together with the card's
    title: text or Yes / No, in the tab also one choice of up to 5. Other
    questions open the chat. Web Push offers only "Open chat" and "Dismiss"
    where the browser supports actions; iPhone alerts open the chat as
    before. "Answer needed" or "Scheduled" stands above the name on Mac and
    in the tab. The engine marks qualifying questions with an optional
    `question` (request ID and mode) and scheduled replies with `scheduled`.
    The page checks the pairing before sending, answers only that exact open
    question, never turns an answer into a message or an approval, and does
    not retry. No new route, permission or gateway change.
  - The running, connected Windows app can show local notifications
    and the live unread total on the taskbar, including while in the
    tray. A click opens the matching chat, Inbox or approval on the
    paired device. No push, quick actions or background estimate.
  - A running, connected Mac app bundle shows local macOS alerts. Without
    a signed push entitlement or a gateway in both the engine and the app,
    the choice is local only; setting up push later does not enable it
    until the user turns the switch off and back
    on. An HTTP browser tab (including localhost) shows only in-page
    notices, never system alerts. Both use new WebSocket events, not replay,
    and ask for the alert by cursor at `POST /api/notifications/preview`.
  - On iPhone and for a closed Mac app, Apple push through the separate
    **notification gateway** of
    [0107](docs/adr/0107-phone-notifications-without-an-account.md), without
    an OLLO account. The engine and signed app build need the same
    `CROFFLE_GATEWAY_URL`. The `pnpm dev` and Dokploy engines default to
    `https://gw.croffle.app` when the variable is unset. An explicit empty
    value disables gateway sends. A timely event acknowledgment
    suppresses duplicate push on Mac. Phones register for push even if
    connected (`push_only`). `GET`/`POST /api/notifications`, migrations
    `0061` and `0071`. The gateway keeps no device address in its database:
    the encrypted **send token** carries it
    ([0121](docs/adr/0121-send-tokens-that-carry-the-phones-address.md)).
    A registration ends after 90 days; the app renews it when opened after
    30 and revokes the earlier one.
    For Apple push with an updated gateway, the engine encrypts the
    destination and preview for the app. The signed Notification
    Service Extension opens it with a key shared in the Keychain on iPhone
    and in an App Group file on Mac
    ([0150](docs/adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md),
    proposed); the app checks
    it again on a tap. All iOS and macOS push builds automatically share
    the **preview key** with the paired engine over HTTPS, trusted loopback
    or HTTP on any private IP and port (proposed
    [0197](docs/adr/0197-apple-previews-on-private-ips.md)). HTTP exposes
    the key and chat to interception. Without a key, push stays
    generic with no chat destination. An unavailable
    extension or a legacy payload without text also leaves a generic alert.
  - The [Android app](README.md#android) uses that same gateway, proof,
    send tokens and registration lifetime with Firebase
    Cloud Messaging (FCM). Data messages carry a registration proof or an
    alert with an optional encrypted preview. The app handles token changes,
    checks permission and the local registration before showing an alert,
    and opens a chat only for a verified target on the current pairing.
    No inline replies. The gateway and Firebase project are external.
  - HTTPS browsers use **Web Push** directly from the engine, independently
    of that gateway and WebSocket acknowledgments. A service worker shows
    the alert and passes a click to the same origin; the app checks the
    binding before opening the chat. Paired
    `GET`/`POST /api/notifications/web`, migration `0072`; the engine
    encrypts subscriptions and derives its signing identity from the
    **engine secret key**. Safari requires an operator contact in
    `CROFFLE_WEB_PUSH_SUBJECT`. Revocation ends sends to that device.
- Server choice in the iOS and macOS app (approved by the owner as a
  direction, 2026-12-22; details in the proposed
  [0114](docs/adr/0114-choose-the-server-in-the-iphone-and-mac-app.md)): a
  **setup screen** inside the app asks for the engine's address on first
  use, checks it, and opens it. The same field pairs the app (owner direction,
  2026-12-24; details in the proposed
  [0152](docs/adr/0152-pair-with-the-server-address.md)): the user pastes the
  full pairing link once, and there is no separate step for a token. The
  address alone works only for a server the app is already paired with; else
  the screen asks for the full link. It also returns when the link is refused or
  the key is gone. The token is never saved, and a stored key is replaced only with
  consent. On later launches the app opens
  the valid saved origin directly, without the setup screen or separate
  checks of `/healthz` and `/` (proposed
  [0124](docs/adr/0124-open-the-saved-server-directly.md)). While opening
  the saved server, the Mac and Windows apps show the chat background for that server's
  saved theme (System by default). Changing the
  address, trying again, and
  a run-time override on Mac or Windows still use both
  checks. The setup screen returns if the page does not call `server_ready`
  within 12 seconds. Settings → Connections → Server also leads there.
  After 10 seconds offline, a paired app offers the same action in a warning
  bar above both panes (proposed
  [0175](docs/adr/0175-server-warning-above-both-panes.md)).
  Each exact origin keeps its own device key; changing the server copies,
  deletes, and revokes none, but ends the Apple app's notifications from the
  earlier one. The engine's page can only ask for the setup screen, not name
  an address. Server choice and the pairing page are unchanged in browsers and
  on Linux and Android.
  No API change. Not tried on a real iPhone or Mac.
- [Windows app](README.md#windows-x64) (proposed
  [0179](docs/adr/0179-windows-app.md) and
  [0212](docs/adr/0212-windows-desktop-and-screen.md)): setup and pairing in
  WebView2, with a local Paste link button, separate Connect and a recovery
  dialog if the webview cannot start. A build-time address is only a hint,
  a run-time address for that start only. Keys stay in Credential Manager.
  The page and native title bar follow Windows unless Light or Dark is
  chosen for this server. The tray also offers Start after local review,
  immediate Stop and a separate, optional Start at login for the app.
  The manual `windows-app` workflow builds unsigned x64 MSI and NSIS
  installers and exercises the installed NSIS app against test servers.
  Local packaging supports Authenticode signing and a separately signed
  NSIS updater. No publishing. Windows use and signing are unverified.
- [Windows screen](README.md#screen-on-windows) (proposed 0212): the
  standalone node still needs `screen` in `CROFFLE_NODE_SCOPES`. With
  Screen enabled locally and granted by the engine, a person at the
  PC can allow a viewer to see and control the primary display. Each
  built-in stream needs fresh consent. No VNC server required. A valid
  explicit VNC port selects the loopback server instead. AI actions
  still need Cua Driver, which the desktop app includes per 0280 (proposed).
  Not verified on a real Windows desktop.
- Desktop menu and linked node (owner go-ahead for stages 1 and 2, 2026-12-24;
  details in the proposed
  [0138](docs/adr/0138-desktop-menu-and-linked-node.md)): the Mac and Windows
  app stays in the menu bar or tray when its window is closed, and can run a
  bundled node. The node is off until someone at that computer starts it,
  and ends with the app. The engine records it as the
  device's **linked node** (migration `0077`); revoking the device removes
  both. The app starts its private `croffle-node` copy with `croffle managed`.
  A node paired with `croffle pair` stays separate.
- Node defaults and panel (owner decisions, 2026-12-24;
  [0143](docs/adr/0143-nodes-with-everything-on-by-default.md), accepted): a
  first setup in that app has Shell, Files, Screen, Browser, and MCP on, for
  all bots, later ones included; approving any other
  node preselects the same scopes and bots. All of it can be turned off before
  or after. Existing nodes gain no new scopes or bots by default, and a scope
  still needs what the system asks for. Setup, start, and stop are in one
  place in Settings, also reached from the icon's menu. File actions in the home
  folder leave out known places of keys, settings, and programs, while Shell
  reaches everything the user can. An earlier Mac build with files only
  predates this version, which has not been verified on real macOS or Windows.
- Home folder only, in croffle's own UI (owner direction, 2026-12-24: no
  setting for a working folder, and a screen that matches the design system;
  everything else drafted in the proposed
  [0146](docs/adr/0146-desktop-node-uses-the-home-folder-and-the-web-ui.md)):
  the desktop app's node always uses the home folder. The desktop app asks
  for confirmation before every manual start, change, and cancelled
  setup, never for stopping; the page learns no path; a node set up with
  another folder, or whose home folder changed, is reviewed once, and no
  permission the engine had denied is silently turned on; without a usable home
  folder it does not start. Not verified on real macOS or Windows.
- Friends and Node controls (proposed
  [0165](docs/adr/0165-people-and-node-controls.md) and
  [0167](docs/adr/0167-friends-and-asking-a-shared-bot.md)): the icon
  beside Settings on wide screens opens Friends at `/chats/people`.
  A separate window bundled with the desktop app handles
  local reviews, including Mac screen setup, and the still-open notice.
  The engine page cannot approve requests. macOS still controls privacy
  permissions.
- This computer in Settings (proposed
  [0171](docs/adr/0171-this-computer-in-nodes-settings.md)): on desktop,
  Settings → Connections → Nodes lists "This computer" once, first, with
  local controls and approval status beside the node's state. "Node details"
  opens the page to rename the node, withdraw access or revoke the node.
  "Change access" ("Review access" while waiting, denied or pending approval)
  and `/settings/nodes/<ID>/scopes` open the same inline form for permissions
  and bots without approving or starting the node. From another device,
  the page of the node changes only the server grant.
  The Nodes entry has a status dot. The icon's menu opens this
  page even after a lost connection; before pairing, the app explains how
  to pair. There is no Node button in Chats or separate setup dialog.
  Names, not internal IDs, identify nodes and bots, including in errors
  and accessible labels ([0083](docs/adr/0083-names-instead-of-internal-ids.md)).
- Apply desktop node access (proposed
  [0177](docs/adr/0177-apply-desktop-node-access.md)): with an updated app
  and engine, "Apply changes" under "This computer" leaves a stopped node
  stopped and does not change whether it starts with the app. A bot change
  keeps the connection and both permission sets. Editing the permissions
  selected in common sets both sides to the new selection. Changing only
  the server grant may reconnect the node; changing local permissions
  restarts a running node after a warning in the app's review.
- Desktop node remembered as on or off (user direction, 2026-12-24; details
  drafted in the proposed
  [0149](docs/adr/0149-desktop-node-starts-again-with-the-app.md)): a node that
  was turned on in the Mac or Windows app starts by itself, without a new
  confirmation, when the app is opened again; after "Stop node" it stays off
  until someone at that computer starts it. Quitting is not turning off. One
  attempt per start of the app, with the stored permissions and the checks of
  any start; a node set up before this stays off until started once.
  Windows login startup can open the app and thus resume a linked node
  left on. It does not start a standalone node. Not verified on real
  macOS or Windows.
- Screen set up together with the node on a Mac (user direction, 2026-12-24;
  details drafted in the proposed
  [0153](docs/adr/0153-set-up-the-screen-with-the-node-on-a-mac.md)): while
  Screen is selected, "This computer" shows what macOS still
  has to allow, apart for croffle (Screen Recording for the live view,
  Accessibility for taking over) and for Cua Driver (both, for bots). Checking
  asks for nothing and takes no picture. Both driver permissions without
  verified direct capture mean neither ready nor a need to grant again.
  Each request starts with the user and a
  confirmation, except opening Cua's installation page. croffle turns no
  permission on, installs no driver, and starts the node whether or not this is
  finished. An older Mac app shows written steps only. When a picture of the
  screen fails, the bot is told the next step where the cause is known, and
  nothing is sent or tried again. Being built; not verified on a real Mac.
- Cua Driver inside the desktop app (owner direction, 2026-12-29: as
  OpenMausBot does, for the desktop app only; details drafted in the proposed
  [0280](docs/adr/0280-cua-driver-inside-the-desktop-app.md)): the Mac and
  Windows x64 apps include the unmodified `cua-driver` 0.78.0. On a Mac it runs
  as a child of the app's node and uses croffle's own Screen Recording and
  Accessibility, so there are two switches and nothing to install. On Windows
  it needs no `CROFFLE_CUA_DRIVER`. A set `CROFFLE_CUA_DRIVER` still comes
  first; `CuaDriver.app` is used only by builds without the included driver. A
  damaged one turns Computer Use off. The command line node and the Mac bundle
  are unchanged. Being built. On a real Mac only a throwaway test app was
  tried: macOS held it responsible for the driver, but no permission was
  allowed and no picture or click made. Not run in croffle or on Windows.
- Mac app without the Keychain, and view settings kept in the desktop apps
  (owner direction, 2026-12-24; details drafted in the proposed
  [0150](docs/adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md)):
  the Mac app keeps the device key, the linked node's record, and the
  notification registration in unencrypted files that only the user's account
  can open (folder `0700`, files `0600`), and never opens the Keychain. Other
  programs of that account can read them. Nothing is moved: the Mac is paired
  and its node set up again, and the earlier device is revoked by hand. iPhone,
  Windows, and Linux keep their credential stores. In the apps, on phones and
  Linux since the proposed [0297](docs/adr/0297-light-dark-and-system-on-every-device.md),
  the theme, Compact Mode, the chat list's width, the language and changed
  shortcuts survive a restart, per
  server, in the app's own `preferences.json`; on computers the page's zoom
  does too, once for all servers
  ([0392](docs/adr/0392-zoom-the-desktop-app.md), proposed);
  the webview stays private and
  nothing else of the page is stored. Being built; not verified on real macOS
  or Windows.
- In browsers and native apps, three dots appear on mobile during startup,
  pairing, initial connection and reconnection. They sit just below the
  top safe-area inset and stay still with reduced motion. Wide screens
  keep the thin top strip. Neither shows while connected (proposed
  [0207](docs/adr/0207-mobile-activity-dots.md)). A slow or failed start
  still offers a reload ([0124](docs/adr/0124-open-the-saved-server-directly.md)).
  The indicator and error screen use the saved theme when available.
  The page never gives up reconnecting: each step has a limit that leads to the
  next attempt, and being used again or back online starts one at once. Only a
  refused key or a suspended account ends it. A page the updated engine no
  longer understands offers the reload of
  [0319](docs/adr/0319-suggest-a-reload-after-an-update.md)
  (owner directions, 2027-01-01; limits drafted in proposed
  [0410](docs/adr/0410-a-connection-that-always-comes-back.md); real iPhone and
  a sleeping computer unverified).
- Not implemented: per-bot node sessions, automatic learning from Slack,
  showing or posting the results of incoming webhooks,
  Telegram as a channel connection, server streams or
  notifications to connected apps, showing connected apps' items to a bot
  in its chats or in a badge, notifications in the Linux shell, a
  telemetry
  collector, egress filtering inside the stack, a general document editor
  or managers for tasks, schedules or handoffs between bots,
  push for reminders, nested
  delegation, dates in `/history`, deleting an image from a chat,
  per-fact provenance, more than one
  wave of questions between bots per message in a group chat, stopping
  one reply of a concurrent group batch alone, changing a group's
  members, deleting chats, MCP servers that need a static token, a
  client secret, or another sign-in than OAuth, revoking an MCP OAuth
  sign-in at the provider, rotating the engine secret key, stdio MCP
  servers in the engine, OAuth sign-in through a node, MCP resources and
  prompts, and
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
  Consolidation, Dream, Skill Learning, and `/thread` with any real CLI, the
  agent tools of 0039, `/job`, several tool calls at once, and the active
  skill index with any real CLI or
  node, scheduled, check-back, background command, bot message, assignment
  (resumed and nested ones included), report, and
  group chat turns (the lead bringing others in, questions between
  members, concurrent replies, guests, and
  their tools and approvals included), chat
  titles and Organize by the helper model, and `/mcp`, service names in
  the turn and tool search included, with any real
  CLI, any real MCP server on the internet, MCP OAuth sign-in with any
  real authorization server or provider page, from a browser or an
  installed app window, integrations with any real
  Composio project, sign-in, or app account, connecting any real AI app
  to croffle's `/mcp`, mixing engines from before and
  after migration `0026` on one database, the
  quality of Korean semantic search beyond that run and the manual
  smoke check, the Compose stack with egress beyond that run, the
  documented egress firewall rules, a real desktop, VNC server, or Cua
  Driver (so no real screen observation, and no observation image sent
  to a real Claude Code or Codex model), the built-in macOS screen on a real Mac (capture, takeover
  input, permission prompts, Retina or several displays, or even a
  macOS build), Windows and macOS node runs (including the background service
  and the owner-only access
  list the node sets and checks on Windows), building or booting the VM image, any real
  Slack, Discord, Telegram, or collector call (M5 is tested only
  against local mocks), notification signing, extension decryption,
  taps and quick actions on a real Mac or iPhone, delivery through APNs, a deployed
  notification gateway or a browser
  push service, the native shell on Windows or Android, on iOS
  beyond the "New chat" screen with the keyboard open on one real iPhone
  (an earlier build, without the iOS keyboard, theme, scroll, and haptic
  behavior listed under M4) and, in a later build with it, picking up a
  row, without a haptic the owner could feel, or on macOS beyond loading the
  engine's page
  over the LAN and, in a separate diagnostic build, showing the pairing
  screen on one real Mac
  (pairing is unverified on both, as are the Keychain on iPhone, the Mac app's
  credential files, and dragging the
  macOS window by hand; a release build ran on Linux under Xvfb, where it paired and
  stayed paired across a restart with a throwaway Secret Service; the
  quality runner only compiles and unit-tests it), real OS credential
  stores, and the web client in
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
  [0026](docs/adr/0026-settings-window-and-autosave.md), and its select
  menus in the proposed
  [0105](docs/adr/0105-custom-select-menus.md); the model
  choice and the removal of Echo are in the proposed
  [0029](docs/adr/0029-per-conversation-model-choice.md) and
  [0030](docs/adr/0030-remove-echo-provider.md); bot documents are in
  the proposed
  [0031](docs/adr/0031-bot-documents-memory-and-search.md), their profile
  view in the proposed
  [0166](docs/adr/0166-bot-profile-and-memory-browser.md) and the
  built-in memory skill in the proposed
  [0038](docs/adr/0038-built-in-memory-skill.md), with its details in guides
  read when needed in the proposed
  [0135](docs/adr/0135-built-in-guides-read-when-needed.md), also for Discord and
  Slack answers in the proposed
  [0151](docs/adr/0151-built-in-guides-for-discord-and-slack-answers.md); the
  agent's history, task, skill, and node tools are in the proposed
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
  [0044](docs/adr/0044-scheduled-reminders-and-prompts.md), with intervals
  from 1 minute in the proposed
  [0110](docs/adr/0110-schedules-repeat-from-every-minute.md) and cron
  expressions in the proposed
  [0120](docs/adr/0120-cron-expressions-for-schedules.md); check-back
  reminders and work between bots are in the proposed
  [0045](docs/adr/0045-check-back-reminders-and-work-between-bots.md);
  notices between chats are in the proposed
  [0278](docs/adr/0278-notices-between-chats.md); automatic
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
  and other bots of the account answering as guests in the proposed
  [0288](docs/adr/0288-mention-any-of-your-bots-in-any-chat.md), amended by
  [0377](docs/adr/0377-mentions-anywhere-and-multiline-answers.md) to keep
  one-to-one mentions as references and allow mentions anywhere in group
  user prose,
  and steering a running reply in the proposed
  [0065](docs/adr/0065-steering-a-running-reply.md),
  and one "Chats" list of reorderable bot and group roots, each group
  with several chats, in the proposed
  [0066](docs/adr/0066-one-chats-list-with-group-chats-as-roots.md),
  and new chats that open at once and are named by the AI in the
  proposed
  [0055](docs/adr/0055-new-chats-open-at-once-and-the-ai-names-them.md),
  and archived chats in Settings, in the
  proposed [0057](docs/adr/0057-archived-chats-in-settings.md), opened read only
  since the proposed [0432](docs/adr/0432-archived-chats-open-read-only.md), listed
  inside Bot settings in the proposed
  [0061](docs/adr/0061-archived-chats-in-bot-settings.md), all three
  replaced in part by the flat list, optional folders, and helper model
  of the proposed
  [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md);
  the chat list's Compact Mode is in the proposed
  [0103](docs/adr/0103-compact-mode-for-the-chat-list.md); the floating
  layout, the avatars and the Korean font are in the proposed
  [0300](docs/adr/0300-calm-floating-chat-layout.md);
  the built-in screen on macOS nodes is in the proposed
  [0051](docs/adr/0051-built-in-screen-on-macos-nodes.md); date
  dividers and engine event times are in the proposed
  [0052](docs/adr/0052-date-dividers-and-event-times.md); phone chat in
  the visible screen is in the proposed
  [0059](docs/adr/0059-phone-chat-in-the-visible-screen.md); MCP
  servers assigned to bots are in the proposed
  [0062](docs/adr/0062-mcp-servers-assigned-to-bots.md), and their
  OAuth sign-in in the proposed
  [0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md), also from the app
  window in the proposed
  [0134](docs/adr/0134-mcp-sign-in-from-the-app-window.md), calling them
  from a node in the proposed
  [0099](docs/adr/0099-mcp-servers-called-from-a-node.md), and entering
  stdio servers in the app in the proposed
  [0102](docs/adr/0102-stdio-commands-entered-in-the-app.md), editing them in
  the proposed [0273](docs/adr/0273-edit-mcp-servers.md), and naming a
  bot's services in its turns and finding a tool by query in the proposed
  [0111](docs/adr/0111-find-service-tools-by-query-before-the-browser.md);
  the AI using
  croffle's own features is in the proposed
  [0104](docs/adr/0104-the-ai-manages-croffle-itself.md); AI apps outside
  croffle connecting to a bot are in the proposed
  [0077](docs/adr/0077-external-ai-apps-connect-to-a-bot.md), what they
  may read of the bot's knowledge in the proposed
  [0093](docs/adr/0093-connected-apps-read-the-bots-live-knowledge.md),
  chatting with it like the user in the proposed
  [0098](docs/adr/0098-connected-apps-chat-with-the-bot.md), and Settings
  without a profile or notes for them in the proposed
  [0112](docs/adr/0112-no-profile-or-notes-for-connected-apps-in-settings.md),
  and none in the engine in the proposed
  [0119](docs/adr/0119-no-separate-profile-or-notes-for-connected-apps.md);
  integrations are in the accepted
  [0070](docs/adr/0070-optional-integration-providers.md); replies split
  at tool calls, compact tool steps, and smooth streaming are in the
  proposed
  [0048](docs/adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md),
  which also records interrupted turns and draining development
  reloads, with natural replies and quiet memory steps in the proposed
  [0067](docs/adr/0067-natural-replies-and-quiet-memory-steps.md) and
  grouped tool steps in the proposed
  [0073](docs/adr/0073-grouped-tool-steps.md), and their plain wording in
  the proposed [0081](docs/adr/0081-tool-steps-in-plain-words.md); tool
  calls always counted and listed, memory included, are in the proposed
  [0096](docs/adr/0096-tool-calls-always-counted-and-listed.md), and
  their lists closed until opened in the proposed
  [0108](docs/adr/0108-tool-call-lists-closed-until-opened.md);
  the AI's screenshots inside their tool call are in the proposed
  [0154](docs/adr/0154-ai-screenshots-inside-their-tool-call.md);
  the target and time of tool steps are in the proposed
  [0100](docs/adr/0100-safe-details-and-elapsed-time-of-tool-steps.md);
  shell commands kept out of the shared log are in the proposed
  [0088](docs/adr/0088-shell-commands-kept-out-of-the-shared-log.md), and
  their purpose and programs in the proposed
  [0285](docs/adr/0285-purpose-and-programs-of-shell-commands.md);
  Cua Driver bundled with Mac nodes is in the proposed
  [0069](docs/adr/0069-cua-driver-bundled-with-the-macos-node.md), and
  the ready-to-run Mac bundle with its AI cursor in the proposed
  [0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md), and the
  driver inside the desktop app in the proposed
  [0280](docs/adr/0280-cua-driver-inside-the-desktop-app.md);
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
  proposed [0091](docs/adr/0091-use-existing-composio-connections.md),
  using one's own Composio For You connections in the proposed
  [0094](docs/adr/0094-composio-for-you-connections.md), and opening
  Composio's pages from the native shell in the proposed
  [0095](docs/adr/0095-composio-pages-from-the-app-window.md);
  typing in Discord and Slack, and channel messages kept out of the app,
  are in the proposed
  [0087](docs/adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md);
  changing the answering bot of a channel, and memory in its answers, are
  in the proposed
  [0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md);
  open defaults for new Discord and Slack connections, and answers that
  follow what happens in the channel, are in the proposed
  [0097](docs/adr/0097-open-defaults-and-live-context-in-channels.md);
  learning from Discord conversations, and the end of account linking, are in
  the proposed
  [0144](docs/adr/0144-discord-learning-without-account-linking.md);
  progress and Stop in Slack threads, one lookup for answers there, and
  Discord threads opened first are in the proposed
  [0106](docs/adr/0106-progress-in-slack-and-early-threads-in-discord.md);
  older messages of Discord and Slack for the AI are in the proposed
  [0115](docs/adr/0115-read-older-discord-and-slack-messages.md), and
  having them on in new connections in the proposed
  [0122](docs/adr/0122-older-messages-readable-in-new-connections.md);
  sending and reacting on, and no limits, in new connections are in the proposed
  [0332](docs/adr/0332-channel-send-and-limit-defaults.md);
  finding channels without an ID is in the proposed
  [0125](docs/adr/0125-find-discord-and-slack-channels.md);
  Discord and Slack messages with the permissions of the app are in the proposed
  [0279](docs/adr/0279-channel-messages-with-the-apps-permissions.md);
  questions of a bot to the user are in the proposed
  [0116](docs/adr/0116-the-ai-asks-the-user-with-ask.md);
  images in chat, in both directions, are in the proposed
  [0113](docs/adr/0113-images-in-chat-in-both-directions.md);
  choosing the server in the iOS and macOS app is in the proposed
  [0114](docs/adr/0114-choose-the-server-in-the-iphone-and-mac-app.md),
  opening the saved server directly in the proposed
  [0124](docs/adr/0124-open-the-saved-server-directly.md), and pairing with
  the server address in the proposed
  [0152](docs/adr/0152-pair-with-the-server-address.md);
  Capture, Consolidation, Skill Learning, and notes for one chat are in the
  proposed
  [0090](docs/adr/0090-capture-consolidation-and-skill-learning.md), and
  their settings per bot in the proposed
  [0109](docs/adr/0109-automatic-learning-on-by-default-and-set-per-bot.md);
  nightly review and actions on ideas in the proposed
  [0160](docs/adr/0160-nightly-dream.md) and
  [0164](docs/adr/0164-dream-evidence-and-ideas.md);
  which bots may use `/manage` is in the proposed
  [0118](docs/adr/0118-permission-to-manage-croffle-per-bot.md);
  approvals for MCP tools and MCP setup, connecting a server from Discord or
  Slack, and alerts for approvals are in the proposed
  [0140](docs/adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md);
  the default model in Settings and the model for a new bot are in the
  proposed
  [0092](docs/adr/0092-default-model-in-settings-and-for-a-new-bot.md), and
  "Select model" in a chat is in the proposed
  [0137](docs/adr/0137-select-a-bots-default-model-in-chat.md) and
  [0147](docs/adr/0147-one-model-list-and-a-guarded-default.md);
  Stop in place of Send, and with Escape, is in the proposed
  [0141](docs/adr/0141-stop-in-place-of-send-and-with-escape.md);
  the AI continuing after an MCP sign-in is in the proposed
  [0142](docs/adr/0142-the-ai-continues-after-an-mcp-sign-in.md);
  several tool calls at once, background commands, and resumed and nested
  delegation are in the proposed
  [0302](docs/adr/0302-parallel-tool-calls.md),
  [0303](docs/adr/0303-background-commands.md), and
  [0304](docs/adr/0304-resumed-and-nested-delegation.md);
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
| [0002](docs/adr/0002-engine-runtime.md) | The engine runs with Docker Compose, preferably in Rust (axum). Claude and Codex CLIs run inside the engine container with their auth on volumes. Subscription login is the default, with multi-account fallback and per-bot accounts. The owner withdrew the 2026-12-19 refinement (sealed credentials, opt-in CLI build) on 2026-12-20. See proposed [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) for per-account profiles and [0227](docs/adr/0227-first-run-ai-clis.md) for first-run installation from official sources. |
| [0003](docs/adr/0003-transport-and-wire-format.md) | WebSocket with binary frames carrying protobuf messages. State is an append-only event log streamed with resumable cursors; the app is a view of the log. A single writer appends events, and token deltas are coalesced before storage (drafted in M6 as stored `ai_delta` events, [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). |
| [0004](docs/adr/0004-database.md) | PostgreSQL as a Compose container, no Redis. Live fan-out is an in-process broadcast; the database serves replay by cursor. SQLite was rejected because it cannot support rolling updates. |
| [0005](docs/adr/0005-client-app-and-ui-stack.md) | One codebase: a Tauri v2 shell plus the engine-served web UI, built with React and Vite. Liquid Glass starts as a CSS approximation. Goal: very light and web-optimized. A validation spike is still open. |
| [0006](docs/adr/0006-reverse-proxy-and-tls.md) | Caddy as reverse proxy with automatic certificates. How certificates are obtained with a single exposed port is still open; the Compose stack can use ports 80 and 443 (see [0406](docs/adr/0406-one-caddy-in-every-ingress-mode.md), proposed, superseding 0372). On 2026-12-19 the owner replaced the TLS requirement for local and local-network use (see [0015](docs/adr/0015-local-network-transport-and-ingress.md), proposed). |
| [0007](docs/adr/0007-pairing-and-authentication.md) | Pairing by URL plus a random single-use, short-lived token, followed by a per-device key. Nodes pair the same way and are approved in the app with per-node scopes. Optional OLLO account login for push and cloud only; for push superseded by the proposed [0107](docs/adr/0107-phone-notifications-without-an-account.md), which needs no account. Open permissions by default; risky actions wait for approval when the bot's category is Manual (proposed [0046](docs/adr/0046-automatic-approval-by-default.md), [0053](docs/adr/0053-approval-settings-per-bot.md) and [0229](docs/adr/0229-per-bot-approval-defaults.md)). Clarified by the owner on 2026-12-19: device keys survive a browser or app restart, in an encrypted IndexedDB store or else `localStorage` on the web and only the OS keychain in the native app; no chat is persisted, and same-origin script and plain-HTTP attackers can still read the key. |
| [0008](docs/adr/0008-screen-control-and-viewing.md) | Screen control through cua-driver; viewing in the OLLO Linux VM image through VNC with a noVNC client. macOS and Windows nodes without a screen capability start in command/file-only mode. Superseded in part for macOS by the proposed [0051](docs/adr/0051-built-in-screen-on-macos-nodes.md) and for Windows by the proposed [0212](docs/adr/0212-windows-desktop-and-screen.md): the node's own capture and takeover input, without VNC. |
| [0009](docs/adr/0009-channels-and-push.md) | Slack, Discord, and Telegram channels with minimal libraries, focused on receiving events; extra features exposed as command-style adapters. Push notifications come from a closed OLLO-hosted server; superseded in that part by the proposed [0107](docs/adr/0107-phone-notifications-without-an-account.md): a notification gateway without accounts, apart from OLLO. |
| [0010](docs/adr/0010-licensing-and-contributions.md) | Engine under AGPL-3.0; node and VM image under Apache-2.0; trademark handled separately. No CLA; no external contributions at first; DCO sign-off once contributions open. Clarified by the owner on 2026-12-19: AGPL-3.0-or-later for the root, engine, `proto/`, and `web/`; the Apache-2.0 node links no root-licensed code. |
| [0011](docs/adr/0011-telemetry-and-crash-reports.md) | Telemetry and crash reports enabled by default, with an explicit opt-out question at first start. No secrets or content in reports. |
| [0012](docs/adr/0012-security-principles.md) | Public repository hygiene; authentication, input validation, and permission boundaries designed from the start; account tokens encrypted at rest with a key supplied from outside the disk. Since the owner's 2026-12-20 direction, AI credentials live only in the CLIs' own profile directories, not encrypted with an external key; how this principle applies to them is open. The proposed [0078](docs/adr/0078-one-engine-secret-key.md) makes one exception, for an engine key that the engine generates itself. |
| [0070](docs/adr/0070-optional-integration-providers.md) | Optional integration providers beside MCP servers, Composio first and not the only one possible. Several profiles (Composio projects), several accounts per app, bots assigned per account, all through the agent's existing `/mcp`. The original account picker is superseded by [0235](docs/adr/0235-use-assigned-app-accounts-by-id.md) (proposed); no automatic switch. The project API key is typed in Settings. Approved for implementation by the owner on 2026-12-22 from a summary; finer details are drafted. |
| [0143](docs/adr/0143-nodes-with-everything-on-by-default.md) | A new node has everything on by default: Shell, Files, Screen, Browser, MCP, and all bots, later ones included, both in the desktop app's first setup and when a node is approved. Whoever does not want something turns it off, before or after. Setup and use are on one panel inside the app's window, opened by one button that shows the status. Decided by the owner on 2026-12-24. Existing nodes gain nothing; that and the other details marked there are drafted. The home folder is that app's default; the proposed [0146](docs/adr/0146-desktop-node-uses-the-home-folder-and-the-web-ui.md) makes it the only one, on the owner's direction, and replaces the panel as a page of the app's own. |
| [0387](docs/adr/0387-live-mcp-logins-follow-permission.md) | Owner override, 2026-12-31: a fresh unambiguous live 1Password/Dashlane Login in an MCP call does not itself ask when the connection grants the bot access and the exact HTTPS origin matches; MCP tools on Manual still asks. Saved-item defaults and every other origin, freshness, grant/revocation and masking check stay unchanged. Supersedes only 0380's unconditional live-MCP-Login approval requirement; its other drafted decisions remain proposed. |
| [0388](docs/adr/0388-run-only-the-checks-a-change-needs.md) | During development a change runs only the tests and checks it needs; changes to shared code, such as database migrations or protobuf and wire types, also test the affected dependents. The full suite (`pnpm quality`, the full `cargo test`) runs only when deploying. Checks are never faked or suppressed, and only checks actually run are reported. CI and the runner are unchanged. Decided by the owner on 2026-12-31; the examples of which checks a change needs are drafted, and what counts as deploying is open. |
| [0389](docs/adr/0389-clippy-is-the-rust-type-check-gate.md) | The Clippy gate is also the Rust type check: the runner has no separate `cargo check` gate, because Clippy with the same flags already type-checks everything. `cargo check` stays valid during development. Decided by the owner on 2026-12-31. |
| [0396](docs/adr/0396-build-the-engine-from-several-crates.md) | The engine is built from seven crates in layers: `core`, `services`, `channels`, `records`, `ai` and `tools` in `engine/crates/`, and the app `croffle-engine`, which keeps the binaries, the integration tests and all public paths. Behavior, API, configuration and schema are unchanged. Decided by the owner on 2026-12-31; the names and borders are drafted. |

## Undecided and proposed

These items are not decided. Do not treat any of them as a requirement.

| Item | State | Notes |
|---|---|---|
| App RPC implementation defaults | proposed | [0376](docs/adr/0376-coordinated-app-rpc-cutover.md) records the owner-directed 2026-12-31 coordinated engine/web/native 1.0.3 switch, with no 1.0.2 compatibility, paired REST or `/ws` fallback. That rollout decision is not open. [Active methods and retained exceptions](docs/rpc.md); [0375](docs/adr/0375-typed-rpc-and-rest-retirement.md) remains the phase 1 history. Wire/limit acceptance, future version negotiation and event/upload-receipt retention remain open; integrated and real-device verification is not claimed. |
| Vault and secure forms | proposed | Owner direction, 2026-12-28 ([0237](docs/adr/0237-vault-and-secure-forms.md)): work without a running PC, never sync external stores, and allow a secure request with no save control or optional saving by consent. Routes, limits and approval details are draft choices. |
| Vault lock and browser approvals | proposed | [0238](docs/adr/0238-vault-lock-and-browser-approvals.md): protect a bot's default browser even after a one-time submission, lock per workspace and rotate the Vault key separately from the engine key. See 0242 for the proposed change to item 3. |
| Vault provider browsing and device approval | proposed | [0240](docs/adr/0240-vault-provider-browsing-and-device-approval.md): let paired users find 1Password fields on demand without importing entries. Replace reusable templates with per-item fields. Remove Vault passkey approval, not the lock, grants or per-use consent. Amends 0237 and 0238. |
| 1Password connection grants | proposed | [0243](docs/adr/0243-onepassword-connection-grants.md): live lookup in Vault and by authorized bots instead of linking items. Existing links with an origin inherit automatic connection grants. Amends 0237 and 0240. |
| Live 1Password Logins in secure forms | proposed | [0244](docs/adr/0244-live-onepassword-logins-in-secure-forms.md): search by exact HTTPS origin and let the user choose a matching Login for one submission. Amends 0243. |
| Live Dashlane logins | proposed | [0245](docs/adr/0245-live-dashlane-logins.md): connect a dedicated account for live lookup and one-use secure forms, never saved links or unattended submission. Extends 0239, 0243 and 0244. |
| Vault over local HTTP | proposed | [0246](docs/adr/0246-vault-over-local-http.md): allow paired devices to use Vault over HTTP from local addresses under 0015. Amends only device transport in 0237 item 1. |
| All bots for the Vault | proposed | User direction, 2026-12-30: an "All" for Bot access in Vault that includes bots created later, not a button that selects the current ones. [0334](docs/adr/0334-all-bots-for-the-vault.md) drafts `bots: null` for connections and saved items, and that an item with a connection can be on "All" only if the connection is. Extends 0145; amends 0237, 0243 and 0245 in part. Open: acceptance. |
| Livelier characters, larger in the chat list | proposed | Owner direction, 2027-01-01 and 2027-01-02 ([0441](docs/adr/0441-livelier-characters.md)): cuter and livelier at the middle of three rendered steps, moderately larger in the chat list, still beside messages and moving only by the title. Drafted: what each personality does now and then, the answer to a pointer, taking turns in a crowd, and simpler eyes on low-density screens. Amends 0103, 0300, 0328 and 0352 in part. Not tried in Safari or on a real phone. |
| Motion that carries on | proposed | Owner direction, 2026-12-30: characters that hop in the chat list too while they work, no cut when a character changes what it does, and an Inbox that sweeps over from left to right. [0352](docs/adr/0352-motion-that-carries-on.md) drafts that only thinking and working move in the list, Done for 4 seconds, only the bots at work in a group, what a crowd of moving pictures leaves out, and the Inbox sliding within the rail on wide screens and over Chats or Friends on phones. Amends 0268, 0327 and 0328 in part. Not tried in Safari or on a real phone. |
| Background commands for days | proposed | Directed by the owner on 2026-12-30 ([0353](docs/adr/0353-background-commands-for-days.md)): background commands can run for more than an hour. Drafted, not owner-approved: `hours` of 1 to 168 with a default of 24, the limit on the approval card, a node remembering an ended command for a day, and one hour with a note to the bot on nodes from before this. Not verified with a real older node or a real AI CLI |
| Markdown while you write | proposed | Owner direction, 2026-12-30: the message field should look like Markdown too, with bullets and the like. [0354](docs/adr/0354-markdown-while-you-write.md) drafts the rest: the field stays a plain `textarea` under a layer that draws the same characters in place, so what is sent is unchanged; Shift+Enter goes on with a list or quote and ends it at an empty item; Tab and Shift+Tab move an item, amending 0298 in part. Implemented in the web app. Not verified with a real input method, on a phone, or with a screen reader. |
| A Usage page | proposed | Owner direction, 2026-12-30: a tab for token use in Settings, by bot, model and day, that also counts separate calls such as compactions, counts each message once and shows cache reads and writes apart, with the cost marked as an estimate at list price. [0357](docs/adr/0357-a-usage-page.md) drafts `GET /api/usage`, parts of each run by model, speed and prompt length (migration `0160`), side calls from Claude Code's `modelUsage` and Codex's thread log, a dated price table in the code, and unknown counts and prices named instead of shown as 0. Amends 0314 in part. Open: acceptance, how long to keep rows, and a comparison with a real account. |
| Image files from nodes and pictures by every bot | proposed | Owner direction, 2026-12-30 ([0358](docs/adr/0358-images-from-nodes-and-every-bot.md)): `/images` shows a PNG or JPEG file that is on a node; every bot, Claude bots too, has pictures made through a connected Codex account without a new API key; per bot the accounts are automatic, an ordered list never left silently, or off. Drafted: numbers, codes, accounts instead of models, when the next account is tried, no approval for drawing. Prompts and references go to OpenAI, whoever starts the turn. Not run with a real account. Amends 0113, 0157 and 0335 in part. |
| Turns without a reply | proposed | Owner direction, 2026-12-31 ([0395](docs/adr/0395-turns-that-end-without-a-reply.md)): a bot may end any turn without a reply. Drafted: its whole final message is `NO_REPLY`, which the engine takes out before anything is stored, streamed or posted; tool steps, approvals and failures stay, notes of the turn go. Implemented for chats, groups, channels, webhooks, connected apps, schedules, notices, delegated work, ended commands, and questions of friends and shared rooms, where an older engine shows "(no reply)". A new Discord thread opens only with something to post (owner decision, 2026-12-31). Real models unverified |
| Vault readers per workspace | proposed | Owner direction, 2026-12-28: each local account connects installed 1Password and Dashlane with its own credentials, items and bot grants. No sharing operator-configured programs. [0247](docs/adr/0247-vault-readers-per-workspace.md) amends 0239 item 3. |
| Automatic secure login | proposed | Owner direction, 2026-12-28: skip the permission prompt on Computer use Auto for a single matching login. [0248](docs/adr/0248-automatic-secure-login.md) proposes the private chat, grant and matching rules; schedules still require an explicit saved item. |
| 1Password usernames and item edits | proposed | [0257](docs/adr/0257-onepassword-usernames-and-item-edits.md): show Login usernames to paired users and authorized bots. Only paired users can edit originals, with a fresh no-passkey confirmation. Amends 0240, 0243 and 0244. |
| Direct secure fill | proposed | [0258](docs/adr/0258-direct-secure-fill.md): allow visible editable fields on the top HTTPS page alongside private POST. Page scripts can read direct fills. Passwords to non-password fields require user review. Amends 0237 and 0248. Amended in part by 0272 (proposed): the bot sees the filled page with only passwords masked, and by 0284 (proposed): also fields in a single sign-in frame. |
| One-time login for another site | proposed | [0259](docs/adr/0259-one-time-login-for-another-site.md): only a paired user can choose a nonmatching login and confirm one use on the actual HTTPS site. Amends 0237, 0244, 0245, 0248 and 0258. |
| Trusted sites for secure input | proposed | Owner direction, 2026-12-28: allow consent in advance and manage trust separately. [0260](docs/adr/0260-trusted-sites-for-secure-input.md) drafts the scope per bot, exact site and login revision. Amends 0248 and 0259. |
| Typing Vault values on a node's desktop | proposed | Owner direction: plain automatic input with Computer Use, without hiding the screen afterwards. [0266](docs/adr/0266-typing-vault-values-on-a-nodes-desktop.md) drafts the setting per item, the two `/secrets` operations and their limits. Amends 0237 items 2 and 5 for desktop typing only. |
| Import a bot | proposed | Owner direction, 2026-12-27: migrate personality, memories and skills from Hermes Agent or OpenManus, not the runtime; include OpenClaw, preserve past conversations and read from a connected node too. [0201](docs/adr/0201-import-a-bot.md) drafts explicit creation with disabled skills, enabled since 0275 (proposed). [0206](docs/adr/0206-import-chat-history-and-read-from-a-node.md) extends review to node files, notes and separate private chats. Owner direction, 2026-12-29: add OpenMausBot (not OpenManus) as a source, chosen per bot, with personality, memory, topic notes and skills, without reading `config.json`. [0281](docs/adr/0281-import-from-openmausbot.md) drafts the rest: two data locations, only skills that are on, no chats for now, and bot names shown before a confirmation. Amends 0201, 0215 and 0233 in part. Open: chats, asking before names are shown, and moved or container data folders. |
| Large Hermes history | proposed | [0249](docs/adr/0249-large-hermes-history.md) amends 0206, 0215 and 0233: prepare a compact preview on the source computer without raising transfer or creation limits. |
| Hermes write-ahead log | proposed | [0250](docs/adr/0250-hermes-write-ahead-log.md) amends 0249: include stable committed changes in compact previews even for small databases. |
| Archive imported chats | proposed | Owner direction, 2026-12-28: archive all imported conversations. [0251](docs/adr/0251-archive-imported-chats.md) amends 0206: start each imported chat archived and archive earlier imports once, including those continued in croffle. |
| Recall imported chats | proposed | Owner direction, 2026-12-28: bring in relevant imported history automatically and let the bot look it up as needed. [0254](docs/adr/0254-recall-imported-chats.md) proposes bounded keyword matches in private direct app chats, including archived imports. Superseded in part by 0263 (next row). |
| Recall notes and other chats | proposed | Owner direction, 2026-12-28: recall other chats by default with a switch per bot. [0263](docs/adr/0263-recall-notes-and-other-chats.md) drafts sources and the 6 KiB block; matching/provenance superseded in part by [0413](docs/adr/0413-strict-recall-and-explicit-context-provenance.md), owner-directed 2027-01-01. Historical recall measurements do not validate the revised matcher. |
| Persona-aware Organize and automatic filing | proposed | Owner direction, 2027-01-01: include bot identity, group two loosely related chats, create automatic folders and move earlier machine placements with undo. [0412](docs/adr/0412-persona-aware-organize-and-automatic-filing.md) drafts bounds, exclusions, independent one-hour automatic undo and columns-only migration `0217`; no new UI. |
| Strict recall, source context and self-contained questions | proposed | Owner direction, 2027-01-01: stop session mix-ups by stricter automatic matching and unmistakable other-chat context; question cards must contain needed comparisons/options rather than depend on hidden preceding text. [0413](docs/adr/0413-strict-recall-and-explicit-context-provenance.md) drafts matching, provenance and isolation details. |
| Long bot imports | proposed | Owner direction, 2026-12-28: import text beyond 8,192 bytes without shortening it first. [0255](docs/adr/0255-long-bot-imports.md) proposes 64 KiB each for SOUL, MEMORY and imported skill bodies, with no increase to skill activation limits. |
| Learned and imported skills on by default | proposed | Owner direction, 2026-12-29: imported skills are on automatically, and learned skills are on by default as well. [0275](docs/adr/0275-learned-and-imported-skills-on-by-default.md) drafts the rest: whatever the "Skills" approval says, `auto_enable` as the only opt-out for learned skills, proposed updates and skills over 8 KiB staying disabled, and no migration. Supersedes 0109, 0201 and 0255 in part. Open: a notice when a learned skill becomes active, and the 32 skills a message lists. |
| New bot page | proposed | Owner direction, 2026-12-28: move complex bot creation out of a modal. [0256](docs/adr/0256-new-bot-page.md) proposes a workspace page with separate setup and import review steps. |
| Assigned app accounts | proposed | Owner direction, 2026-12-28: use every assigned account without a picker and avoid redundant approval for a rename with full permissions. [0235](docs/adr/0235-use-assigned-app-accounts-by-id.md) drafts one ID per call and adds only settings lookup and account label changes to MCP setup Auto in the user's own app chats. |
| Node home and bot import | proposed | The owner asked to remove the standalone folder setting and use the user's home. [0233](docs/adr/0233-node-home-and-bot-import.md) drafts a read-only exception for installed bots on named nodes and supersedes the standalone root choice in 0017, 0022 and 0146. |
| Closed shared chats | proposed | [0221](docs/adr/0221-closed-shared-chats.md): read history in Archived chats without restoring access. |
| Private order for shared rooms | proposed | [0222](docs/adr/0222-private-order-for-shared-rooms.md): drag shared rooms among top-level chats and folders. Each account keeps its own order across devices. |
| Private folders for shared rooms | proposed | [0224](docs/adr/0224-private-folders-for-shared-rooms.md) replaces the top-level restriction in 0222. Move shared rooms into and out of nested folders without changing anyone else's list. |
| Chat details | proposed | Owner direction, 2026-12-27: open a separate page from the group title and remove the room instruction editor. [0220](docs/adr/0220-chat-details.md) supersedes 0188 and 0204 in part. |
| Mobile conversation details and selection review | proposed | [0204](docs/adr/0204-mobile-conversation-details.md) drafts the group participant list, return to a filtered Inbox and Selected in New chat and Share bots. |
| Sent chat messages before confirmation | proposed | Owner direction, 2026-12-28: show a sent chat message at once, as an exception for chat messages only. [0267](docs/adr/0267-show-sent-messages-at-once.md) drafts matching without a wire ID, "Sending…", "Not sent" with its three choices, no automatic resend, memory only and shared rooms. Amends 0018 item 3 and 0037 item 3 in part. Open: a message ID in the protocol, so that a retry can't run a turn twice. |
| Smooth following, pane slides and exits | proposed | Owner direction, 2026-12-28: the app should feel as smooth as OpenMausBot (methodology reference only), with an approved list of changes. [0268](docs/adr/0268-smooth-following-pane-slides-and-exits.md) drafts the constants, the render rules, sleeping panes, and menus and dialogs with secrets closing at once. Amends 0013, 0026, 0027, 0037, 0048 and 0204 in part. Open: real phones, the Tauri apps and a real engine. Amended in part by 0291 (next row). |
| Motion that holds in WebKit | proposed | Owner report, 2026-12-29: sending messages and moving between screens still stutter, above all in the app. [0291](docs/adr/0291-motion-that-holds-in-webkit.md) drafts the causes and changes. Amends 0048, 0204 and 0268 in part. Open: real iPhones and Macs, and whether wide panes should go without a fade. |
| Mobile tabs and New chat | proposed | Owner direction, 2026-12-27: a Settings tab, light feedback on every tab tap, better placement for Unread only and a bottom-aligned new chat. [0202](docs/adr/0202-mobile-tabs-and-new-chat.md) drafts the layouts and feedback. |
| Bring bots for this chat only | proposed | Owner direction, 2026-12-27: choose friends and your bots and start in one step. [0208](docs/adr/0208-bots-for-this-chat-only.md) limits new access to that room. Lasting sharing stays in Friends. |
| Review sharing without instructions in New chat | proposed | [0205](docs/adr/0205-review-sharing-without-instructions.md): no per-bot instructions at creation. Sharing review superseded by 0208. |
| New chat starts fresh | proposed | Owner direction, 2026-12-27: start fresh even with the same group and offer the most recent exact match separately. [0203](docs/adr/0203-new-chat-starts-fresh.md) supersedes two-person reuse in New chat only. |
| Mobile messenger navigation | proposed | Owner direction, 2026-12-27: separate mobile screens with a navigation bar. [0200](docs/adr/0200-mobile-messenger-navigation.md) drafts the bottom bar and message previews by default below 64rem. |
| Provider web search and source reading | proposed | Owner direction, 2026-12-27: enable provider research with visible queries and sources, keeping approvals, audit and the interactive browser. [0199](docs/adr/0199-provider-web-search.md) drafts the launch policy and log limits. Open: separate permission. |
| Dream across chats | proposed | Independent nightly review per bot, richer evidence, note maintenance and actions on ideas endorsed as a direction 2026-12-26 ([0160](docs/adr/0160-nightly-dream.md), [0164](docs/adr/0164-dream-evidence-and-ideas.md)); defaults, limits and approval flow drafted. |
| First release scope | open | Ship macOS/Windows/Linux nodes first, or the OLLO Linux VM image first. |
| Context compaction in direct chats | proposed | Owner direction, 2026-12-27: manage long chats using OpenMausBot as a methodology reference, keeping about six recent turns verbatim. [0191](docs/adr/0191-context-compaction-in-direct-chats.md) drafts the scope, controls, idle timing, fallback and recovery rules. Open: tuning for real account costs and latency. |
| Node and channel CLI | proposed | User-directed 2026-12-27 ([0189](docs/adr/0189-one-cli-for-node-and-channel.md)): combine only node and channel commands in `croffle`; leave `croffle-engine` separate. Drafted: share the Apache-2.0 channel client in `node/channel/` and build a channel-only `croffle-channel` helper for the engine. The node command names are superseded by 0264 (proposed). |
| Direct node commands and background service | proposed | Owner direction, 2026-12-28: `croffle pair` without the `node` level, and the service installed automatically on macOS, Windows and Linux. [0264](docs/adr/0264-direct-node-commands-and-background-service.md) drafts a service per user, saved settings, `croffle daemon` commands and one run per state file. Supersedes 0189 and 0022 in part. Open: whether a revoked node should stop trying. |
| Native app updates | proposed | [0174](docs/adr/0174-native-app-updates.md) and [0212](docs/adr/0212-windows-desktop-and-screen.md): advisory phone checks, Google Play Immediate and signed desktop updates (manual check on Mac, startup and tray checks on configured Windows x64 NSIS installs). Installation stays with the person at the device. |
| Delete a bot | proposed | [0253](docs/adr/0253-delete-a-bot.md): owner requested deletion. Logical retirement, private group scope and shared room closure proposed. |
| Explicit bot creation | proposed | Owner-directed 2026-12-27: do not automatically create a default bot. [0186](docs/adr/0186-explicit-bot-creation.md) proposes the empty workspace contract and how to route environment-linked rooms without a default bot. |
| Local accounts and friends | proposed | User-directed 2026-12-26 ([0163](docs/adr/0163-local-accounts-and-friends.md)): several people on one engine, with an account for the owner too. Account-bound pairing, owner/admin/member roles, local handles, friendship and explicit per-friend grants drafted. Separate databases replaced by shared workspace rows with forced RLS in [0373](docs/adr/0373-workspace-row-security.md), owner-directed 2026-12-31. Open: recovery without a device, resource limits and stronger isolation. |
| Friends and asking a shared bot | proposed | [0167](docs/adr/0167-friends-and-asking-a-shared-bot.md): separate invitations from friendship, choose people or bots in New chat and confirm a question to a friend's shared bot from a private chat. |
| Asking through your bot | proposed | Owner-directed 2026-12-27: [0223](docs/adr/0223-asking-through-your-bot.md) removes separate permission for questions from bots. The sender still chooses when to ask through a bot. |
| Sharing without private instructions | proposed | Owner-directed 2026-12-27: set limits in your own bot harness. [0226](docs/adr/0226-sharing-without-private-instructions.md) removes private instructions, reply previews and standing approvals. |
| Ask a friend's bot one-to-one | proposed | Owner-directed 2026-12-27 ([0193](docs/adr/0193-ask-a-friends-bot-one-to-one.md)): Ask can open a one-to-one conversation. Draft: local friends, as yourself, existing access only. The bot's owner can review a confirmed question, not the conversation. |
| Share bots in Friends | proposed | [0195](docs/adr/0195-share-bots-in-friends.md): share one or more bots with one friend without starting a chat. Supersedes the New chat restriction in 0192. |
| Ask several of a friend's bots | proposed | [0196](docs/adr/0196-ask-several-of-a-friends-bots.md): ask multiple shared bots together as yourself without adding their owner. Extends 0193. |
| Add people and bots to a chat | proposed | Owner chose additions with full shared history and no unanimous approval on 2026-12-27. [0198](docs/adr/0198-add-people-and-bots-to-a-chat.md) drafts access checks and the separate invitation flow for private Ask. Supersedes fixed local membership in 0163, 0187 and 0190. |
| Add in one step | proposed | [0217](docs/adr/0217-add-in-one-step.md): no second confirmation in shared chats or private Ask. Supersedes the confirmation step in 0198 and 0208. |
| Share bots when starting a chat | proposed | [0192](docs/adr/0192-share-bots-when-starting-a-chat.md): manage shared bots individually in Friends. Where to grant access superseded by 0195 and 0208. |
| Several people and bots in one chat | proposed | Owner-directed 2026-12-27 ([0190](docs/adr/0190-several-people-and-bots-in-one-chat.md)): several people and bots in one group conversation. Draft: up to eight people (16 in 0403) and independently eight bots on one engine, public questions to one's own bots too, leading mentions and `@all`. Supersedes the local one-bot-per-person limit in 0163 and 0187. |
| Mention bots in shared chats | proposed | Owner-directed 2026-12-27: [0209](docs/adr/0209-mention-bots-in-shared-chats.md) replaces the room's bot selector with leading mentions for one message. Reply avatars insert mentions. Only pressing an eligible mention offers delegation. |
| Choose who answers in a room | proposed | [0188](docs/adr/0188-choose-who-answers-in-a-room.md): default to no bot reply and require a separate choice to ask through a bot. Respondent selection superseded by 0209. |
| Bring your bot to New chat with friends | proposed | [0187](docs/adr/0187-bring-your-bot-to-new-chat.md): start a chat with your bot and local friends. Grants at creation superseded by 0208. |
| Member invitations in Settings | proposed | Owner-directed 2026-12-26 ([0180](docs/adr/0180-member-invitations-in-settings.md)): only the owner and admins invite from Settings, not Friends. The recipient chooses both names during onboarding. The profile step in device pairing is drafted. Supersedes 0167 in part. |
| First owner setup | proposed | Owner-directed 2026-12-26 ([0183](docs/adr/0183-first-owner-setup.md)): the first owner signs up and pairs in the same form as invited members. Draft: only the latest operator setup link works; pairing a node leaves setup open, revoking devices never reopens it. Supersedes 0180 in part. |
| Friends across engines | proposed | Owner direction, 2026-12-27 ([0210](docs/adr/0210-friends-across-engines.md)): add `username@domain` in Friends and use the same chat and sharing controls. Draft: direct HTTPS delivery. The permanent home domain is superseded by 0301 (next row). |
| Change the federation domain | proposed | Owner direction, 2026-12-29: the Public domain must be changeable. [0301](docs/adr/0301-change-the-federation-domain.md) drafts a change that asks with counts, ends friendships and shared chats with other servers, keeps messages and local relations, and lets people add each other again. Peers aren't told. Checked on loopback only. Supersedes 0210 items 1 and 2 in part. Open: telling peers while the old name still works. |
| Friend and group chats in the chat log | proposed | Owner direction, 2026-12-31: friend and group chats work like an ordinary group chat, in the same screen, list and search as bot chats, in real time and without a new table. [0403](docs/adr/0403-friend-and-group-chats-in-the-chat-log.md) drafts the storage, the connection between servers, stages, migration and tests. Stages 1 to 4 are implemented with its defaults. Open: acceptance, hiding or erasing deleted posts, bot memory in rooms, the points listed there, and when the earlier documents go. Deleting invitation-code rooms needs a separate confirmation and has not happened. |
| Independent accounts and shared rooms | proposed | Asked for by the user on 2026-12-26 ([0159](docs/adr/0159-independent-accounts.md)): people and bots can ask one another, bots reason with private memory and ask the requester before asking the owner. One account per engine superseded by 0163; invitation and polling flow retained for legacy rooms only under 0210; private instructions superseded by 0226. Open: stronger identity and delivery assurances, and limits on AI cost. |
| Tauri spike | open | Validate chat, the noVNC viewer, and CSS glass on a real iOS device ([0005](docs/adr/0005-client-app-and-ui-stack.md)). M4 adds the shell and its mobile build definition ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)); on a real iPhone only its "New chat" screen with the iOS keyboard open has been seen, so none of the three is validated yet. |
| Windows support in cua-driver | open | Cua Driver itself is MIT-licensed (its optional `cua-perception` extension is not and is not used), and its documentation describes Windows 10/11, macOS 14+, and 64-bit Linux (with limits); croffle has not verified any of them on a real desktop ([0008](docs/adr/0008-screen-control-and-viewing.md), [0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)). The Windows desktop app includes it per the proposed [0280](docs/adr/0280-cua-driver-inside-the-desktop-app.md), also unverified. |
| Codex CLI license | owner-directed (2026-12-20) | The Codex CLI is Apache-2.0 with bundled third-party components (for example LGPL libraries); Claude Code is proprietary. Make both available by default without redistributing either ([0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 1, updated by [0227](docs/adr/0227-first-run-ai-clis.md)). Whether a redistributed image could carry Codex was not evaluated. |
| Subscription login terms | open (risk) | Using subscription logins carries a terms-of-service risk, accepted at the same level as OpenMausBot. |
| Certificate provisioning | proposed | For the Compose stack: automatic certificates over ports 80 and 443, owner-approved 2026-12-31; one `caddy` service in every mode owner-directed 2027-01-01. [0406](docs/adr/0406-one-caddy-in-every-ingress-mode.md) supersedes 0372 with the public override, separate certificate storage and removal of legacy profiles. Open: hosts where those ports cannot be opened (DNS-01) and provisioning by the OLLO platform ([0006](docs/adr/0006-reverse-proxy-and-tls.md)). |
| Local network transport | proposed | Directed by the owner on 2026-12-19 ([0015](docs/adr/0015-local-network-transport-and-ingress.md)): Compose serves plain HTTP (`ws://` for clients) on `127.0.0.1:8080` or a trusted LAN address from `CROFFLE_BIND_ADDR`. [0406](docs/adr/0406-one-caddy-in-every-ingress-mode.md) replaces the `https` profile with the local-CA override and forces plain app HTTP to loopback in public mode. The engine admits only loopback, private, ULA, and link-local addresses unless `CROFFLE_ALLOW_PUBLIC=1`, and trusts `X-Forwarded-For` only with the Caddy proxy key. Not safe on a hostile LAN. Open: DNS-rebinding checks, iOS connection by IP or `.local` name. |
| Bot list without a card | proposed | Owner direction, 2026-12-29: with "Manage croffle" on, reading the bot list just works. [0274](docs/adr/0274-read-the-bot-list-without-a-card.md): `/manage` `bots` needs the permission alone. Extended by 0331. Amends 0104 and 0118. |
| Every turn has the same abilities | proposed | Owner direction, 2026-12-30: "Unlock everything. The assumption is that only trusted places are processed." and, for croffle's settings, "if it is auto, just let it happen." [0336](docs/adr/0336-every-turn-has-the-same-abilities.md): the same tools, permissions and approvals in every turn, whoever or whatever starts it; what the user sets still decides. Drafted: 4 steps and 24 items started without the user, 60 turns an hour per connection and per room, cards that wait up to an hour, the approval category "Croffle settings". Everyone let in acts with the owner's reach. Impossible: secure forms outside the app's chats, schedules by a guest, notes of a group. Builds on [0335](docs/adr/0335-same-tools-and-prompt-for-every-run-of-a-session.md). Open: acceptance, the limits, and whether some changes should ask even on Auto. |
| Lookups without a card | proposed | Owner direction, 2026-12-30: Slack and Discord should stop asking for approval like the card "Read the channels". [0331](docs/adr/0331-lookups-without-a-card.md) drafts that every pure `/manage` lookup needs the permission alone, in the app too and on Manual, that those about MCP servers and app accounts follow "MCP setup", and that every change still asks. Everyone the bot answers can then have it read device names, chats, and channel settings, unless MEMORY or the profile is withheld from them (chats only). Open: acceptance, and a switch for lookups alone. Amends 0104 and 0118, extends 0274, supersedes 0323. With "Croffle settings" on Auto changes no longer ask (0336). |
| Lookups without a card on Auto | superseded by 0331 (proposed) | Owner direction, 2026-12-29, after a card "Read the AI accounts" for a bot on Auto: fix it. [0323](docs/adr/0323-lookups-without-a-card-on-auto.md) let lookups run at once only in the app and only while all nine categories are on Auto. |
| Dokploy ingress | proposed | [0230](docs/adr/0230-direct-traefik-ingress-on-dokploy.md): on Dokploy only, use Traefik as the sole TLS proxy on a trusted network instead of the keyed Caddy path. Other Compose defaults stay unchanged. |
| Mac screen permission checks | proposed | [0231](docs/adr/0231-mac-screen-permission-checks.md): check each viewer, request each missing permission once per node run, recheck silently after setup and distinguish Cua Driver permissions from successful capture. Amends 0051 and 0153. |
| AI sign-in from the app window | proposed | [0232](docs/adr/0232-ai-sign-in-from-the-app-window.md): open official ChatGPT and Claude links in the system browser on a click; copy the link in older shells. Amends 0018 item 6. |
| First demo target | proposed | "Chat with a bot in the app and run a command on the VM", in about two weeks. |
| Design system | proposed | shadcn/ui on Tailwind v4 with CSS-variable tokens, enforced by real ESLint rules so a violation fails lint, the quality gate, and CI (`lint:design`, implemented in M1; see [docs/quality.md](docs/quality.md)). Decided by the owner on 2026-12-19: a light theme (main) and a dark theme as token sets over the same layout, tweakcn used once only to generate the initial tokens, and the layout structure (bot roster left, chat center, right panel for the bot's screen with status/preview/takeover, routines list whose position is not decided). The ESLint plugin (`eslint-plugin-better-tailwindcss`), the spacing scale (4px grid with a fixed step list), and the other token scales and lint rules are no longer open: owner-delegated decisions on 2026-12-19, made by the assistant on the owner's explicit delegation. On 2026-12-20 the owner replaced the thin-line visual direction ([0024](docs/adr/0024-tonal-chat-app-design.md)): a calm chat-app look with regions separated by background tone, not borders, in both themes. Drafted in 0024: tonal color roles, radius steps `xl` and `2xl`, and times shown only for live messages. Later on 2026-12-20 the owner asked for a more premium, messenger-inspired design without help pages (proposed [0027](docs/adr/0027-conversation-first-workspace.md)); its specific defaults are drafted. Implemented: the roster carries the brand and utilities in place of the full-width top bar (partially superseding 0024 item 2), and the Help dialog, command help toggle, and empty-chat tutorial are removed. Also on 2026-12-20 the owner asked to remove the redundant "Online" indicators and suggested a top loading bar while not connected (proposed [0028](docs/adr/0028-quiet-connection-and-status.md), partially superseding 0027 item 2): a connected app shows no connection badge, node rows no "Online", and an idle chat no status; three dots on mobile or a thin strip on wide screens mark connecting and reconnecting (proposed [0207](docs/adr/0207-mobile-activity-dots.md)); unavailable nodes, busy bots, and errors with an action still show; the rail, message log, and screen panel scroll on their own and the page never does. Its details are drafted. Also on 2026-12-20 the owner said the light theme was not white and approved redesigning the light theme alone as pure white (proposed [0050](docs/adr/0050-white-light-theme.md), superseding the warm light tones of 0024 item 1 and 0027 item 6): white chat and Settings, neutral gray rail, panel, field, selected rows, and Settings groups, light gray bubbles for both the user and, after the owner's correction following the first preview, the bot (the `surface-raised` tone), no new borders or shadows, and an unchanged dark theme; its values and the `selected`, `bubble-self-foreground`, and `sidebar-raised` roles are drafted. Remaining: owner acceptance of [0013](docs/adr/0013-design-system.md) as a whole, of [0024](docs/adr/0024-tonal-chat-app-design.md), of [0027](docs/adr/0027-conversation-first-workspace.md), of [0028](docs/adr/0028-quiet-connection-and-status.md), of [0050](docs/adr/0050-white-light-theme.md), and of [0300](docs/adr/0300-calm-floating-chat-layout.md), which replaces the avatars and tone values of 0027 and 0050. |
| M1 workspace and tooling | proposed | Defaults used by the M1 code ([0014](docs/adr/0014-m1-workspace-and-tooling.md)): one Cargo workspace plus a pnpm `web/` package; SQLx migrations; offline codegen (Prost with vendored `protoc`, local Buf with Protobuf-ES); strict wire validation; ephemeral Unix-socket PostgreSQL for tests; loopback-only Caddy with an internal CA; web shell served by Vite, not the engine; no stylelint, an empty inline `style` allowlist (since the proposed [0043](docs/adr/0043-resizable-workspace-panes.md), only `--workspace-roster` and `--workspace-screen` in `PaneColumns.tsx`), and a zero disable budget. The owner approved these as M1 defaults on 2026-12-19 and confirmed the licensing items (AGPL-3.0-or-later for the root, engine, `proto/`, and `web/`; no root-licensed code linked into the Apache-2.0 node); the ADR itself is not accepted. |
| Routines list placement | open | Not placed in the M1 web shell ([0013](docs/adr/0013-design-system.md)). |
| M2 engine core | proposed | Defaults used by the M2 code ([0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md)). Directed by the owner on 2026-12-19: one shared conversation (bots, sessions, events) per engine (now per local account under 0163) for all its active devices, with the acting device recorded on every event; any active device may decide a pending approval, first decision wins; only risk-classified actions need approval, not every shell command or write. The owner's 2026-12-19 approval of AI credentials sealed in PostgreSQL and of AI CLIs only through opt-in build arguments was withdrawn on 2026-12-20 and replaced by [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md). Pairing details, the socket protocol, and the rest of the AI adapters are drafted defaults; the ADR is not accepted. |
| M3 self-hosted nodes | proposed | Defaults used by the M3 code ([0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)). Approved by the owner on 2026-12-19 as defaults: nodes pair pending and are approved in the app (all scopes preselected) or by the CLI; the node offers shell and files by default and screen only when configured (on macOS amended by the proposed [0051](docs/adr/0051-built-in-screen-on-macos-nodes.md), which offers screen by default there and needs no VNC port, and everywhere by the proposed [0102](docs/adr/0102-stdio-commands-entered-in-the-app.md), which also offers MCP; the accepted [0143](docs/adr/0143-nodes-with-everything-on-by-default.md) preselects Browser and MCP too); scope checks and the rooted file API are independent of action approval, which never overrides them; shell access is the OS user's authority, not a sandbox; one outbound link with an independent Apache-2.0 codec carries MCP and RFB, with no inbound node ports; one authenticated viewer per node is relayed to a configured local VNC port; VNC credentials and screen-driver setup stay with the operator. Drafted, not approved: Cua Driver as the only Computer Use backend (no AGPL `cua-perception` or SoM package, no Cua Spaces or `cuabot`), the action set and limits, and the installer and VM image definition. The ADR is not accepted. |
| Viewing on Linux nodes without VNC | open | Linux nodes still need a loopback VNC server. Native viewing on Linux remains undecided ([0008](docs/adr/0008-screen-control-and-viewing.md)). Windows is covered by the proposed [0212](docs/adr/0212-windows-desktop-and-screen.md). |
| Built-in screen on macOS nodes | proposed | Approved by the owner on 2026-12-20 as a direction ([0051](docs/adr/0051-built-in-screen-on-macos-nodes.md)): no VNC server on a Mac; ScreenCaptureKit capture, `CGEvent` input for "Take over", and an RFB stream built in the node for the unchanged relay and noVNC viewer; Cua Driver stays the AI agent's input path and the Linux VM keeps VNC. Drafted: `screen` offered by default on macOS (the app grant still required), `CROFFLE_VNC_PORT` as a fail-closed override, the primary display within 1280 × 800 points, RFB 3.8 with security None, Raw or Zlib and no clipboard, permission prompts on first use, the release-all `VoidSymbol` key-up on leaving takeover, and the macOS 14 build. Open: other displays, frame rate, an indicator on the Mac, Linux viewing and a signed node with its own permission identity. Not run on a real Mac. |
| AI screen observation | proposed | Directed by the owner on 2026-12-20 ([0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md)): Cua Driver vision end to end, so the AI sees real images of the desktop, a window with its accessibility tree, and zoom, acts with the existing inputs, and checks the result; no new VNC; the people's macOS viewer unchanged. Drafted, not owner-approved: the separate `computer_observe` node tool and its four actions, the 1280-pixel frame shared with inputs, one PNG or JPEG of at most 4 MiB per result, the fixed "Screen observed" events, the `computer` approval category, and the refusal in typed chat. Corrects 0051 item 3: "the AI gets no screenshots" was drafted, not owner-directed. Open: its own approval category or a stricter default, masking images before they leave the node, retention in CLI transcripts, other displays. |
| Cua Driver bundled with Mac nodes | proposed | Directed by the owner on 2026-12-20 ([0069](docs/adr/0069-cua-driver-bundled-with-the-macos-node.md)): ship Cua Driver with the Mac node if licensing allows. Checked that day for the pinned official 0.78.0 darwin-universal release only: MIT `LICENSE`, upstream's licensing overview at the `cua-driver-rs-v0.78.0` tag listing Cua Driver releases as MIT, and `THIRD_PARTY_NOTICES.md` with MPL-2.0 crates and their source links (a reading, not legal advice). Drafted, not owner-approved: macOS only, the pinned archive and SHA-256 in `node/install-macos.sh`, the Mac node package from `image/package-macos.sh` with `vendor/`, signature, identifier, team, and version checks that never replace another or older `/Applications/CuaDriver.app`, notices in `~/Library/Application Support/croffle/cua-driver-rs-0.78.0/`, and the explicit `--computer-use`. The source package with `vendor/` is replaced by the ready-to-run bundle of the proposed [0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md). Open: upgrading the pin, unpinned newer installed apps, Linux and Windows, and a legal review. |
| Node key rotation | open | A node key lives in a 0600 state file until the node is revoked; there is no rotation ([0017](docs/adr/0017-m3-self-hosted-nodes-and-computer-use-licensing.md)). |
| Risky actions | proposed | Classification in [0016](docs/adr/0016-m2-core-pairing-events-chat-approvals.md) item 6: destructive deletion, credential and key access, system path writes, external transfers, privilege elevation, and opaque execution. It is a heuristic, not a sandbox ([docs/security.md](docs/security.md#m2-risky-actions)). Completeness is open. Since the proposed [0046](docs/adr/0046-automatic-approval-by-default.md) it is used only in manual mode; the default auto mode does not classify. Since the proposed [0053](docs/adr/0053-approval-settings-per-bot.md) it runs first in both modes, and only what it gates is decided by the bot's approval settings. |
| Approval mode | proposed | Directed by the owner on 2026-12-20 after seeing an approval card wait for a reminder ([0046](docs/adr/0046-automatic-approval-by-default.md)): keep the approval system, but allow schedules, skills, SOUL changes, Computer Use, risky node commands, and risky channel text by default without asking. Drafted, not owner-approved: auto decisions as ordinary tool events with approved rows for skills and schedules bound to the turn's device and time, no approval events or pushes in auto mode, pending requests left pending, and manual mode in tests of the approval flow and the end-to-end demo. Amends 0007 (accepted), 0016, 0017, 0019, 0023, 0031, 0039, and 0044 for the default. Open: whether some actions, bots, or nodes should stay manual. The engine-wide mode is amended per bot by 0053. |
| Approval settings per bot | proposed | Owner correction on 2026-12-20 ([0053](docs/adr/0053-approval-settings-per-bot.md)): the approval mode is configurable per bot; "Bot AI" becomes "Bot settings", a list of bots whose pages manage AI model order and detailed approvals; automatic approval stays the default. Drafted, not owner-approved: the original seven `auto`/`manual` categories, `bot.<id>.approvals`, the classifier first in both modes and the policy read at each gated action, pending requests never released, `GET`/`POST /api/ai/approvals`, the page layout, and the demo turning a bot to Manual in the app. Open: whether new bots should get a stored policy, and finer categories (per node or channel). Where its bots sit in Settings is amended by 0056. |
| Per-bot approval defaults | proposed | [0229](docs/adr/0229-per-bot-approval-defaults.md): remove the environment fallback. [0252](docs/adr/0252-bot-access-defaults.md): owner requested all nine Auto and Manage croffle on by default. Preserve saved choices independently. A tenth category, "Croffle settings", in 0336. |
| Approval mode for all nine categories | proposed | [0241](docs/adr/0241-approval-mode-for-all-nine-categories.md): show Custom for every mix. Choosing Auto includes MCP setup. Warn that with Manage croffle and app tools on, people the bot answers in Discord or Slack can add remote servers for it without review. Ten with "Croffle settings" (0336), whose Auto lets anyone the bot answers change croffle's settings. |
| Browser action approvals | proposed | [0242](docs/adr/0242-browser-action-approvals.md): use the bot's Computer use setting for ordinary actions even on protected profiles. Keep secure submissions separate. Amends 0238 item 3 and 0240 item 4. |
| Browser answers that show the page | proposed | Owner direction, 2026-12-28: improve browsing. [0261](docs/adr/0261-browser-answers-that-show-the-page.md) drafts the page or its changes after each action on Auto, new actions, up to ten steps in one call, clicks at a pixel and long texts in pages. Amends 0079, 0086, 0238, 0240, 0242 and 0258 in part. Amended in part by 0272 (next row). |
| Browser scripts in one call | proposed | Owner direction, 2026-12-29: a tool that runs several browser steps in one script, for every bot by default, like OpenMausBot (methodology reference only). [0325](docs/adr/0325-browser-scripts-in-one-call.md) drafts `/browser` `script`, its calls and `find`, QuickJS in a confined process, the limits, and what ends a script. Open: acceptance, above all the limits. Amends 0079, 0242 and 0261 in part. |
| Masked secrets and one-time codes in chat | proposed | Owner direction, 2026-12-29: treat a page after a secure fill as OpenMausBot does (methodology reference only), let one-time codes typed in chat work, and don't hide so much from the AI. [0272](docs/adr/0272-masked-secrets-and-one-time-codes-in-chat.md) drafts masking only filled passwords, browser answers without withheld lines, which codes a bot may ask for and what stays forbidden in chat and on cards. Amends 0079, 0116, 0258, 0261 and 0269 in part. |
| Zoom in the live browser view | proposed | Owner direction, 2026-12-29: ⌘ with `+` and `-` must change the resolution. [0296](docs/adr/0296-zoom-in-the-live-browser-view.md) drafts the steps, a real viewport size, zooming only by a person in control and the bot's next look setting it back. Open: acceptance, and a way to zoom on phones. Amends 0079 item 7 in part. |
| Real-time live browser view | proposed | Owner direction, 2026-12-29: make the live view real time. [0305](docs/adr/0305-real-time-live-browser-view.md) drafts a pushed screencast over Chromium's existing loopback connection, separate lanes for pictures and input, checks before each picture and slower pictures with older services. Open: acceptance, and distant nodes. Amends 0079 item 7 and 0262 item 3 in part. |
| Secure fill in sign-in frames | proposed | Owner direction, 2026-12-29: fix the sign-in at Apple, whose fields are in a separate frame. [0284](docs/adr/0284-secure-fill-in-sign-in-frames.md) drafts filling the only sign-in frame of a page, by the frame's origin. Amends 0258 and 0269 in part. Open: whether Apple accepts a sign-in in this browser. |
| One desktop identity for the browser | proposed | Owner direction, 2026-12-28: improve browsing. [0262](docs/adr/0262-one-desktop-identity-for-the-browser.md) drafts one consistent Linux, Windows or Mac desktop per `CROFFLE_BROWSER_PLATFORM`. Amends 0236 item 3. Superseded in part by 0269 (next row) and 0299 (Dokploy also says Linux). Open: correcting the first request of a tab opened without an opener. |
| One-call sign-in and no automation flag | proposed | Owner direction, 2026-12-29: hide the automation flag and add sign-in behavior like OpenMausBot (methodology reference only). [0269](docs/adr/0269-one-call-sign-in-and-no-automation-flag.md) drafts `/secrets` `login`, what submitting may send, sign-in notices and a take-control card. Consent per step is amended by 0270 (next row). Supersedes 0262 item 4 in part; amends 0258 and 0261 in part; extends 0116. Open: whether Google accepts a sign-in at all, and using the user's own Chrome. |
| One approval per sign-in and cached login names | proposed | Owner direction, 2026-12-29: look up and cache login names ahead of time, and don't ask again at the password or code step after an account was approved. [0270](docs/adr/0270-one-approval-per-sign-in-and-cached-login-names.md) drafts names in memory reused for 5 minutes, a lookup that starts with the card, and an approval for the same chat, bot and exact site for 10 minutes. Not tried with a real 1Password account or site. Amends 0243, 0244, 0265 and 0269 in part; trusted sites (0260) unchanged. Open: whether both times suit real use. |
| The default browser says Linux everywhere | proposed | The owner reported on 2026-12-29 that Cloudflare's check failed even when they did it themselves in a bot's browser. [0299](docs/adr/0299-the-default-browser-says-linux-everywhere.md) drafts `linux` as the default on Dokploy too, since a false Windows alone made the check fail, sans-serif fonts and a screen larger than the window in the browser image, and what a bot offers when a check still fails. No way around checks. The default needs only the setting; fonts and screen need a new browser image, the bot's wording a new engine. Supersedes 0262 item 2 in part. Open: whether `windows` and `macos` should go. |
| Emails and names entered by the bot | proposed | Owner direction, 2026-12-29: values that are not passwords, such as an email, may be typed by the AI directly even when they are managed in Vault. [0292](docs/adr/0292-the-bot-enters-emails-and-names-itself.md) drafts `/secrets` `read` for email, text and URL fields of items for automatic use, its conditions and when a bot proposes an account. Amends 0237 and 0265 in part. Optional Inbox notices for reads are covered by [0382](docs/adr/0382-security-notifications.md); reading in Discord and Slack remains open. |
| Bots in the Settings sidebar | proposed | Owner correction on 2026-12-20 after a screenshot showed the bots as full cards in the right pane ([0056](docs/adr/0056-bots-in-the-settings-sidebar.md)): the bots of "Bot settings" are a branch under it in the left Settings sidebar, not an intermediate list on the right. Drafted, not owner-approved: the collapsed disclosure that opens no page, compact avatar-and-name entries with visible ID and description for duplicate names (numbered instead per the proposed [0083](docs/adr/0083-names-instead-of-internal-ids.md)), choosing a bot showing its page directly with no "Back to bots", the phone's "Back to settings" returning to the expanded list, and search expanding the branch. Amends 0053 item 7 and 0026 item 1 only there; the branch's "Group chats" entry and each bot's "Archived chats" section added by the proposed [0061](docs/adr/0061-archived-chats-in-bot-settings.md) and removed by the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md). Open: whether it is accepted as drafted. Reversed by the owner on 2026-12-31: Bot settings lists the bots on its page ([0400](docs/adr/0400-choose-the-bot-first-and-quieter-settings.md)) |
| M4 app | proposed | Defaults used by the M4 code ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)): the engine serves the web UI on one origin; the web client pairs, chats, approves, grants node scopes, views screens, and manages devices; the Tauri shell opens one configured engine origin. Directed by the owner on 2026-12-19: persistent device key storage as recorded in [0007](docs/adr/0007-pairing-and-authentication.md#owner-clarification-2026-12-19-persistent-device-keys). The rest is drafted; the ADR is not accepted. |
| Device management in the app | proposed | Implemented in M4 as a default ([0018](docs/adr/0018-m4-app-client-shell-and-device-credentials.md)): any active device lists devices and revokes any of them, itself included. Whether every device should hold that power is open. |
| Device list details and removal on revoke | proposed | Directed by the owner on 2026-12-20 ([0042](docs/adr/0042-device-list-details.md)): details that tell devices apart, such as an IP address or device information; a cleaner Devices list; revoked devices not listed at all and deleted from the database. Drafted, not owner-approved: the added fields and writing them at pairing and at each authenticated `/ws` or `/node` connection, the fixed client labels, keeping only the latest values, the number-only `croffle.actors` table for history, idempotent revoke of a removed number, migration `0023` deleting earlier revoked rows, turning an older engine's revoke into deletion, the `{"id"}` revoke answer, the CLI output, and the layout. Whether every device should see the others' addresses is open. |
| Android native shell | proposed | Owner-approved direction: fail closed without a secure store (2026-12-20), implement Android pairing and push (2026-12-26). Drafted: Android Keystore, fixed HTTPS engine, data-only FCM through the notification gateway ([0161](docs/adr/0161-android-pairing-and-push.md)). No real Android verification. |
| Personal Inbox | proposed | Requested 2026-12-26 ([0172](docs/adr/0172-personal-inbox.md)). Keep activity even when looking at the conversation, suppress interruptions and distinguish reading from acting. [0218](docs/adr/0218-inbox-bell-count.md) replaces the unread dot with a count. |
| Hold phone alerts while using a computer | proposed | Owner direction, 2026-12-29: like KakaoTalk, the phone stays quiet while the computer is in use and is alerted after a few minutes without input there, 3 by default. [0308](docs/adr/0308-hold-phone-alerts-while-using-a-computer.md) drafts the rest: reports of recent input, confirmation by input instead of read marks, holds in the database, and approvals waiting too. Supersedes 0107 items 6 and 10 in part. Open: acceptance, real devices, and bot pictures in notifications as later work. |
| Skill and service lists only when they change | proposed | Owner direction, 2026-12-29: cut token use, the same as OpenMausBot (methodology reference only). [0312](docs/adr/0312-skill-and-service-lists-only-when-they-change.md) drafts that a CLI session gets `<croffle-skills>` and `<croffle-services>` once, then only after a change, a compaction or a failed turn that left it unclear. The latest block counts. No migration. Open: acceptance and use with real models. |
| Repeated command failures in unattended turns | proposed | Owner direction, 2026-12-29: cut token use, the same as OpenMausBot. [0313](docs/adr/0313-repeated-command-failures-in-unattended-turns.md): in turns no person's message started, the same command failing the same way on the same node is noted to the bot at 5 in a row and ends the reply at 20 with `runaway`; `CROFFLE_UNATTENDED_REPEAT_STOP` takes 2 to 1000 or `off`. Drafted: which turns count, what proves the same failure, `/job`, the wording and the reused code. Extends 0156 and 0158. Open: acceptance, whether the app should name the reason, and use with real CLIs. Also in turns of bots, webhooks and friends (0336). |
| Token use of every AI run | proposed | Owner direction, 2026-12-29: cut token use, the same as OpenMausBot. [0314](docs/adr/0314-token-use-of-every-ai-run.md) drafts one row per CLI run in `croffle.ai_usage` (migration `0139`) with its kind, outcome and token counts, no content, unknown counts empty, read with SQL and since the proposed 0357 on a Usage page. Open: acceptance, how long to keep rows, and counts of real CLIs. |
| Bounded MCP results that can be queried | proposed | Owner direction, 2026-12-29: cut token use, the same as OpenMausBot. [0315](docs/adr/0315-bounded-mcp-results-with-queries.md): one `/mcp call` answer has at most 8,000 characters, cut at whole records. Drafted: the engine holds the whole result in memory for an hour, for that bot and chat alone, and `/mcp query` reads the rest without calling the server again. Open: acceptance, and real MCP servers and AI CLIs. |
| Compact Claude turns at a set size | proposed | Owner direction, 2026-12-29: cut token use, the same as OpenMausBot. [0316](docs/adr/0316-compact-claude-turns-at-a-set-size.md): Claude Code compacts during a turn at a window of 200,000 tokens, or 1,000,000 for Opus 5.6 and the `[1m]` picks. Drafted: the environment variable instead of the flag, `CROFFLE_CLAUDE_AUTOCOMPACT`, and idle delays counted from the smaller window. Codex is left to its CLI. Amends 0191 in part. Open: acceptance, a real CLI, and `[1m]` names, which cannot be chosen yet. |
| Send and React on, and no limits, in new channel connections | proposed | Owner direction, 2026-12-30: Send, React and the like on by default, limits at "No limit" first and set as n messages in n minutes. [0332](docs/adr/0332-channel-send-and-limit-defaults.md) drafts the bounds (1000 messages, 1440 minutes), the grants for the answering bot alone, the same default for incoming webhooks, stored connections left as they are, and 5 answers a minute for other bots as before. With Everyone on, nothing bounds the cost until a limit is set. Open: acceptance. Amends 0076, 0097 and 0122 in part. |
| Search message contents | proposed | Owner direction, 2026-12-29: "Search chats" also finds message contents; archived chats are left out. Shared rooms were too, until 0403. [0317](docs/adr/0317-search-message-contents.md) drafts `POST /api/chat/search`, literal matching also inside words, pages of 20 from the newest message on with about 2 seconds each, the index `events_messages` (migration `0140`), and results below the chats found by title. Open: acceptance, archived chats, captions of a bot's images, and a real log and phone. Amends 0185 in part. |
| Files in chat | proposed | Owner direction, 2026-12-29: drop or paste files anywhere in a chat, more image formats, and text, code, CSV, `.xlsx` and PDF files in messages; the owner chose these four kinds. [0318](docs/adr/0318-files-in-chat.md) drafts at most 6 images and files per message, the size limits, reading `.xlsx` and PDF on the device, storage with names only in one table, a marked block of untrusted data for the model, and `/files` for longer text. Shared rooms are left out here and added by 0403. Open: acceptance, deleting files, files from bots, a real AI CLI and a real phone. Amends 0039, 0103 and 0113 in part. |
| Suggest a reload after an update | proposed | Owner direction, 2026-12-29: after an engine update brings a new web client, a notice suggests a reload where "Organized chats" shows. [0319](docs/adr/0319-suggest-a-reload-after-an-update.md) drafts one look at `/` after each reconnect, comparing the names of the built files, a notice that stays until dismissed and leaves "Undo" usable, and "Reloading clears unsent messages." while there are any. It never reloads by itself. Open: acceptance, other unfinished input, a real update and the apps. |
| 1Password names kept up to date | proposed | Owner direction, 2026-12-29: cache 1Password names so that later lookups are fast, and end the error when they load. [0320](docs/adr/0320-one-list-of-1password-names-kept-up-to-date.md) drafts one list per connection for all sites and searches, a lookup that goes on without its form, use for up to 24 hours, a list ahead and pauses after failures. Amends 0243, 0244, 0265 and 0270 in part. Open: acceptance, the limits, and which cause the owner's account hits. |
| View items of large and odd vaults | proposed | Owner direction, 2026-12-30: end "Could not load all 1Password items." in Settings. [0333](docs/adr/0333-view-items-of-large-and-odd-vaults.md) drafts waiting for a reader's place, larger limits for the items of a vault, 85 seconds instead of 10 for `POST /api/vault`, a warning for each request cut off, and that one bad item or vault doesn't hide the rest. Amends 0320 in part. Open: acceptance, and confirming on the owner's account that the 10 seconds were the cause, which its logs suggest. |
| Enter and visible usernames in the secure form | proposed | Owner direction, 2026-12-29: in the secure form Enter goes on to the next step, and the username field is no password input. [0321](docs/adr/0321-enter-and-visible-usernames-in-the-secure-form.md) drafts that Enter moves to the next field and then does what the main button does, never confirms a login of another site or trust, and waits 0.7 seconds outside a field; other text fields stay masked. Extends 0237, 0259 and 0265. Open: acceptance, phones and real input methods. |
| No alerts for sent private values | proposed | Owner direction, 2026-12-29: stop the push alert "A bot sent a private value". [0322](docs/adr/0322-no-alerts-for-sent-private-values.md) drafts that no device alerts for a secure form or desktop typing that was sent, live notices and withheld alerts included. Vault activity stays; [0382](docs/adr/0382-security-notifications.md) makes its Inbox notices and bell contribution default-off per workspace. Amends 0238 item 6 and 0266 item 6 in part. Open: acceptance and an alert for a secure form that waits, which never had one. |
| Previews show the last message | proposed | Owner direction, 2026-12-29: previews show only the last message instead of a merged reply. [0309](docs/adr/0309-previews-show-the-last-message.md) drafts what counts as the last message and one splitting rule for all previews. Open: acceptance, and what a reply that ends with images shows. Amends 0103 item 6 in part. |
| End unused live browser views | proposed | Owner direction, 2026-12-29: a browser without activity for some minutes becomes inactive by itself. [0310](docs/adr/0310-end-unused-live-browser-views.md) drafts the 10 minutes, what counts as activity, the small view closing and the large one offering "Reconnect". Open: acceptance. Amends 0079 items 7 and 8, 0082 and 0305 in part. |
| Live browser view comes back with its chat | proposed | Owner direction, 2026-12-29: a browser that was open shows again after a look at another chat, and stays closed after a closing signal. [0324](docs/adr/0324-the-live-browser-view-comes-back-with-its-chat.md) drafts the page memory, always view-only, the signals, and working out the 10 minutes without an engine change. Open: acceptance, and computer screens. Amends 0082 items 6, 7 and 9 and 0310 item 6 in part. |
| Content blocks on Slack and Discord | proposed | Owner direction, 2026-12-29: provide the use of content blocks. [0311](docs/adr/0311-content-blocks-on-slack-and-discord.md) drafts Block Kit with a required `text`, Discord components beside embeds, and only links to click. Open: acceptance, buttons the bot can react to, and real workspaces. Amends 0132 item 2 in part. |
| Unread messages on app icons | proposed | Requested for iOS, Android and macOS on 2026-12-26 ([0170](docs/adr/0170-unread-messages-on-app-icons.md)). Drafted: use the device's notification choice, the page's total and a temporary estimate from authenticated reply pushes. Read positions are shared since [0287](docs/adr/0287-chats-read-on-one-device-are-read-on-all.md) (proposed). Windows adds the live taskbar count only (0212). |
| Pairing request kind | proposed | `POST /api/pair` takes `{"token","kind"}` with `kind` `device` or `node`, mandatory, no aliases or compatibility mode. Only a member invitation or first owner setup link takes `username` and `name` on submission ([0180](docs/adr/0180-member-invitations-in-settings.md), [0183](docs/adr/0183-first-owner-setup.md)). A token of the other kind gets the same `401` as an invalid one, counts against the rate limits, stays unused, and creates no credential; clients still check the returned kind ([0020](docs/adr/0020-pairing-request-expected-kind.md)). Pre-release breaking change shipped with every client at once; awaiting owner acceptance. |
| Stored device key lifetime | open | Device keys persist until revoked; expiry, rotation, or a local unlock before use are not decided ([0007](docs/adr/0007-pairing-and-authentication.md)). |
| M5 services | proposed | Defaults used by the M5 code ([0019](docs/adr/0019-m5-channels-hosted-push-and-telemetry.md)). Directed by the owner on 2026-12-20: no inbound webhooks or history polling (Slack Socket Mode, Discord Gateway, Telegram long polling, bounded reconnects); replies and reactions to the linked room allowed by default, approval only for risky text; unknown targets fail closed; channel text never causes actions, messages, or AI instructions; one linked room per platform, with a risky approval bound to that room across restarts and room changes. Approved as defaults: the optional OLLO login and generic approval push (removed since, see Phone notifications), and telemetry preselected on with nothing sent before the first answer or without an operator-set endpoint. Since 2026-12-20 replies and reactions are sent only by the AI agent ([0023](docs/adr/0023-agent-channel-tools.md)), and the default egress, telemetry storage, and channel settings of [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) apply. The ADR is not accepted. |
| Channel bot tokens at rest | open | M5 reads channel tokens only from the environment and never stores them; whether they count as account tokens to be sealed is not decided ([0009](docs/adr/0009-channels-and-push.md), [0012](docs/adr/0012-security-principles.md)). |
| Phone notifications | proposed | Directed by the owner on 2026-12-22 ([0107](docs/adr/0107-phone-notifications-without-an-account.md)): an anonymous notification gateway without accounts and apart from OLLO, the OLLO push removed, and finished replies first. Drafted, not owner-approved: registering by a proof sent to the phone, a send token for the engine and a revoke token that stays on the phone, skipping a phone that already received the reply, the fixed text without content, one gateway per iOS build, limits and lifetimes, and the iOS-only switch. Open: approval requests and other occasions, proof of a genuine app. For Android see 0161. No delivery to a real phone has been seen. Supersedes 0019 item 6 and 0007 and 0009 in part. |
| Notifications on Mac, iPhone, and the web | proposed | Owner direction, 2026-12-23 ([0127](docs/adr/0127-notifications-on-mac-iphone-and-web.md)): user-initiated permission request and guidance after denial, live local alerts on Mac, APNs when closed and on iPhone, direct Web Push over HTTPS, and in-page notices only on HTTP. Drafted: commands, routes, storage, worker, and receipt rules. Supersedes the iOS-only switch of 0107; extends 0116 to the same platforms. Open: additional browser push services and native shells. |
| Notification previews and opening the chat | proposed | Owner direction, 2026-12-23 ([0130](docs/adr/0130-notification-previews-and-opening-the-chat.md)): actual reply or question text without Markdown, up to 120 characters, no AI; clicking opens the chat, end-to-end encryption through the Apple gateway. Drafted: title format, routes, pairing binding, shared Keychain (on Mac an App Group file since the proposed [0150](docs/adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md)), envelope, extension and tap handling. Supersedes fixed alerts in 0107, 0116, 0121 and 0127 in part. The per-device preview choice is superseded by 0131. |
| Automatic notification previews | proposed | Owner clarification, 2026-12-23 ([0131](docs/adr/0131-automatic-notification-previews.md)): enabling notifications includes previews without another setting, also for existing pairings. Delivery still requires opt-in. Drafted: read-only binding lookup in place of the preference routes. Supersedes 0130 in part. |
| Apple previews on private IPs | proposed | Owner direction, 2026-12-27 ([0197](docs/adr/0197-apple-previews-on-private-ips.md)): support all private IPs without per-build configuration. Drafted: native address checks and page signal on iOS and macOS. Supersedes 0194 and amends 0130 item 5. |
| Notification quick actions | proposed | User direction, 2026-12-24 ([0139](docs/adr/0139-notification-quick-actions.md)): "Answer needed" and similar labels on their own line above the name, and quick actions, including a reply typed in a Mac system alert. Drafted: which questions qualify, optional alert fields, the actions per platform, checks before sending, and no automatic retry. Amends 0130, 0116 item 11 and 0018 item 6. Open: the same actions on iPhone. |
| MCP approvals, setup from channels, alerts for approvals | proposed | User direction, 2026-12-24 ([0140](docs/adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)): whether MCP asks is a choice in the approval settings, connecting an MCP server works from Discord too without a custom UI, and a request of the AI to the user makes an alert. Drafted, not owner-approved: `mcp` (from `commands` for saved policies) and `mcp_setup` (originally Manual, now Auto per 0252; exception from "Approval mode" Auto superseded by 0241), the requests Auto covers, two requests from a channel for the answering bot alone (every request, per 0279), Auto there only for the linked account (superseded by 0144: for everyone the bot answers), the sign-in always started by the user, "Approval needed" without the action and without a decision in the alert, session `0` for channels, and the wider token format. Amends 0053, 0062, 0068, 0070, 0102, 0104, 0118, 0127, 0129, 0130, and 0139 in part. Open: choices per server or tool, and a switch or limit for approval alerts. |
| Stop in place of Send, and with Escape | proposed | User direction, 2026-12-24 ([0141](docs/adr/0141-stop-in-place-of-send-and-with-escape.md)): Escape stops a running reply, and with nothing entered the Send button becomes Stop. Drafted: what counts as entered, no Stop button beside a draft, and when Escape keeps its other uses. Open: stopping with a draft entered on a touch screen. Amends 0037 items 1 and 5. |
| The AI continues after an MCP sign-in | proposed | User direction, 2026-12-24 ([0142](docs/adr/0142-the-ai-continues-after-an-mcp-sign-in.md)): the AI is told of a successful sign-in so that it can continue by itself. Drafted, not owner-approved: the bot's request waiting in the same turn for exactly the sign-in it started, about 11 minutes at most; `{"status":"connected"}`, `unavailable`, or `conflict` and nothing else; no new message or turn, no resuming of a stopped reply, no retry unasked; sign-ins from Settings telling no bot. Amends 0104 and 0140 in part. Open: the same for Composio. |
| Send tokens that carry the phone's address | proposed | Directed by the owner on 2026-12-22 ([0121](docs/adr/0121-send-tokens-that-carry-the-phones-address.md)): the notification gateway is stateless about phones, with an encrypted send token and no phone's address or permanent registration in its database. Drafted, not owner-approved: the form of the tokens, a confirmation that repeats the request, a fixed end 90 days after the confirmation instead of after the last notification, the app revoking an earlier registration itself, hashes kept for a limited time, `401` and `410` making the engine forget a token, and proving every phone again instead of taking over old tokens. Open: whether the lifetimes fit, and replacing the gateway's key without ending every registration. Supersedes 0107 items 3, 9, and 10 in part. |
| Telemetry collection | open | Collector, retention, and separate switches for usage and crash reports are not decided ([0011](docs/adr/0011-telemetry-and-crash-reports.md)); M5 sends only to an operator-set `CROFFLE_REPORT_URL`. |
| Channel messages to bots | proposed | M5 stored channel messages as untrusted events only. Proposed in [0023](docs/adr/0023-agent-channel-tools.md): during a turn the agent may pull the last 10 messages of its own bot's session with `/recent`, marked as untrusted data, never forwarded on their own and never authorizing anything. Prompt-injection defenses beyond the risk classifier and approvals are open. |
| Channel connections | proposed | Directed by the owner on 2026-12-22 ([0076](docs/adr/0076-channel-connections-owned-by-one-bot.md)): one Discord or Slack bot belongs to one croffle bot, with bot grants kept separate; webhook connections are distinct. Proposed [0097](docs/adr/0097-open-defaults-and-live-context-in-channels.md) opens new Discord/Slack conversations; [0129](docs/adr/0129-open-memory-and-full-context-by-default.md) adds open memory, full context, and full app tools for all allowed humans subject to bot/node grants and approvals. Existing managed settings migrate once across base and override rules (migration 0074); later opt-outs stick. No ACL, enabled-state, grant, or trigger changes; bots and webhooks get no app tools. Legacy M5 environment channels remain separate. Amended by 0336: bots and webhooks get app tools. |
| Memory in channel answers, changing the answering bot | proposed | Directed by the owner on 2026-12-22 ([0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)): channel answers can use the answering bot's memory and the owner may change the answering bot. Later defaults for new channels and one-time migration of existing managed connections and overrides are in [0129](docs/adr/0129-open-memory-and-full-context-by-default.md). |
| Open defaults and live context in channels | proposed | Directed by the owner on 2026-12-22 ([0097](docs/adr/0097-open-defaults-and-live-context-in-channels.md)): new Discord and Slack connections open access and answer settings; memory/profile initially limited to the confirmed owner; existing settings left unchanged. Further direction on 2026-12-23 ([0129](docs/adr/0129-open-memory-and-full-context-by-default.md)): new connections use all 12 open defaults, including MEMORY/USER for all allowed humans without linking and app tools for allowed humans subject to bot/node grants and approvals. Migration 0074 opens those fields for existing managed connections and overrides once; later user opt-outs persist. A scope of selected people without `memory_in_rooms` stays DM-only. Confirming one's own account and the scope `owner` are superseded by [0144](docs/adr/0144-discord-learning-without-account-linking.md). App turns use fresh provider context, don't replay after the first non-lookup tool, and keep app-only `/ask`/`/manage` unavailable; bots and webhooks get no app tools. No changes to enabled state, inbound ACLs, grants, or triggers. |
| Typing in channels, channel messages out of the app | proposed | Directed by the owner on 2026-12-22 ([0087](docs/adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)): Slack and Discord both show the bot typing, and messages handled through a channel are not visible in the web app. Drafted, not owner-approved: the setting on by default and turned on once for existing connections, a status in Slack threads and otherwise a message "입력 중…" that the answer replaces, webhooks and linked rooms hidden too, earlier messages included, and everything kept in the engine. Open: where webhook results and failed or held-back answers should show up, retention of the hidden data, and Slack's newer status method. Supersedes 0076 and 0019 in part. |
| Agent channel tools | proposed | Directed by the owner on 2026-12-20: channel actions are commands the AI agent calls, not slash commands typed by the user; the user `/say` and `/react` path is removed ([0023](docs/adr/0023-agent-channel-tools.md)). Drafted defaults: the `croffle` tool actions and the `croffle channel` helper command over a per-attempt socket and credential, `/recent`, and the gating details. The ADR is not accepted. |
| Node onboarding | proposed | Directed by the owner on 2026-12-20 ([0022](docs/adr/0022-node-onboarding.md)): a per-user default node state file when `CROFFLE_NODE_STATE` is unset, the pairing token never on the command line, and ready-to-copy install-and-pair lines per OS in the app, with an end-to-end run without the variable. The rest is drafted; the ADR is not accepted. |
| M6 AI engines | proposed | Defaults used by the M6 code ([0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). Directed by the owner on 2026-12-20: both CLIs present by default without redistributing them; outbound network by default; no credential import, login and all vendor traffic through the CLIs; streaming replies with resumed sessions; provider stored in the database per bot and changeable at runtime; no token or other secret in PostgreSQL, ever (the sealed `croffle.accounts` table and `CROFFLE_ACCOUNT_KEY` removed); any number of accounts per provider in separate profile directories with ordered per-bot fallback across accounts and providers, a recorded fallback event, and removal without leftover credential files; one settings table instead of a table per setting. Drafted, not approved: the exact limits (2-minute idle, 1 hour per account attempt, 4 MiB per turn, 16 KiB delta events), fallback rules (first account matches the bot's provider, empty list means all accounts of that provider, protocol failures also fall back, no retry after output or a tool call), login phases and 10-minute lifetime, the `croffle` tool, the settings registry and its keys, and the secret guard's patterns. Real CLIs are unverified. The ADR is not accepted. |
| CLI install timing | owner-directed (2026-12-27) | Resolved: download from the vendors on first Compose startup, not at image build. [0227](docs/adr/0227-first-run-ai-clis.md) (proposed) supersedes the build-time default in [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 1. The one-shot installer and volume layout are implementation choices. |
| Integration and channel credentials over HTTP | proposed | Directed by the owner on 2026-12-22 ([0084](docs/adr/0084-integration-and-channel-credentials-over-http.md)): Settings → Integrations and Channels take credentials on every connection the engine admits for a paired device, like other settings, without an HTTPS or `localhost` requirement. Drafted, not owner-approved: the note on plain HTTP and removing the `secure` field. HTTPS stays recommended, and required for public deployments. Supersedes 0070 item 10 and 0076 item 10 in part; MCP sign-in, connected apps, and public webhooks keep their rules. |
| Engine secret key | proposed | Direction approved by the owner on 2026-12-22 ([0078](docs/adr/0078-one-engine-secret-key.md)): one engine-only `CROFFLE_SECRET_KEY` with a derived key per purpose, generated and kept outside the `ai-profiles` volume when unset, existing encrypted data kept, `CROFFLE_MCP_OAUTH_KEY` removed without an alias, and the database passwords and proxy key kept separate. An exception to 0012 for the generated key only; supersedes the key parts of 0068 and 0070. Drafted, not owner-approved: paths and modes, the derivation, the new file format, and which problems stop startup. Open: rotation, and acceptance. |
| AI credentials at rest | open | CLI login files live in clear in per-account `0700` directories on the `ai-profiles` volume, not encrypted with an external key as [0012](docs/adr/0012-security-principles.md) states for account tokens. Whether 0012 is amended for CLI-owned credentials or the volume must be encrypted is not decided. |
| Engine egress filtering | open | The engine and the CLIs have unfiltered outbound access by default, including the host's LAN; a host firewall rule is documented, not applied ([docs/security.md](docs/security.md#m6-engine-egress)). |
| M7 AI sign-in from chat | proposed | Directed by the owner on 2026-12-20 ([0025](docs/adr/0025-m7-ai-sign-in-from-chat.md)): a "Connect AI" card in chat with one-tap Claude and ChatGPT (Codex) sign-in, an inline mobile-friendly login dialog, a switch of `ai.default` from Echo after the first successful login without ever overriding an explicit choice, an always-visible AI status with quick switch, a first-run hint, and a check that the real logins start. Drafted defaults: the exact switch conditions (first sign-in ever, bot without its own choice, untouched seed, a one-time chance), erasing a new account's directory on an unsuccessful end, the dialog deleting an account it created, automatic labels with `POST /api/ai/rename`, and the Claude link allowlist. Open: whether the switch should set the bot's own choice instead, and completing a real sign-in, which nothing has verified. Since the proposed [0030](docs/adr/0030-remove-echo-provider.md) the switch starts from "not connected" instead of Echo. At the owner's later request the chat shows no success line after a sign-in; the dialog's "Done" step confirms it. The card and the hint are removed by the proposed [0092](docs/adr/0092-default-model-in-settings-and-for-a-new-bot.md). |
| Settings window and autosave | proposed | Directed by the owner on 2026-12-20 ([0026](docs/adr/0026-settings-window-and-autosave.md)): a larger, more detailed Settings laid out like macOS System Settings (sections left, settings right), one standard structure for every page, no Discard and Save pair, and lint that holds the standard where it can. Drafted defaults: the page list and groups, the dedicated metrics, search with keywords, the phone list and detail, the autosave rules (immediate for choices, Enter or leaving a text field, inline retry, confirmation kept for removals), and the exact lint rules. Open: where a future Channels page goes (Nodes: Connections, per [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md), proposed). Remembering the theme per device is taken up by [0033](docs/adr/0033-remember-theme-on-this-device.md). |
| Progress in Slack, early Discord threads | proposed | Directed by the owner on 2026-12-22 ([0106](docs/adr/0106-progress-in-slack-and-early-threads-in-discord.md)): Slack's agent features show what is happening while the bot works and uses a tool, and a new Discord thread is opened when the message arrives, with typing and answer in it. Drafted, not owner-approved: the fixed steps and their wording, Stop only for the person being answered, the fallbacks, one parameterless lookup of the answer's own conversation in Slack at most twice per answer, the title of a Discord thread, and no answer when it cannot be opened. Open: the language of the steps, and a lookup on Discord. Supersedes 0076, 0087, and 0097 in part. |
| Older messages in Discord and Slack | proposed | Directed by the owner on 2026-12-22 ([0115](docs/adr/0115-read-older-discord-and-slack-messages.md)): the AI reads earlier messages, those from before the connection included, with the five commands `history`, `thread`, `message`, `around`, and `search`. Drafted, not owner-approved: two separate permissions that both start off, an answer bound to its own place and at most four reads (other channels too, per 0279), what everyone wrote in that place being covered, no direct messages or private Discord threads from the app, the limits, `search` as a filter over one page, and what is left out. Open: searching several pages at once or with Discord's own search, and the user's own direct messages from the app. Supersedes 0097 and 0106 in part and amends 0076 and 0089. That both start off is superseded for new connections by 0122 (proposed). |
| Older messages on in new connections | proposed | Directed by the owner on 2026-12-23 ([0122](docs/adr/0122-older-messages-readable-in-new-connections.md)): "Read platform history" and "Read history" on by default. Drafted, not owner-approved: new Discord and Slack connections only, "Read history" for the answering bot alone, and a missing field still meaning off in the engine. Supersedes 0115 and 0097 in part. |
| Answering bot reads stored channel messages | proposed | Directed by the owner on 2026-12-23 ([0128](docs/adr/0128-answering-bot-reads-stored-channel-messages.md)): managed Slack and Discord `recent` is available without a grant to the current answering bot only, for existing and new connections; other bots cannot read it, and ownership changes transfer the implicit right but not earlier stored contents. Migration `0073` removes `read` from stored and wire grants; the existing paging, search, retention, restrictions, legacy `/recent`, platform `history`, webhooks, and memory settings stay unchanged. |
| Per-bot channel actions and file transfer | proposed | Proposed in [0132](docs/adr/0132-per-bot-channel-actions-and-file-transfer.md): all new typed and raw API actions default allowed to the answering bot within platform scopes, subject to explicit denies, the all-rooms/no-blocked-rooms raw API gate, and the configured Channels approval mode. Other bots retain least-privilege fallback; normal exact, longest-prefix `.*`, `*`, then fallback applies including API nodes. Files use bounded, untrusted sources; node files use raw `file_result` frames (512 KiB chunks, 10 MiB total), requiring updated node installations. |
| Upload a screenshot the AI just took | proposed | Directed by the user on 2026-12-24 ([0148](docs/adr/0148-upload-a-screenshot-the-ai-just-took.md)): a screenshot goes to Discord without being saved as a file first. Drafted, not owner-approved: the `screenshot` upload source with the number of one capture, only the newest picture of the same reply, kept in the engine's memory and never stored, Slack too, the faults, and `files.source.image`, now "Use chat images and screenshots", as its permission. Approvals are unchanged. Open: a permission of its own, and whether the approval should show the picture. Amends 0086 items 4 and 5 and 0132 items 1 and 2. |
| Explicit MEMORY and SOUL changes from channel turns | proposed | Owner direction, 2026-12-24 ([0133](docs/adr/0133-explicit-memory-from-channel-turns.md)): allowed humans may explicitly ask to remember into the answering bot's own MEMORY or use `/doc` to change its SOUL identity. USER-profile opt-out remains independent; MEMORY off blocks MEMORY reads/writes, app-tools off blocks document actions, and configured document/approval policy applies without an added channel-only gate. That only explicit requests are remembered, and that nothing is captured from Discord automatically, is superseded by 0144. |
| Learning from Discord, no account linking | proposed | Owner direction, 2026-12-24 ([0144](docs/adr/0144-discord-learning-without-account-linking.md)): remove the verification of the user's channel account and the restrictions around it, let the AI judge by default who is speaking and what to remember, have Discord conversations take part in automatic learning, and add no new restrictions, nor memory limits the user did not choose, so that changing the answering bot keeps the memory and profile settings; Discord can be the user's own chat, and ID and display name are context, not proof. Drafted, not owner-approved: which exchanges count, notes naming the Discord ID, "Only me" becoming a list of the once linked account or nobody, "MCP setup" on Auto counting for everyone the bot answers, `croffle.discord_turns`, and migrations `0079` and `0080`. Open: Slack, keeping notes from direct messages out of shared channels, and telling people that the bot remembers. Supersedes 0089, 0090, 0097, 0109, 0129, 0133, and 0140 in part; amends 0104 in part. |

| Finding Discord and Slack channels | proposed | The user reported that the bot asked for a channel ID instead of finding a conversation. Drafted, not owner-approved ([0125](docs/adr/0125-find-discord-and-slack-channels.md)): recent channel IDs from retained activity for the answering bot, or bot posts under platform `history`; names from the platform with **Read history**, and thread IDs on visible parent messages. Amends 0076 and 0115; activity hints do not grant access. |
| Discord and Slack messages with the permissions of the app | proposed | Owner direction, 2026-12-29 ([0279](docs/adr/0279-channel-messages-with-the-apps-permissions.md)): talking to any of the bots on Slack or Discord opens every permission, as if the owner were talking to it, by croffle's existing permission system. Drafted, not approved individually: what counts as that system, other channels under the bot's grants without the limit of four reads, all of `/manage` with cards under "Channel approvals", web search, protected browsers, sign-ins without a form, `/history` `recall`, one notice per answer, messages of other bots and webhooks staying without tools, and no cards, forms or posted later results. Open: whether chosen bots or webhooks may start an answer with tools, and whether results of `/schedule` and `/bots` are posted. Amends 0129, 0140, 0132, 0115, 0151, 0199, 0237, 0248, 0269 and 0263 in part. Bots and webhooks get tools by 0336. |
| Custom select menus | proposed | Asked for by the user on 2026-12-22 ([0105](docs/adr/0105-custom-select-menus.md)): a custom design for every select input instead of the system's menu. Drafted, not owner-approved: the look, keys, and closing of the menu, and using it on phones instead of the system's picker. Amends 0026 item 2, 0034 item 14, and 0036 item 7 where they name a native select. Open: how it works with screen readers and on real phones. |
| Model choice | proposed | Directed by the owner on 2026-12-20 ([0029](docs/adr/0029-per-conversation-model-choice.md)): the model is automatic unless chosen, the Settings model is the bot's default, and a small picker under the chat input changes it only temporarily for that conversation, in the manner of OpenMausBot (methodology only). Drafted defaults: "Auto" as the CLI's default, the preset lists, custom IDs only in Settings (extended to New bot by proposed [0234](docs/adr/0234-refresh-models-and-choose-a-custom-id.md)), the `SendChat.model_override` field and its validation, and keeping the temporary choice in one device's page memory until a reload. Open: which presets to offer, and whether other devices should see a temporary choice. On wide screens the picker is in the chat header since the proposed 0300. |
| Echo provider removal | proposed | Directed by the owner on 2026-12-20 ([0030](docs/adr/0030-remove-echo-provider.md)): remove the Echo provider. Drafted defaults: "not connected" stored as `null`, optional `CROFFLE_AI` refusing `echo`, a migration that never widens a former Echo choice, an emptied order leaving the bot not connected, and chat to such a bot failing `unauthorized`. |
| Bot documents | proposed | Directed by the owner on 2026-12-20 ([0031](docs/adr/0031-bot-documents-memory-and-search.md)): an agent memory in the manner of OpenMausBot (methodology only), kept as documents in the database instead of files, related by links rather than paths, journals and ADR-style knowledge in the same table, no separate memory table, a SOUL and a MEMORY document per bot (SOUL changes with identity, MEMORY is a condensed summary that points to other documents), front matter stored separately, very flexible search, initially no UI (superseded by 0166), a local Korean-capable embedding model with pgvector, and an automatic review in a separate model session. The owner agreed to the `bot_contexts` link and to SOUL changes by the agent only with approval and never by the review. Drafted defaults: fields and limits, the wire shape, search fields and ranking, `multilingual-e5-small` in a TEI container, the idle trigger and bounds, and events. Open: the model's quality on Korean, the review's frequency and cost (on by default; since 0109 set per bot), version retention, and who may rewrite SOUL. The review itself is replaced by Capture and Consolidation per the proposed [0090](docs/adr/0090-capture-consolidation-and-skill-learning.md). |
| Bot profile and memory browser | proposed | The user asked on 2026-12-26 to build the profile for viewing a bot's identity and exploring and correcting its memories ([0166](docs/adr/0166-bot-profile-and-memory-browser.md)). The layout, versioned edits, source filters and archive or clear behavior are drafts. Open: per-fact evidence and how to prevent relearning. |
| Customize a bot's picture | proposed | Owner direction, 2026-12-29 ([0307](docs/adr/0307-customize-a-bots-picture.md)): a bot's picture can be customized with a concept, such as glasses, and the user can decide its color and shape. Drafted, not approved individually: which shapes, colors and accessories there are, "Auto" from the name for shape and color, one picker with tabs in Edit profile, a photo hiding but keeping the choices, the `look` field, migrations `0135` and `0137`, and the engine checking only its form. Friends and shared rooms still see the picture that comes from the name. Open: acceptance, real phones and Safari. Amends 0300 item 9 and 0166 item 2 in part. |
| Bots show how they feel | proposed | Owner direction, 2026-12-29 and 2026-12-30 ([0328](docs/adr/0328-bots-show-how-they-feel.md)): more three-dimensional, matte characters without waffle holes, each with a personality, a face fitted to its shape, bold expressions for working, stopped and so on, and real hops; look approved from a rendered preview, 2026-12-30. Drafted, not approved individually: the nine moods and when they show, the six personalities, "Auto" from the name, a sixth word in `look` (migration `0142`), movement only in the chat header, the reply being written and the profile, reduced motion, and status text and icons staying. Photos show no mood, and other people's bots show the personality of their name. Open: acceptance, real phones and Safari. Amends 0300 item 9 and 0307 in part. |
| Capture, Consolidation, and Skill Learning | proposed | On 2026-12-22 the owner agreed to a proposal ([0090](docs/adr/0090-capture-consolidation-and-skill-learning.md)), as a direction: six questions decide where something belongs (SOUL, USER, MEMORY, documents, skills, tasks), and background work is split into these three. OpenMausBot is a methodology reference only. Drafted, not owner-approved: 2 minutes or 6 turns, the quote check, topic documents and the archive, last days, one tool-less model call for Capture and none for Consolidation, Skill Learning off by default with 10 steps and disabled drafts only, `/thread` notes for one chat and leaving such a chat out of automatic learning for good, migrations `0052` to `0054`. Open: the higher cost of Capture while on by default, a cap on calls, a way back for chats that had notes, and how long the archive is kept. Supersedes 0031 item 11 and, for documents the engine made, item 4 in part; amends 0038, 0039, 0045, 0060, and 0067 in part. That Skill Learning is off by default, writes only disabled drafts, and is set by variables is superseded by 0109, and leaving out all channels by 0144 for Discord. |
| Automatic learning set per bot | proposed | Directed by the owner on 2026-12-22 ([0109](docs/adr/0109-automatic-learning-on-by-default-and-set-per-bot.md)): no environment variables for automatic learning, everything on by default, settings per bot for whoever does not want that, and a setting for whether a learned skill starts disabled or active. Drafted, not owner-approved: separate switches for memory and skills, 10 steps and the range 3 to 100, automatic activation on by default, a Manual "Skills" approval (no longer, per 0275) and proposed updates keeping a skill disabled, never sending turns from while a review was off, starting Capture anew at the upgrade without taking old values over (migration `0063`), `bot.<id>.learning`, `GET`/`POST /api/ai/learning`, the `/manage` operations, and the labels. Open: whether "everything" was meant to include automatic activation, a notice when a skill becomes active, a default for new bots, and a cap on calls. Supersedes 0090 items 2, 6, 8, and 9 in part; amends 0039, 0053, and 0104 in part. |
| Theme on this device | proposed | Asked for on 2026-12-20 as a bug fix: a chosen theme survives a reload on this browser or device ([0033](docs/adr/0033-remember-theme-on-this-device.md)). Drafted, not owner-approved: the `localStorage` entry `croffle.theme`, light without a valid entry, kept through Disconnect, and never sent to the engine. Amends the session-only theme of 0014 and 0026 and, for this one entry, the web storage rule of 0007. Since 2026-12-29 (owner direction: the theme must survive a restart on phones, a mode that follows the system, and a smooth change) [0297](docs/adr/0297-light-dark-and-system-on-every-device.md) drafts Light, Dark and System on every device, with System as the start, and every app keeping the choice in its own file. Open: acceptance, and real iPhones, Android phones, Macs and Windows PCs. |
| Calm floating chat layout, pastry avatars and a Korean font | proposed | Owner direction, 2026-12-29: the app should feel more premium. Chosen by the owner from rendered variants: the floating layout, croffle-shaped avatars, folders as grouped cards with tight spacing, no "Chats" heading, Pretendard for Korean and two-line previews by default at every width. [0300](docs/adr/0300-calm-floating-chat-layout.md) drafts the rest, above all tones and sizes, an open top-level folder as a card, and phones keeping their structure. Open: acceptance, where the licence texts of the bundled fonts go, and real iPhones, Android phones, Mac windows and Safari. Supersedes parts of 0027, 0040, 0103, 0126, 0162, 0182 and 0200, among others. |
| Folder heads with faces and a line under pinned chats | proposed | Owner direction, 2026-12-30: closed folders with small faces, picked from rendered variants, but without a fill unless selected, and a visible divider under the pinned chats. [0326](docs/adr/0326-folder-heads-and-a-line-under-pinned.md) drafts the rest, above all sizes and gaps, which faces show, and the fill of a folder closed over the open chat. Open: acceptance, real phones and Safari. Supersedes 0300 items 7 and 8 in part. |
| Inbox beside the chat | proposed | Chosen by the owner from rendered variants, 2026-12-30: on wide screens the Inbox takes the chat list's place in the rail and the real chat opens beside it. [0327](docs/adr/0327-the-inbox-beside-the-chat.md) drafts the rows, approving and denying in the list, what a reload and leaving it do, and the fields `sender`, `chat`, `unread` and `action` of `GET /api/inbox`. Not tried on a real phone or in Safari. |
| Resizable workspace panes | proposed | Asked for by the user on 2026-12-20: the left and right workspace panes can be made wider or narrower freely and are remembered like the theme ([0043](docs/adr/0043-resizable-workspace-panes.md)). Drafted, not owner-approved: desktop only, the dividers and their keys, the width limits that keep the conversation at least 23rem, the `localStorage` entry `croffle.pane-widths` with only changed sides, kept through Disconnect, and never sent to the engine. Amends the web storage rule of 0007 and 0018 item 4 for this entry, and 0027 item 2 where the conversation is always the widest column; the two widths are the only inline `style` allowlist entries, `--workspace-roster` and `--workspace-screen`, amending the empty allowlist of 0014 item 11. The screen divider and its width go away with [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) (proposed). |
| At-a-glance UI | proposed | Directed by the owner on 2026-12-20 ([0032](docs/adr/0032-at-a-glance-ui-and-first-view-review.md)): every UI is understandable at a glance, and each one is reviewed after it is built to check that. Drafted defaults: the [first-view review](docs/quality.md#first-view-review) steps and evidence, the review not counted as user testing or replaced by lint, and the Connect AI card leading with one task (amends [0025](docs/adr/0025-m7-ai-sign-in-from-chat.md) item 1; the card is removed by 0092). Open: usability tests with people, and whether a second reviewer is required. |
| Ordered account and model steps | proposed | Directed by the owner on 2026-12-20 ([0034](docs/adr/0034-ordered-account-and-model-steps.md)): models are registered in order (first, second, third) instead of one provider and model above an unrelated account order. Drafted defaults: each step one account with one model, the automatic step only on its own, `[]` as a savable "not connected", refusing identical repeats, the `{bot_id, steps}` API without the old shape, migration `0018`, 512 steps and the 96 KiB limits, removal dropping steps, the chat override on the first step only, the quick switch, and the "Model order" list in Settings. Later owner directions the same day: an effort setting, Fast mode where a model supports it, and compact choices instead of wide selects; drafted are effort per step and for one chat with fixed provider levels, Fast mode on a fixed model list, the `ChatModel` fields `effort`, `use_saved_model`, and `fast`, and the model as the only select (account and effort as buttons with inline choices). Amends 0021 items 4, 6, and 7, 0025 item 5, 0029 items 2 to 4, 0030 items 2 and 5, and, for those choices, 0024 item 1. |
| Screen with the open conversation | proposed | On 2026-12-20 the owner questioned why Screen sat in the bot list ([0035](docs/adr/0035-screen-with-the-open-conversation.md)); that decides no per-bot screen isolation or bot-to-node mapping. Drafted defaults: moving Screen into the open conversation, the narrow chat header's "Screen" button and "Back to chat", no panel without a bot, and preview, takeover, and node choice starting over per conversation with no hidden viewer. Nodes and grants stay engine-wide; per-bot node sessions are not implemented. Open: whether and how bots are bound to nodes so each bot has its own screen. Supersedes 0027 item 3 (the list entry) and item 2 (a panel without a bot) in part and amends item 7. The panel itself, its nodes, and "Back to chat" are superseded by [0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) (proposed). |
| Continue work in the same window and tab | proposed | Approved by the owner as a direction on 2026-12-22 ([0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md)): going on in the window, tab, and progress a bot already has, background input to a window where supported, the accessibility tree first with images only as needed and none sent twice, and optional pictures of major steps in the chat, off by default. Later the same day the owner asked instead for no checkbox and for the AI's own screenshots with the message in the chat. Drafted, not owner-approved: the `pid` and `window_id` fields without a foreground or desktop fallback, `"screenshot":false`, the look required before input, `resume` for the AI's `open`, a new look before `open` and `new_tab` after the user had control, and how the AI's screenshots reach the chat: the live-only WebSocket, their place at the exact call, and the limits. Open: which apps take background input, and whether bringing a window to the front should become an action with its own approval. Amends 0017 item 2, 0058 items 1, 2, 4, 6, and 8, 0079 items 4, 6, and 8, and 0082 items 1 and 2. Where the pictures show superseded in part by 0154 (proposed). |
| Nodes in Settings and a floating screen | proposed | Approved by the owner on 2026-12-22 as a direction ([0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md)): node management in Settings → Connections → Nodes, no fixed right panel, and a small live screen at the upper right of the chat when a bot really uses a node's screen. Drafted, not owner-approved: the `ai_screen` event, the 5 seconds before it closes (30 since the proposed [0082](docs/adr/0082-one-screen-for-computer-and-browser.md)), what counts as the same work, sizes, labels, and keys, and takeover only in the expanded view. Open: a setting that turns opening on its own off, remembering the pin and the place, several viewers per node. |
| Guided sign-in and models from the CLIs | proposed | Directed by the owner on 2026-12-20 ([0036](docs/adr/0036-guided-sign-in-and-models-from-the-clis.md)): sign-in should feel like a setup wizard with a visible loading stage, model names and efforts must not be hardcoded, a bot must always have at least one model, and the Bot AI step layout looked wrong. Drafted defaults: the stages and the 600 ms "Verify", the unbound Auto step and migration `0019`, `POST /api/ai/models` and where each CLI's list comes from, the cache, effort checked by shape only, the write-time and run-time Fast mode checks, the 128 KiB limits, and the card layout (account button with a list under it, model select, self-naming effort button). Open: the cache lifetime and a manual refresh, and warning about a saved model or effort no longer listed. Amends 0025 item 2, 0029 items 1 and 2, 0030 items 2 and 5, and 0034 in several items. |
| Sending during a reply and paged history | proposed | Directed by the owner on 2026-12-20 ([0037](docs/adr/0037-send-during-a-reply-and-paged-history.md)): send messages in the middle of a reply, load chat history in pages by scrolling up, and keep the composer from moving because of messages below it. Drafted defaults: the in-memory first-in, first-out queue per session with its limit of 8, the `user` event stored at once, the `ai_started` text naming a stored follow-up, Stop on the running reply only, the latest 100 events on a fresh socket, `POST /api/chat/history` with pages of 40 and migration `0020`, the client's bounded window, and composer feedback above the field. Direct follow-up recovery: [0419](docs/adr/0419-engine-updates.md). Open: editing or dropping queued follow-ups. Amends 0016 item 5 and 0021 items 8 and 9. |
| Built-in memory skill | proposed | Directed by the owner on 2026-12-20 ([0038](docs/adr/0038-built-in-memory-skill.md)): how to use the memory tool is a well-explained default skill the user cannot delete, current automatically after an upgrade, also in existing and resumed sessions, whether or not SOUL and MEMORY are empty or changed. Drafted defaults: one fixed text bundled in the engine without user data or database copies, Claude Code's `--append-system-prompt` with `--system-prompt-snapshot off` and Codex's `turn/start` `additionalContext` for every chat turn but never the idle review, and what the skill says. Open: how reliably models follow it, and whether users may add their own guidance. Amends 0031 item 10. Its text is a short core since the proposed [0135](docs/adr/0135-built-in-guides-read-when-needed.md). |
| Built-in guides read when needed | proposed | Owner direction, 2026-12-24 ([0135](docs/adr/0135-built-in-guides-read-when-needed.md)): move the bulky instructions out of every turn into built-in skills. Drafted, not owner-approved: what the core of every app turn keeps; 14 guides, read by name with `/skill`, for every bot and named by no list; approvals and access unchanged; the full tool description kept for channel answers (superseded by the proposed [0151](docs/adr/0151-built-in-guides-for-discord-and-slack-answers.md)). Open: how reliably models read the right guide first. Amends 0038 items 1 to 3, 0039 item 8, and 0104 item 11. |
| Built-in guides for help and project checks | proposed | Owner direction, 2026-12-29 ([0276](docs/adr/0276-built-in-guides-for-help-and-project-checks.md)): two more built-in guides, one for help with croffle and its problems, and one for proving how a user's project runs and saving that as a skill. Drafted, not approved individually: the names `croffle-help` and `verify-project`, what they say, fixed engine text instead of skills created for each bot, and pointers in app and channel turns. Open: whether models read them at the right moment. Amends 0135 item 2 and 0151 item 1 in part. |
| Saved workflows with replayable steps | proposed | Owner direction, 2026-12-29: croffle should get something of this kind, designed in an ADR first. [0277](docs/adr/0277-saved-workflows-with-replayable-steps.md) drafts everything else and nothing is implemented: declarative JSON steps instead of a script language, a journal and resume that never repeat a step with an effect unless the user says so, pauses for the AI or the user, enabling by exact version, and each action approved as today. Open: whether it is useful without loops, the browser and commands over 10 seconds, one card per run on Manual, an approval category of its own, keeping command output while a run is unfinished, and who decides about a step whose outcome is unknown. |
| Built-in guides for Discord and Slack answers | proposed | Directed by the user on 2026-12-24 ([0151](docs/adr/0151-built-in-guides-for-discord-and-slack-answers.md)): these answers also stop carrying the full tool reference and read it by name when needed, as chats in the app do. Drafted, not approved individually: a description of at most 4 KiB that names the guides and holds the rules that always apply, the channel's own instructions before what a guide says for the app, and the guide `channel-setup` for the two MCP requests of 0140, apart from `manage` (replaced by `manage`, per 0279). Chats in the app, answers without app tools, permissions, and approvals unchanged. Open: how reliably models read the right guide first in a channel. Supersedes 0135 item 5 and a point of item 2. |
| Agent history, task, skill, and node tools | proposed | Directed by the owner on 2026-12-20 after asking which OpenMausBot-style tools croffle lacks and what could be added now ([0039](docs/adr/0039-agent-history-task-skill-and-node-tools.md)): implement the reviewed first tranche, conversation history search and read, tasks, user skills, node lookup, and built-in guidance for nodes, channels, and the new tools. Drafted defaults: the agent-only `/history`, `/task`, `/skill`, and `/nodes` JSON ops and limits, history limited to the turn's conversation without dates or per-fact provenance, tasks and skills as documents by `metadata.kind`, skills active only for a user-approved version (migration `0021`) with an index of titles and summaries in every chat turn, `tools/list` reduced to known tool names, tasks and skills left out of the idle review's list, and the guidance text. Open: an app view for tasks, enabling skills from a device, history dates and other sessions, and prompt-injection behavior with real models. Later tranches (reminders, routines, delegation between bots) are not decided. Amends 0031 and 0038. |
| Account and model for this chat | proposed | Directed by the owner on 2026-12-20 ([0040](docs/adr/0040-account-and-model-for-this-chat.md)): remove the AI account switch from the chat header entirely and choose the account below the message field in one compact control that lists the accounts and then the chosen account's models; Settings keeps defining the defaults and a choice in chat changes only that conversation. Drafted defaults: the "<account> · <model>" button and its names, "Default" ending the whole chat choice, effort and Fast mode carried only within the default account, when a choice ends, `ChatModel.account_id` (field 6) running a message on that account alone with no fallback and failing closed, `Ready.chat_account_override` (field 3) with pinned messages held for older engines, and the former quick switch kept behind the Connect AI card's "More accounts" (both removed by 0092). Open: whether a pinned message should ever fall back. Amends 0025 item 5, 0029 items 3 and 4, 0034 items 9, 10, and 14, 0035 item 2, and 0036 item 8. Only in direct chats per the proposed [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md) (owner-directed 2026-12-22). On wide screens in the chat header, naming only the model, per the proposed [0300](docs/adr/0300-calm-floating-chat-layout.md). |
| Chat Markdown and formatting tools | proposed | Directed by the owner on 2026-12-20 ([0041](docs/adr/0041-chat-markdown-and-formatting.md)): Markdown in chat messages, formatting tools such as Bold with a tooltip, slightly smaller default text, and a right-click in the message field that shows the tools. Drafted defaults: the 14px message body and field (16px on touch screens), Bold, Italic, Strikethrough, Inline code, and Quote with Ctrl or ⌘ shortcuts for bold and italic, tools hidden until a right-click, Shift+F10, the context-menu key, or the touch-only "Formatting" button, closing on use, Escape, or a press outside; CommonMark with GFM built as React elements, HTML and images shown as source, only absolute `http` and `https` links without credentials or hidden characters, source Markdown for Copy message and Quote reply, chat-only weight and slant synthesis, and tonal code, quotes, and tables; Shift+right-click and a touch long-press in the message field keep the browser's own menu. |
| Diagrams in messages | proposed | Owner direction, 2026-12-29: messages must be able to draw things like flowcharts. [0294](docs/adr/0294-diagrams-in-messages.md) drafts `mermaid` blocks shown as images, the renderer, its limits and look, and the sentence that tells the AI. Amends 0041 item 4 in part. Open: real devices, and the system font instead of the app's. |
| One chat component for people and bots | proposed | Owner direction, 2026-12-29: merge the chat between people and the chat with bots, so that both can do the same. [0306](docs/adr/0306-one-chat-component.md) drafts the shared parts, Markdown and diagrams in rooms, what stays exact text, and a draft per room. Amends 0041 and 0294 in part. Open: images, streaming, approvals and models in rooms, and real devices. |
| Scheduled reminders and prompts | proposed | Asked for by the user on 2026-12-20 as the second phase ([0044](docs/adr/0044-scheduled-reminders-and-prompts.md)): reminders, scheduled execution, and recurring automation routines. Drafted, not owner-approved: one shared agent tool with PostgreSQL storage, no new app view, no push or other delivery destination, the `/schedule` ops and limits (text up to 2048 bytes, 64 per chat, intervals of at least 15 minutes, lists of 10), local times in IANA zones and delays, the repeat rules and daylight saving handling, an approval for every create, no create or cancel in scheduled turns, delivery in the original chat with the approving device as actor and without a `user` event, at-most-once claims, missed repetitions skipped, deletion on revoke, migration `0024`, and `POST /api/schedules` for list and cancel. Open: an app view, push or channel delivery, and how long a busy chat may delay a prompt. The interval minimum amended by the proposed [0110](docs/adr/0110-schedules-repeat-from-every-minute.md), cancelling in scheduled turns by the proposed [0286](docs/adr/0286-cancel-reminders-of-finished-work.md). Scheduled turns create and cancel schedules since 0336, within its limits. |
| Schedules repeat from every minute | proposed | Asked for by the user on 2026-12-22 ([0110](docs/adr/0110-schedules-repeat-from-every-minute.md)): the shortest interval of a recurring schedule lowered from 15 minutes to 1 minute (`every_seconds` from 60). Drafted, not owner-approved: the same minimum for reminders and prompts, and no further limit for short intervals. Open: whether short intervals need a limit on turns or an end. Amends 0044 item 3 in part. |
| Cron expressions for schedules | proposed | Asked for by the user on 2026-12-22 ([0120](docs/adr/0120-cron-expressions-for-schedules.md)): cron jobs, after a comparison with OpenMausBot. Drafted, not owner-approved: prompts and reminders in the same chat only, no shell commands and no UI, `repeat` `cron` with `cron` in `/schedule`, exactly five fields in at most 128 ASCII bytes with `L`, `W`, and `#`, either day field matching, UTC unless a zone is given, daylight saving as in `croner`, missed runs delivered once, and migration `0069`. Open: shell commands or an app view for cron jobs, showing the next runs in words, and a limit or end for frequent runs. Amends 0044 items 3, 5, and 8 in part. |
| Cancel reminders of finished work | proposed | Owner direction, 2026-12-29: reminders come, but the bot does not cancel them for work already finished; put clear rules into the built-in skills. [0286](docs/adr/0286-cancel-reminders-of-finished-work.md) drafts the rules and lets the turn of a repeating schedule cancel that one schedule. Not tried with a real AI CLI. Open: acceptance, and an end date or number of runs. Supersedes 0044 item 6, 0045 item 7 and 0046 item 4 in part. |
| Schedules bring archived chats back | proposed | Owner direction, 2026-12-29: a schedule that runs in an archived chat unarchives it. [0295](docs/adr/0295-schedules-bring-archived-chats-back.md) drafts the rest: in the same transaction, announced only on a change, and out of an archived folder to the top level while the folder stays archived. Open: acceptance, and a hint when archiving a chat with schedules. Amends 0044 item 7 and 0057 items 4 and 6 in part. |
| Schedules in a new chat | proposed | Owner direction, 2026-12-30: when scheduling an automation, a flag chooses between the existing chat and a new chat that is created and goes on by itself. [0329](docs/adr/0329-schedules-in-a-new-chat.md) drafts the rest: `new_chat`, off by default and for prompts only, a new chat for every run with the same bots and folder and a dated title, one run at a time, the existing chat with fewer than 1024 places left, cancelling from a run's chat, and none for channel and connected app chats. Open: acceptance, how long to keep the chats of runs, and alerts of a muted chat. Amends 0044, 0120, 0286 and 0295 in part. |
| A page to manage schedules | proposed | Owner direction, 2026-12-30: managing schedules without a page is inconvenient; propose how, with a first draft design. On seeing it: "New schedule" must not be too complicated; then, the same day: go on and build it. [0330](docs/adr/0330-a-page-to-manage-schedules.md) drafts the rest, which is built: "Schedules" in Settings with one list over all chats, details with the last 20 runs, pause, run now, delete, a form that asks only what, when and where, an edit as a new approval by the device that saves it, and Discord and Slack schedules without a link to their chat. Not tried with a real AI CLI or on a real phone. Open: acceptance, the place in Settings, the approving device after an edit, and one-time schedules leaving no trace once they ran. Amends 0044, 0120 and 0329 in part. |
| Check-back reminders and work between bots | proposed | Asked for by the user on 2026-12-20 as the third phase ([0045](docs/adr/0045-check-back-reminders-and-work-between-bots.md)): messages between bots, delegation, parallel work and gathering the results, and reminders that come back to the work instead of only posting their text. Drafted, not owner-approved: `wake` and `original_turn` (migration `0025`), `check_back` turns with the original request quoted as reference, earlier reminders left without AI until an approved `/schedule upgrade`, the `/bots` ops and limits (1 to 4 distinct other bots, briefs up to 2048 bytes, 4 open handoffs per chat), one approval per handoff in manual mode with the approving device as actor, `bot_message`, `assignment`, and `report` turns in the targets' primary chats and the source chat, no handoffs or schedule changes from automatic turns, one shared launcher of at most 4 automatic turns per engine process, and the report's bounds. Open: acceptance, the limits, and an app view. Amends 0044 items 2, 5, 7, and 10; amended in part by 0304 (proposed): one more start after a restart, and delegation from a delegated job. |
| Notices between chats | proposed | Owner direction, 2026-12-29: a chat's AI can tell another chat a fact as agents do in Paseo, on its own, also from scheduled turns, and it looks light and never like the user's message. [0278](docs/adr/0278-notices-between-chats.md) drafts the rest, except that member bots may send from private groups, which never receive notices (owner decision, 2026-12-29): `/notify`, both chats having to qualify at sending and at delivery, the recall switch stopping notices too, no approval for the same bot and "Bot handoffs" for another, queued delivery with `wake` as the exception, the limits, and the `notice` and `notice_sent` events. The owner chose the look in the app the same day: one faint row that folds consecutive notices. Open: subscribing to a chat's completion, failure or waiting approval, whether the recall switch's name should mention notices, and the limits. Amends 0045, 0053 and 0263 in part. Amended by 0336. |
| Chat explorer and group chats | proposed | Directed by the owner on 2026-12-20 ([0047](docs/adr/0047-chat-explorer-and-group-chats.md)): several conversations per bot with bots opening their chats like folders, folders inside folders, group chats, and a left pane like VS Code's Explorer without the Activity Bar; from the offered scopes the owner chose several chats per bot, nested folders, search, pins, archiving, and moving plus group chats where a lead bot answers by default and an `@` mention names another bot, with private memory never shared into a group automatically, no top tabs, and real engine changes. The owner agreed to archiving instead of deleting, and later that day asked for a simpler folder design with no Move button, menu, or dialog, chats and folders dragged directly on desktop and mobile. Drafted, not owner-approved: migration `0026` with one primary "General" chat per bot, `GET`/`POST /api/chat/tree` and the `chat_tree` event, titles of 1 to 80 characters and "New chat" shown as the first message, 8 folder levels, fixed scopes, 4096 chats and 1024 folders, 2 to 64 fixed members, case-sensitive longest-name and `@#<id>` mentions, one answer per message, a fresh session per group turn with SOUL and at most 40 room messages (24 KiB) but no MEMORY, documents, skills, or tools other than group `/history`, no chat model choice in groups, the explorer layout, menus, keys, and drag rules, and stopping older engines before use. Open: bots answering each other beyond the one question of [0054](docs/adr/0054-one-visible-question-between-group-members.md), changing members, opting a group in to a bot's memory, deleting chats, and the transcript bounds. Amends 0016 item 2, 0023, 0027 items 2 and 3, 0029, 0031 items 10 and 11, 0035 items 2 and 4, 0038, 0039 items 1 and 2, 0040, and 0044. Group turn tools, approvals, and typed commands amended by the proposed [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md); the lead bringing in others and the SOUL excerpts it gets for that by the proposed [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md), which also keeps groups without a model choice, undoing 0063 there; the tree of bots and nested folders superseded by the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md). |
| Questions between group members | proposed | Asked for by the user on 2026-12-20 ([0054](docs/adr/0054-one-visible-question-between-group-members.md)) after a group chat's bot said it could not ask another member: a bot in a group can ask another member there itself. Drafted, not owner-approved: the answering bot asks by starting its finished reply with the member's `@Name` or `@#<id>` and a question (anything else, including its own name or a bare mention, is ordinary text); exactly one asked member's turn per user message, which asks nobody further; the same room, device, prompt, and group limits, with the question as the newest transcript entry; `ai_started` naming the user's `user` event under the asked member's `bot_id`, no new event, wire field, or migration. Open: asking back, several members, longer exchanges, and turning it off per group. Amends 0047 items 9 and 12 and 0037 item 4. |
| Group chat bots with direct chat tools | proposed | Directed by the owner on 2026-12-20 ([0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md)) after group chat bots had almost no features: a bot in a group has exactly the permissions it has in a direct chat, with no separate handling; the owner's earlier direction that private memory never enters a group automatically stands. Drafted, not owner-approved: one turn path with every `croffle` tool, the built-in guidance, memory skill, and active skill index; each acting bot's own approval policy, never blanket approval; typed commands after a leading mention for that member; an account and model choice for the addressed bot, removed again by the owner's direction in the proposed [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md); schedules delivered in the group as the bot that made them and `/bots` handoffs reporting back as the delegating bot, separate from the visible question of 0054; a fresh session with SOUL, members, and the room transcript but no MEMORY, USER, other documents, or direct chats as context, with explicit tool use still possible and visible; no migration. Open: whether a group may restrict a member below its direct chat policy. Amends 0047 items 10, 12, and 13, 0054 item 5, 0060 items 5 and 7, 0023, 0029, 0031, 0038, 0039, 0040, 0044, 0045, 0053 item 4, 0055 item 5, and 0062 item 8. |
| Several group members answering at once | proposed | Directed by the owner on 2026-12-20 ([0064](docs/adr/0064-several-group-members-answering-at-once.md)) after group chats felt too passive: `@all` and several leading mentions in one group message, with real concurrent replies chosen over sequential ones. The owner was unsure about messages without a mention. Drafted, not owner-approved: the lead stays the default and invites others with its own leading mentions when the request naturally calls for it, without announcing rules; `@all` exactly lowercase for every member, lead first, with a member named `all` reached by ID; mentions deduplicated in order; an unknown or ambiguous mention anywhere in the prefix refused with `invalid` before storing; one `user` event under the first addressed bot and one `ai_started` per member in one transaction; one live turn per bot as one batch under the single lease and queue, with migration `0031` `sessions.parallel_turns`; independent failures and time limits; Stop stopping the whole batch; one follow-up wave, from the reply to a single-member message only; a typed node command for several members refused; each member using its own saved model order, with any model choice refused, since the proposed [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md) also for a single addressed member; no new event or wire field. Open: opting a group out of `@all` or limiting how many answer at once. Amends 0037 items 2, 4, and 5, 0047 items 9 to 11, 0054 items 1 to 3, and 0063 items 3 and 4. Calling members without a mention added, and preferred in the guidance, by the proposed [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md). |
| Every permission in group chats | proposed | Owner direction, 2026-12-29: bots need every permission in group chats too, after one refused to rename itself there. [0290](docs/adr/0290-group-chats-with-every-permission.md) opens renaming, `/secrets`, the signed-in browser, `take_control`, `/friends`, `/history` `recall` and remembered answers to members of a private group. Guests, shared rooms and connected apps stay out. Members may send `/notify` notices to direct chats, but a group gets none (0278, proposed). Open: `/thread`. Guests and connected apps are let in by 0336. |
| Mention any of your bots in any private chat | proposed | Owner direction, 2026-12-29: other bots can be mentioned in a chat they are not part of, and in one-to-one chats too. [0288](docs/adr/0288-mention-any-of-your-bots-in-any-chat.md) drafts the rest: the guest that answers once without joining, the rules for names, an unknown `@` staying text in one-to-one chats, what a guest sees and may do, the catch-up of the chat's own bot, no learning, and the list in the app. Not tried with a real AI CLI. Open: acceptance, and whether a guest should be easy to add to a group for good. Amends 0047, 0063 and 0064 in part. What a guest may start is widened by 0336. Direct-chat guest calls superseded in part by 0377: one-to-one mentions are references only, while private-group user prose supports mentions anywhere. |
| The chat list by touch, and a menu for each place | proposed | Owner directions with confirmed drafts, 2027-01-01 ([0428](docs/adr/0428-chat-list-by-touch-and-a-menu-for-each-place.md)): a bot at work as a ring on the chat's picture, a long press for the menu of a chat or folder and moving on to drag it, copy buttons that say themselves that they copied, and right-click menus per place with none on an empty one. Implemented in the web app. Real phones, screen readers and the app windows are unverified. |
| New chat's composer and the phone's keyboard | proposed | Owner directions, 2027-01-01 ([0442](docs/adr/0442-new-chat-composer-and-the-phone-keyboard.md)): on a phone New chat's large composer sits right above the keyboard; the "Send" key of an iPhone adds a line; "Jump to latest" keeps the keyboard. Implemented in the web app. A real iPhone and an iPad with a keyboard are unverified. |
| Nodes on the Devices page and a page for each | proposed | Owner directions with confirmed drafts, 2027-01-01 ([0434](docs/adr/0434-nodes-on-the-devices-page-and-a-page-for-each.md)): nodes listed below the devices, adding as the last row of each list, one page per node with explained switches and a save bar, and a button that updates a node, in the list and on its page. Implemented in the web app; the engine now also tells of a release for nodes started by hand. A real update, real phones, the native apps and screen readers are unverified. |
| Settings pages, chat drawers and asking back | proposed | Owner directions with confirmed drafts, 2027-01-01 ([0430](docs/adr/0430-settings-pages-drawers-and-asking-back.md)): tall dialogs as pages in Settings and as drawers from a chat, a skill edited on its page, how often a bot asks back explained, with remembered answers to forget one by one, a sentence for every notification, and the keys of the message field under Shortcuts. Implemented in the web app. Real phones, the native apps and screen readers are unverified. |
| Mentions anywhere and multiline answers | proposed | Owner-directed 2026-12-31 ([0377](docs/adr/0377-mentions-anywhere-and-multiline-answers.md)): direct-chat mentions reference other bots while the chat's own bot and chosen model answer; picker/highlighting and eligible group/shared mentions work at any position, including after Korean text; text and free question-card answers accept several lines in growing fields. Owner-confirmed drafts 11 and 08: every in-app free-input question card, including Inbox, uses Enter/Shift+Enter for newlines and the send arrow to submit, without changing OS notification quick replies; New chat grows downward before the first send, keeping the title and first line in place, with 384px desktop / 352px mobile text-field ceilings, earlier text-only scrolling in short space and unchanged behavior after send. Drafted: exact punctuation boundaries, unchanged shared access/literal modes and explicit recipients, leading-only command and AI follow-up parsing, retained per-type limits and shared default validation. No migration. Open: acceptance of these drafted details, punctuation and whether limits fit. Amends 0047, 0064, 0116, 0202, 0209, 0288 and 0300 in part. |
| Flat Chats, optional folders, and a helper model | proposed | Directed by the owner on 2026-12-22 ([0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md)) because Chats was too complicated and folders inside chats hard to grasp: top-level folders instead of groups, none by default, a button that organizes with a light model such as Luna that also names chats and is changed in Settings under "Other", a list like the tabs of the Aside browser, and a new chat that starts with whom to write to. Owner-approved from the assistant's proposal: one flat list with avatars, pins, dragging, and `×` that archives (an archive icon instead, with the "Undo" notice floating above "Settings", per the owner's correction later that day); no automatic "General" rows; folders of one level across bots; Organize only on request, leaving unrelated and hand-sorted chats alone, with an undo; a draft created by its first message, several bots making a group chat without a form; background titles; and organizing preferably from titles only. Clarified by the owner the same day: groups do not exist outside a conversation, not even in the database; "To" lists single bots only, and choosing several always starts a new independent chat. Drafted, not owner-approved: migrations `0039`, `0040`, and `0048`, `chat_order`, `placed_by_hand`, the changed `folder`, `move`, `reorder`, and `order` shapes, `organize` and `undo_organize`, at most 150 chats and a one-hour undo, how "Confirm organize" is cancelled, grouping in the engine what the helper left out, also when the helper fails (with the shown excerpt of a "New chat"), `GET`/`POST /api/ai/helper` with `ai.helper` and what Automatic picks, titles for group chats, removal of the agent's `/chat`, one "Archived chats" page, and labels and keys. Supersedes in part 0047, 0055, 0057, 0061, and 0066 and amends 0026 and 0056. What Organize sends and which chats it offers is superseded in part by the proposed 0155. Open: turning background titles off, and what becomes of empty folders. |
| Organize with bounded chat context | proposed | Approved by the owner as a direction on 2026-12-24 ([0155](docs/adr/0155-organize-with-bounded-chat-context.md)): Organize may send the helper model the start of a chat's first message, bot names, and existing folder titles besides titles, and some of the chat's content, which the assistant read as the user's latest messages. Drafted, not owner-approved: that reading, up to 2 latest messages, 200 characters per excerpt, 64 KiB in all, and 8 KiB of folder titles; the messages left out (commands, connected apps' messages, text the secret guard refuses); "New chat" and used "General" chats offered too; one chat enough for an existing folder; a repeated chat keeping its first place; one log line of counts; and migration `0081`. Excerpts may hold personal content and go to another provider than the bot's. Compared only on made-up chats through a different client, not with a real AI CLI through the engine. Supersedes 0074 item 7 in part. Open: whether that reading is what the owner meant, and a setting that keeps Organize to titles. |
| Organize by chat and folder topics | proposed | Owner-approved direction, 2026-12-26 ([0176](docs/adr/0176-organize-by-chat-and-folder-topics.md)): save and reuse project or topic summaries per chat, consider chats already in folders, and allow useful broader categories. Drafted: extract up to six keywords locally per chat or folder, use only saved chat titles for folder topics, and share the 8 KiB folder budget between titles and keywords. Supersedes 0155 in part. |
| Organize folders first | proposed | Asked for by the user on 2026-12-27 ([0211](docs/adr/0211-organize-folders-first.md)): put folders before chats at every level on Organize. Drafted: one stable, undoable reorder below pins, moving folders up to eight levels deep and filing into top-level folders only. Supersedes only the one-level restriction of 0074. |
| Organize into existing subfolders | proposed | [0225](docs/adr/0225-organize-into-existing-subfolders.md) replaces only the top-level filing restriction in 0211. Use matching existing folders at any supported depth; create new folders only at the top level. |
| Compact Mode for the chat list | proposed | Approved as a feature by the user on 2026-12-22 ([0103](docs/adr/0103-compact-mode-for-the-chat-list.md)): a menu right of "Search chats" with one switch, on by default and leaving the list as it is; off, larger avatars, title and time, one line of the latest message, and an unread badge. Directed by the owner later that day: on mobile, in both views, a chat is archived only from its actions menu, also the open one. Drafted, not owner-approved: the `localStorage` entry `croffle.compact-chats`, commands shown only as labels, the optional `last_message` in `GET /api/chat/tree` for chats beyond the 100 replayed events, and a badge in both views that counts only what comes in while the page is open. Open: unread counts kept by the engine. Amends 0047 item 3, 0074 items 1 and 10, and the web storage rule of 0007 and 0018 item 4. Off by default at every width since 2026-12-29 (owner-approved, proposed [0300](docs/adr/0300-calm-floating-chat-layout.md)). |
| Tab changes the bot of a new chat | proposed | Owner direction, 2026-12-29: pressing Tab in New chat changes the bot. [0298](docs/adr/0298-tab-changes-the-bot-of-a-new-chat.md) drafts the rest: only in the message of a private draft to one bot, in the recipient list's order, with the draft kept and no new step for Back, and Escape giving Tab back to moving focus. Open: acceptance, and Tab with real input methods. |
| New chat with the bots of the open group | proposed | Asked for by the user on 2026-12-22 ([0101](docs/adr/0101-new-chat-keeps-the-bots-of-the-open-group.md)) after "New chat" in a group chat with two bots chose only one: both are to be chosen. Drafted, not owner-approved: the lead first and the others in the chat's order, the chat behind a phone's list counting as open, one bot as before when no chat is open or `/chats/new` is opened directly, and a draft with text, being sent, or already shown left alone. Only the choice of bots is taken over, not history, title, folder, or model; no saved groups and no engine or API change. Supersedes 0074 item 4 in part. |
| The lead answers and may bring in others | proposed | Proposed by the owner on 2026-12-22 ([0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md)) in place of the superseded 0075, found too heavy: the lead is called at once and answers, and depending on the situation it can bring in other members without writing a mention, a "shadow mention". Directed by the owner the same day: a group chat shows no account and model choice, effort control, or Fast mode button, every bot there always answers with its own saved default model, and the composer keeps its height. Drafted, not owner-approved: the engine refusing a group message with such a choice as `invalid`; the agent's `/room call <bot id>…` or `/room call all` without a brief, only in the turn that alone answers the user's message (the lead's or a lone mentioned bot's), refused elsewhere; the called bots starting as one batch after the caller's reply is stored, joined with any its leading mentions name, each once, and calling nobody; nobody started when the caller's turn fails, is stopped, or ends empty; bounded SOUL excerpts of the other members for the caller; guidance to call only when others really fit; the call logged as a tool event but shown only when it failed; and no event kind, wire field, or migration. Open: a small hint that a bot was brought in, and turning calls off or limiting them per group. Amends 0029, 0040, 0047 item 12, 0054 items 1 to 3 and 5, 0063 items 1, 4, and 6, 0064 items 7, 8, 10, and 11, 0065 item 6, 0067 item 6, 0074 item 4, and 0092 item 3. |
| Steering a running reply | proposed | Asked for by the user on 2026-12-20 ([0065](docs/adr/0065-steering-a-running-reply.md)): a message sent during a reply should steer the running reply instead of only waiting in a queue. Drafted, not owner-approved: steering only for a plain WebSocket chat message directly behind the running socket turn of the one bot it addresses (never `@all` or several members), from the same active device with the same account and model choice, without a node action or a pressed Stop, one offer at a time; the `user` event stored once at once; `ai_steered` with `<user cursor>:<offset>` in the same turn; refusals answered later as follow-ups; an unclear offer never replayed and reported to the sender as `unavailable`; and the app splitting the reply at that offset. Whether other devices or model choices should steer is open. |
| One "Chats" list with group roots | proposed | Directed by the owner on 2026-12-20 ([0066](docs/adr/0066-one-chats-list-with-group-chats-as-roots.md)): merge the separate bot and group chat parts into one "Chats" list where bots and group chats sit side by side, in an order set freely by drag and drop; suggested by the owner the same day: a group, like a bot, opening several chats with depth below it, like Slack's DM list. Drafted, not owner-approved: a group's own name (`group_title`) apart from its chats' titles, fixed members and lead for all its chats, "General" as the first chat and "New chat" for more, each chat its own session and room; a group's own folders, moves only within one bot or group; one root order kept in the engine, changed by a relative `reorder` under the tree's lock, roots it misses appended bots then groups; `group_id`, `group_title`, `order`, `group_chat`, group `folder`, and `rename` `group`; migration `0032` making every existing group chat its own group and splitting shared group folders; roots never archived; archived group items on "Group chats" in Settings; Alt+Up and Alt+Down to reorder. Open: changing a group's members, archiving whole roots, and sharing history between a group's chats. Superseded by the flat list of the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md), groups as records with a name included. |
| New chats named by the AI | proposed | Asked for by the user on 2026-12-20 ([0055](docs/adr/0055-new-chats-open-at-once-and-the-ai-names-them.md)): "New chat" creates and opens a chat directly, without naming it or a form, and the AI chooses a fitting title from what the chat opens with. Drafted, not owner-approved: `auto_title` (migration `0028`, default `false`, no backfill) only for new direct chats created as "New chat"; only the chat's first AI turn may set a title, once, through the agent-only `/chat {"op":"title","title"}` (`{"ok":true}`; `invalid` for bad fields or titles, "New chat" in any case included; `conflict` when not eligible; `forbidden` in groups before logging; `ai_tool` `/chat title`, `chat_tree`, and `result` without the title); any rename by hand ends it, even to "New chat"; the first-message fallback stays; guidance only in that turn, without an extra model call. Open: later title suggestions and turning naming off. Amends 0047 items 3, 5, and 7. In groups `conflict` instead of `forbidden` per the proposed [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md). Naming by the bot's first turn and `/chat` superseded by the helper model of the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md). |
| Archived chats in Settings | proposed | Asked for by the user on 2026-12-20 ([0057](docs/adr/0057-archived-chats-in-settings.md)): archived items move to Settings per bot, and an archived chat must be restored before its conversation can be seen. Drafted, not owner-approved: "Archived chats" in the General group as a branch like "Bot settings" with one entry per bot and a separate "Group chats" entry; only the outermost archived items; rows with title, "Chat" or "Folder", and location, and "Restore" only, in place through the existing `archive` change; no "Archive" section, and nothing archived or below an archived folder in the tree, "Pinned", or search; the pane falling back to another visible chat or "No chats to show"; a view rule only, with the engine, API, and CLI unchanged. Amends 0047 items 3 and 6, 0026 item 1, and 0056; where the items are listed moved inside Bot settings by the proposed [0061](docs/adr/0061-archived-chats-in-bot-settings.md), then to Settings → Other → Archived chats by the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md). That it must be restored before it opens is replaced by the proposed [0432](docs/adr/0432-archived-chats-open-read-only.md). Open: whether it is accepted, and whether work waiting in an archived chat, such as an approval, should be signalled. |
| Archived chats inside Bot settings | proposed | Asked for by the user on 2026-12-20 after a screenshot of General → Archived chats ([0061](docs/adr/0061-archived-chats-in-bot-settings.md)): archived chats also belong inside "Bot settings". Drafted, not owner-approved: no "Archived chats" in General; one "Bot settings" branch whose "Bots" list holds every bot once and then a "Group chats" entry, also with no bots; each bot's page showing "Model order", "Approvals", and an always-shown "Archived chats" for that bot only; "Group chats" showing only its archived group chats, without "Model order" or "Approvals"; search for "Archived chats" opening the open chat's bot (else the first; left out without bots) and "Archived group chats" opening "Group chats". Amends 0057 item 1, 0056 items 1, 3, and 4, and 0026 item 1; the rows, "Restore", and the explorer and view rules of 0057 stay. Superseded by the one "Archived chats" page of the proposed [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md). |
| Replies split at tool calls and compact tool steps | proposed | Directed by the owner on 2026-12-20 ([0048](docs/adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md)): tool steps read "Doing…" while running and "Done" after, start collapsed, and take much less room; text written after a tool appears as a new message; reply text is written out smoothly, following OpenMausBot as a methodology reference. Drafted, not owner-approved: the `ai_boundary` event, its UTF-16 offset that counts text the secret guard holds back and its emission rules, the guard releasing an ordinary held last word (never a credential-shaped or ambiguous end) before a tool call, splitting older logs at visible `ai_delta` text turned into boundary markers in the app's memory, the reveal of about 400 ms per piece including a successful reply's end, the English action labels, pending approvals staying open, and the grapheme reveal with its catch-up and reduced-motion rules; since the user's report of 2026-12-22, one waiting bubble with moving dots during and after tool calls and the avatar on a reply that starts with tool steps; after the owner's reported mid-reply failures were traced to `pnpm dev` restarts, `ai_failed` `interrupted` for turns an engine stop left open and the `SIGUSR1` drain of development reloads. Open: the reveal pace for very long replies and slow devices and localizing the labels. Production drain: [0419](docs/adr/0419-engine-updates.md). Amends 0021 items 8 and 9 and 0024 item 1. |
| Date dividers and event times | proposed | Asked for by the user on 2026-12-20 ([0052](docs/adr/0052-date-dividers-and-event-times.md)): a date divider when the day changes in a chat. Drafted, not owner-approved: the database append time as `created_at_ms` (migration `0027`; older events 0, unknown, never backfilled), `Event` field 8 and the same field in `POST /api/chat/history`, dating each entry by the event it is keyed by, the full date on the device's calendar, and no divider above the first loaded or an undated entry; amends [0024](docs/adr/0024-tonal-chat-app-design.md) item 5. Open: showing stored times of day, relative labels, and dates in `/history`. |
| Phone chat in the visible screen | proposed | Asked for by the user on 2026-12-20 ([0059](docs/adr/0059-phone-chat-in-the-visible-screen.md)): the app is still awkward on an iPhone, especially in Safari, and does not feel like a chat app. Drafted, not owner-approved: the app and dialog scrims sized to the Visual Viewport through one constructed style sheet with a `100dvh` fallback, no page scrolling, pinch-zoom kept, 16px messages and tighter spacing below `sm`, the 56px header below `sm` and on touch screens below `lg`, a log that shrinks before the composer, the "Send" Return key with Enter sending, composition-ending Enters ignored, Send and Stop keeping focus, and the phone group-chat composer row; amends [0041](docs/adr/0041-chat-markdown-and-formatting.md) item 1 below `sm`. Open: a new-line key on phones, and phone density for channel messages, date dividers, and reminder notes. |
| Shared USER profile | proposed | Directed by the owner on 2026-12-20 ([0060](docs/adr/0060-one-user-profile-shared-by-every-bot.md)): one USER profile per engine (now per local account under 0163), shared by its bots in direct chats, for durable facts the user states about themselves (name, how to be addressed, general communication preferences), with SOUL as the bot's own identity and voice changed only on the user's explicit wish, MEMORY for confirmed experiences and project facts and decisions, knowledge in documents, procedures in skills, and group chats with SOUL as their only document (their `/history` stays). Drafted, not owner-approved: initially no UI (superseded by 0166), migration `0029` with one content-only row without `bot_id` under a unique partial index, 8192 bytes, starting empty with no copy of older memories, `context` as `{"soul","user","memory"}`, read, history, and edit by ID through any bot, no links, sources, search, or embeddings, agent edits in direct chats without approval, never the idle review, the context block with all three keys, the six-number stamp, and the guidance. Open: whether agent changes to USER should need an approval, and how reliably models keep one-off and inferred preferences out. Item 7 (never in groups) superseded in part by [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md): USER is still never group context, but readable and editable there on request. |
| MCP servers assigned to bots | proposed | Asked for by the owner on 2026-12-20 ([0062](docs/adr/0062-mcp-servers-assigned-to-bots.md)): register MCP servers in Settings and assign each to chosen bots or to all bots. Drafted, not owner-approved: remote Streamable HTTP by URL only, without authentication or local (stdio) servers; the engine as the MCP client through the agent's `/mcp` (`list`, `tools`, `call`) instead of the CLIs' own MCP configuration; `bot_ids` `null` for all bots including later ones, an array for chosen bots, `[]` disabled; the `mcp` setting with migration `0030`, `GET`/`POST /api/mcp`, random never-reused IDs, fixed names and URLs (superseded by 0273), and the limits; public HTTPS only with resolved addresses checked and pinned, and `CROFFLE_MCP_ENDPOINTS` for exact private URLs; calls under the bot's "Commands and files" approval (since 0140 "MCP tools") with rechecks before each request; the Settings → Connections → MCP servers page. Open: per-tool allowlists, and MCP resources and prompts; authentication is drafted as OAuth sign-in in [0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md). |
| Editing MCP servers | proposed | Owner request, 2026-12-29: there is no way to edit an MCP server. [0273](docs/adr/0273-edit-mcp-servers.md) drafts `update` in `POST /api/mcp` for name, address or command, and caller, the sign-in forgotten unless only the name changes, a bot's edit that always asks, and "Edit" in a server's dialog. Not run against a real MCP server. Supersedes 0062 items 2, 5 and 10, 0099 item 1 and 0102 item 1 in part; amends 0104 and 0140 in part. Open: a revision check for two devices editing at once. |
| OAuth sign-in for MCP servers | proposed | Asked for by the owner on 2026-12-20 ([0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md)): authentication tokens for MCP servers, based on OAuth; the owner's rule of [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md) that no token reaches PostgreSQL stays. Drafted, not owner-approved: an optional sign-in per registration shared by its assigned bots; authorization code with PKCE `S256`, public clients only (typed client ID or dynamic registration), no pasted tokens or client secrets; RFC 9728, RFC 8414, and OpenID Connect discovery with issuer, resource, and RFC 9207 checks; the callback on the engine's `https` or loopback origin; AES-256-GCM files (their key now per [0078](docs/adr/0078-one-engine-secret-key.md)) on the `ai-profiles` volume, metadata in migration `0033`; refresh, `401` without retry, approvals bound to the sign-in; `GET`/`POST /api/mcp/oauth`; disconnect without revocation at the provider; the page. Open: key rotation, revocation at the provider, and acceptance. Sign-in from the app window added by 0134. |
| MCP sign-in from the app window | proposed | Owner direction, 2026-12-24 ([0134](docs/adr/0134-mcp-sign-in-from-the-app-window.md)): a better approval card than one with a bare ID, and a local server in the app that passes the sign-in on. Drafted, not owner-approved: the server's registered name and address in the card with the exact request on demand; approving and opening the provider's page in one tap; `mcp_sign_in` and `cancel_mcp_sign_in`; a one-shot listener on `127.0.0.1` with a changing port, sent as `X-Croffle-Mcp-Port`; the `POST` callback bound to the device and the flow's cookie and closed to browsers; the engine staying the OAuth client; older shells pointing to a browser. Open: whether the callback arrives on a real iPhone, also after an interruption, and what to use if not, own client IDs at providers that need a fixed port, a run on each platform, and acceptance. Amends 0068 items 3, 5, and 12, 0018 item 6, 0095, and 0104. |
| Natural replies and quiet memory steps | proposed | Directed by the owner on 2026-12-20 ([0067](docs/adr/0067-natural-replies-and-quiet-memory-steps.md)) after replies announced saves as using croffle's memory feature or profile and then confirmed them again: introductions and a new name or character for the bot answered naturally and remembered quietly, one short confirmation only after an explicit request to remember succeeded, remembered facts used without naming their source, quick actions unannounced and long work reported in the user's terms, failures said honestly, how it works explained when asked, and routine memory actions quiet in the chat. Drafted, not owner-approved: the guidance text and its examples, no filtering or rewriting of replies, `ai_tool` `/memory read`, `edit`, and `link` for the bot's own SOUL or MEMORY or the shared USER by ID (`/doc context` and every other `/doc` label unchanged), and the app hiding those steps and `/doc context` while running or after success while failures, stopped turns, approvals, and ordinary document steps still show. Not verified with real CLIs. Superseded in part by 0096 (proposed): memory steps show again. |
| Node names | proposed | Asked for by the owner on 2026-12-22 ([0072](docs/adr/0072-node-names.md)): the host name by default, changeable. Drafted, not owner-approved: sent only in the authenticated `auth` frame to an engine that announces it, migration `0034`, `POST /api/nodes/{id}/name`, and renaming in Settings → Nodes and Settings → Devices. Open: whether the agent should see names, and whether a node may withhold its host name. |
| Ready-to-run Mac bundle | proposed | Directed by the owner on 2026-12-22 ([0080](docs/adr/0080-ready-to-run-mac-bundle-with-cua-driver.md)): one folder with the compiled node and the intact, signed `CuaDriver.app`, nothing to install, macOS permissions held by Cua Driver, and Cua's AI cursor visible. Drafted, not owner-approved: one bundle per processor type, the checks and the app beside the node before `/Applications`, how the driver's service runs, the shared 20-second input session, the manual workflow, and the "Add node" steps. Open: a run on a real Mac, an Apple Developer ID and notarization for `croffle`, where bundles are published, and acting without moving the real pointer. |
| A browser for each bot | proposed | Approved by the owner as a direction on 2026-12-22 ([0079](docs/adr/0079-browser-for-bots-on-a-node.md)): a browser apart from the desktop, agent-browser, `/browser` in the `croffle` tool, persistent profiles per bot, take and return of control, and Docker Compose. Corrected by the owner that day: the default browser is not a node; a real node may still offer its own under the scope `browser`, with Chrome installed there. Drafted, not owner-approved: a service of its own reached over a Unix socket instead of the engine container, `/browser` for the default browser only and `/browser@<node>` for a node's, no fallback between them, action and message shapes, limits, the "Computer use" approval category, what is logged, the container's settings, and the labels. Open: an approval category of its own, blocking private addresses, clearing a profile in the app, stronger separation between bots, and the OLLO VM image. Amended in part by 0261 and 0272 (proposed). |
| One Screen for computer and browser | proposed | Asked for by the owner on 2026-12-22 ([0082](docs/adr/0082-one-screen-for-computer-and-browser.md)): Browser Use and Computer Use in one screen in the Computer Use design, with a switch below the picture, the screen the AI is working on by default, a later moment to hide a view that opened on its own, the header's "Screen" button as a pin toggle, a small view that can be resized and is nearly full width on a phone, the same view before and after "Preview", movable before it too, a large view without a border that zooms from the small one and back, a small view that rests at any place where it is let go, taking over only in the large view (asked for in the small one too, then dropped), choosing another bot or browser from the title of a live browser, "Stop preview" back to the view before "Preview" and "Close screen" on every `×`, choosing a computer's node while connected, a better large view on a phone, and something to see in an empty browser tab. Drafted, not owner-approved: the labels, the `:browser` suffix of `ai_screen`, a browser opening on its own, following the last action sent, what the pin does in each state, what an unavailable source shows, the margins and arrow keys of a moved view, what ends control, 30 seconds instead of 5, the resize handle, its keys and limits, a chosen width lasting only while the chat is open, what the view shows before it connects, where the large view's controls sit, its layout on a phone, and the start screen of an empty tab. Open: whether 30 seconds feels right, whether a chosen width should be remembered longer, and a setting that turns opening on its own off, perhaps for the browser alone. Supersedes 0079 item 9 and parts of its item 6 and of 0071 items 4 and 8, and amends 0071 items 4 to 9. |
| Names instead of internal IDs | proposed | Directed by the owner on 2026-12-22 ([0083](docs/adr/0083-names-instead-of-internal-ids.md)): the app need not show IDs, in every feature. Drafted, not owner-approved: which IDs still appear (those of other services that Settings asks for, custom model IDs, message text, commands, and approval requests), numbers for equal names, the words for something without a name, mentions by name, and stored titles of new channel chats without platform IDs (the app does not list these chats, per the proposed 0087); the API, wire format, agent tools, and operator commands unchanged. Open: node names in typed commands and in `croffle-engine devices`. Supersedes 0042 item 11, 0047 item 10, 0056 item 1, 0057 item 1, 0071 item 1, and 0072 items 1 and 3 in part. |
| Grouped tool steps | proposed | Suggested by the user on 2026-12-22 ([0073](docs/adr/0073-grouped-tool-steps.md)): three or more tool calls grouped automatically, and a click that lists them. Drafted, not owner-approved: only steps of one bot with nothing visible between them, approvals never grouped, a closed line that tells the number of calls and any running or failed one without a false success, the same steps inside, and an opened group staying open as it grows; display only. Amends 0048 item 5. Superseded in part by 0096 (proposed): a count for every run, listed from the start; closed at first again by 0108 (proposed). |
| Tool steps in plain words | proposed | Asked for by the user on 2026-12-22 ([0081](docs/adr/0081-tool-steps-in-plain-words.md)): more descriptive tool steps, without who ran them and without internal commands shown as commands that were run. Drafted, not owner-approved: the phrases for computer and browser actions, a plain line when there is nothing more to read, and which steps still open; display only. Open: whether a step should name its node when a bot has several. Supersedes 0048 item 5 in part and amends 0073 item 4. Superseded in part by 0088 (proposed) for the AI's shell commands. Amended by 0154 (proposed): a step with a picture can be opened. |
| Tool calls always counted and listed | proposed | Asked for by the user on 2026-12-22 ([0096](docs/adr/0096-tool-calls-always-counted-and-listed.md)): three or more tool calls no longer hidden, their number always shown, and changing and reading memory easy to see among them. Drafted, not owner-approved: the count also above one or two calls, a list open from the start that the user may close and that stays as left while it grows, `/memory link` and `/doc context` shown too, and fixed words that never tell what was read or saved; display only, with how bots speak, approvals, and the quiet `/room call` unchanged. Open: whether very long runs need a limit. Supersedes 0073 items 1, 2, and 5 and 0067 item 6 in part and amends 0048 items 3 and 5. The list open from the start superseded by 0108 (proposed). |
| Tool call lists closed until opened | proposed | Asked for by the user on 2026-12-22 ([0108](docs/adr/0108-tool-call-lists-closed-until-opened.md)): every list of tool calls closed by default, and one opened by hand closed again after leaving the chat and coming back. Drafted, not owner-approved: what counts as leaving, namely another or a new chat, the chat list on a narrow screen, Settings, and the app or tab in the background, but not losing only the focus; and the user's choice holding while the chat stays in view, continued from 0096. Display only. Supersedes 0096 item 2 and 0100 item 6 in part. That pictures of steps stay visible superseded by 0154 (proposed). |
| AI screenshots inside their tool call | proposed | Directed by the user on 2026-12-24 ([0154](docs/adr/0154-ai-screenshots-inside-their-tool-call.md)): a screenshot the AI takes no longer shows openly in the chat, but inside the tooling once that is opened, even if it takes opening twice. Drafted, not owner-approved: a closed line in the approval card for an approved call, and pictures hidden again when a list or step is closed. Display only; who receives the pictures, how long a page keeps them, images in chat, and approvals unchanged. Supersedes 0086 item 10 and 0108 item 4 in part and amends 0081 items 3 and 4. |
| Several tool calls at once | proposed | Owner direction, 2026-12-29: run read-only tools in parallel and allow several `croffle` calls of one reply at once (OpenMausBot is a methodology reference only). [0302](docs/adr/0302-parallel-tool-calls.md) drafts, not owner-approved: lanes per node, screen, browser, platform and tool, at most 8 calls at once and 3 per node, and `call_id` on outcomes (migration `0132`). Every gate stays per call. In the app each step shows its own result and time in any order, and several show as running at once; outcomes without `call_id`, from older logs, are matched by order as before. Extends 0021, 0116 and 0158. Open: the numbers and lanes, Discord and Slack replies, and use with real CLIs. |
| Background commands | proposed | Directed by the owner on 2026-12-29 ([0303](docs/adr/0303-background-commands.md)): a bot runs a command on a node while its turn goes on. Drafted, not owner-approved: the `/job` tool, 60 minutes per command (since 0353 up to 7 days), 4 at a time per bot and 8 per node, one automatic turn when a command ends unread, shown in the app as a one-line note, stopping when access is withdrawn, and the table `croffle.background_commands` (migration `0134`). Extends 0039 and 0045. Open: a list with Stop in the app, the limits, and channels. |
| Resumed and nested delegation | proposed | Directed by the owner on 2026-12-29 ([0304](docs/adr/0304-resumed-and-nested-delegation.md)): delegated work resumes after an engine restart, and a bot that received delegated work may delegate again. Drafted, not owner-approved: one more start with a note, which the app shows too, at most 4 levels and 24 jobs per tree, no bot the work came through, the `waiting` state, the inherited sponsor, cancelling whole subtrees, and nested reports without notes, push or inbox (migration `0133`). Amends 0045 items 5 to 7. Open: the limits, and whether the app shows the tree. |
| Stop replies that run away with tool calls | proposed | Directed by the user on 2026-12-24 ([0156](docs/adr/0156-stop-replies-that-run-away-with-tool-calls.md)), after one reply made 138 `/run` calls in 24 seconds: stop runaway replies whatever the cause. Drafted: refuse excess calls without a tool event, end with `ai_failed` `runaway`, count refusals toward 200 attempts per reply, and exclude denials from faults. Limits and display timing superseded in part by 0158. Limits superseded in part by 0397. Open: a way to continue a long reply that was ended. |
| Tool call bursts and chat rendering | proposed | The user wants both excessive calls and chat stutter fixed ([0158](docs/adr/0158-tool-call-bursts-and-chat-rendering.md)). Drafted, not owner-approved: 8 calls at once across tools, one more every 2 seconds; end on the third refusal, fourth consecutive fault or 201st attempt. Render rows only in open lists and group consecutive live tool updates about every 200 ms without delaying urgent events. Superseded in part by 0283 for native web operations. Limits superseded in part by 0397. Open: the timing and limits, especially for legitimate quick batches. |
| Native web operations outside the burst limit | proposed | Approved by the owner on 2026-12-29 ([0283](docs/adr/0283-native-web-operations-outside-the-burst-limit.md)): searches and reads by the AI CLI's own web tools are exempt from the burst limit and stay in the total of 200 calls per reply, since they have already run when the engine sees them and the first excess ended legitimate research. Drafted, not confirmed separately: their outcomes neither add to nor break a row of faults. A runaway of web operations alone stops only after 200. Limits superseded in part by 0397. |
| Tool calls wait instead of being refused | proposed | Owner decision, 2026-12-31 ([0397](docs/adr/0397-tool-calls-wait-instead-of-being-refused.md)): calls beyond the pace wait and then run, failures in a row only tell the model, and only endless loops are ended, after a chance to answer. Drafted: 20 calls at once and one more every second, a note at every 4th fault, 20 identical failures, 1000 calls, 5 chances. Supersedes 0156, 0158 and 0283 in part. Open: the numbers, repeated nonzero exits in watched replies, and use with real CLIs. |
| Show a screenshot the AI just took in the chat | proposed | Directed by the user on 2026-12-24 ([0157](docs/adr/0157-show-a-screenshot-the-ai-just-took-in-the-chat.md)), after a bot made 138 `/run` calls in 24 seconds, apparently to copy a screenshot off a node: a direct way to show one in the chat, and storing one they asked for is fine. Drafted, not owner-approved: `{"screenshot":n}` as an entry of `/images` with the number of 0148, only the newest picture of the same reply, no approval beyond taking it, the faults, and the guidance never to rebuild a picture or move large files in pieces. Every other screenshot stays live only. Whatever is visible on a shown one stays in the database and backups. Open: deleting chat images. Amends 0113 items 8 and 10, 0086 item 10, and a rejected alternative of 0148. |
| Tool steps with their target and time | proposed | Directed by the owner on 2026-12-22 as a direction ([0100](docs/adr/0100-safe-details-and-elapsed-time-of-tool-steps.md)), after so much about tool calls was missing from the chat: compact rows that name the actual operation and target, a click for details with the time taken, and only a summary without original inputs and outputs in the shared log. Drafted, not owner-approved: the closed set of fields and their checks, the form of the label, `MCP tool failed` and `ok` as fixed results, the time as the difference of two event times, and nothing filled in for older calls. Open: whether site or service names can be kept out of the log, and a time for calls that waited for an approval. Supersedes 0062 item 8, 0067 item 5, 0079 item 6, 0081 items 1 to 3, and 0096 item 4 in part. Item 6 on shell commands superseded in part by 0285. |
| Existing Composio connections | proposed | Directed by the owner on 2026-12-22 ([0091](docs/adr/0091-use-existing-composio-connections.md)): after a project key is entered, all of the project's existing connections show up by themselves, and the user picks one and gives it a label and bots without a new sign-in; a new connection is a separate action; several accounts are added one at a time; saved profiles get there as easily. Drafted, not owner-approved: the owner check with a "Composio User ID" asked for when needed, the reasons shown for connections that cannot be added, and no revoking, deleting, or reconnecting of such a connection by croffle. Amends 0070 items 6, 8, and 9. |
| Composio For You connections | proposed | Directed by the owner on 2026-12-22 ([0094](docs/adr/0094-composio-for-you-connections.md)): the connections missing from croffle are the personal ones made on Composio's site, not a developer project's, and are to be offered beside the project flow. Drafted, not owner-approved: a user API key (`uak_…`) as the way in, a profile kind of its own with no exchange between the two, the choice of the organization, replacing a key only for the same person and organization, and the stored form. No migration. Open: what a first run with a real account shows, and a narrower key or one without Composio's CLI. Amends 0070 item 9 and 0091 items 2 and 4. |
| Composio in the app window | proposed | Directed by the owner on 2026-12-22 ([0095](docs/adr/0095-composio-pages-from-the-app-window.md)): integrations work in the native shell, already installed ones included, instead of a message pointing to a web browser. Drafted, not owner-approved: the native command `open_composio` for Composio's two key pages and its sign-in links only, opening them in the system's browser on a click, and "Show link" to open an address by hand. Open: a run on each platform. MCP server sign-ins get commands of their own in 0134. Amends 0018 item 6 and 0070 items 6 and 9. |
| Default model in Settings and for a new bot | proposed | Asked for by the user on 2026-12-22 ([0092](docs/adr/0092-default-model-in-settings-and-for-a-new-bot.md)): remove the "Connect AI" screen, offer setting the default in Settings when there is no model, and choose the model when creating a bot. Drafted, not owner-approved: the button under the message field, its wording, and showing it only when not even a fallback answers; the optional "AI account" and "Model" in "New bot", with nothing chosen at first; and the optional `ai` in `POST /api/bots`, stored together with the bot. No new engine-wide setting. Open: whether "New bot" should offer effort, Fast mode, or fallbacks. The button to a bot's page is superseded by 0137. [0234](docs/adr/0234-refresh-models-and-choose-a-custom-id.md) adds a fresh model list and custom IDs in New bot. |
| Select a bot's default model in chat | proposed | Directed by the user on 2026-12-24 ([0137](docs/adr/0137-select-a-bots-default-model-in-chat.md)): a short "Select model" that opens the selection in the chat replaces the long "Set default model in Settings". Drafted, not owner-approved: the same at every width; the dialog with "AI account" and "Model", nothing chosen at first, and "Set default"; saving for all chats of the bot, also from a draft or for the one bot a group message addresses; and saved steps kept as fallbacks. No choice for a group and no API change. Supersedes 0092 items 1 and 2 in part and amends 0085 item 10. Its two fields and its way of saving are superseded by 0147. |
| One model list, and a guarded default | proposed | The user agreed on 2026-12-24 to improvements proposed for "Select model" ([0147](docs/adr/0147-one-model-list-and-a-guarded-default.md)): a time limit and a retry when saving gets no answer, the saved result shown at once, a change on another device noticed, and every account's models in one list. Drafted, not owner-approved: the list's groups and order; a second body of `POST /api/ai/settings` with the order the user saw, merged by the engine and refused with `conflict` when that order changed or something already answers the bot; 12 seconds; and no automatic retry. "Model order" in Settings, "New bot", and `GET /api/ai` are unchanged, without a migration. Supersedes 0137 items 2 and 6 in part and amends 0034 item 5. |
| Shell commands kept out of the shared log | proposed | Drafted after the owner said on 2026-12-22 that long commands are unreadable and asked whether secrets could be exposed ([0088](docs/adr/0088-shell-commands-kept-out-of-the-shared-log.md)); the owner has not approved the answer: a label and a fixed outcome instead of the command and output for the AI's `/run` without an approval, the command and output of older tool steps hidden as far as the app can match them, and old records neither rewritten nor deleted. Typed `/run`, approvals, file actions, and what the AI receives are unchanged. Open: whether the exact command should be readable on request, whether the AI's file actions follow, and whether old records can be deleted. Supersedes 0081 and 0046 in part. Items 2 and 5 superseded in part by 0285. |
| Purpose and programs of shell commands | proposed | Drafted after the owner complained on 2026-12-29 that every command reads "Ran a command", so that they cannot tell what it is or does ([0285](docs/adr/0285-purpose-and-programs-of-shell-commands.md)); the owner has not approved the answer: an optional comment line above the command in which the bot says what it is for, removed before classification, approval and dispatch, up to four program names from a fixed table in the engine, the checks and limits, and the wording. The raw command, its arguments, the node and the output stay out of the log. The purpose is the bot's claim, can be wrong or missing, and can hold private text the checks do not recognize. Earlier commands stay general. Not tried with a real AI model. Open: whether the exact command should be readable on request. Supersedes 0088 items 2 and 5 and 0100 item 6 in part. |
| Connected apps | proposed | Directed by the owner on 2026-12-22 ([0077](docs/adr/0077-external-ai-apps-connect-to-a-bot.md)): AI apps outside croffle talk to a bot, sign in through OAuth instead of a pairing token, and use exactly one address, `/mcp`, with the bot chosen while approving; addresses per bot were declined. Drafted, not owner-approved: the permissions and tools, consent on a paired device, items that wait for the user, limits, lifetimes, storage, and routes; its isolated `ask` is superseded by 0098, and its external profile and shared notes by 0119. Open: which permissions start on, whether a bot may see these messages in chat, badges, and several bots in one app. |
| Connected apps reading the bot's knowledge | proposed | Directed by the owner on 2026-12-22 ([0093](docs/adr/0093-connected-apps-read-the-bots-live-knowledge.md)): connected apps are for sharing information and knowledge, so the bot answers them from what it already knows instead of notes written again. Drafted, not owner-approved: `knowledge:read` carrying it and starting checked, MEMORY and current knowledge documents without SOUL, USER, tasks, skills, or anything archived, excerpts and limits, the check after an answer, turning it off for earlier connections (migration `0056`), and the labels. Open: keeping single documents out of reach. What `ask` gets is superseded by 0098, and published notes by 0119. |
| Connected apps chatting with the bot | proposed | Directed by the owner on 2026-12-22 ([0098](docs/adr/0098-connected-apps-chat-with-the-bot.md)): an app talking to its bot gets exactly what an ordinary conversation gives, not a separate review or an answer from memory alone. Drafted, not owner-approved: one visible direct chat per connection, the consent of its own that starts unchecked (`enable_chat`), turning `questions:ask` off for earlier connections (migration `0058`), the form of the answer, stopping when access ends, and the labels. Open: marking an app's messages in the chat, whether automatic learning may take them for the user's, several chats per app, and a limit per connection. |
| No profile or notes for connected apps in Settings | proposed | Asked for by the user on 2026-12-22 ([0112](docs/adr/0112-no-profile-or-notes-for-connected-apps-in-settings.md)): the part "Profile and published notes" goes from Settings. Drafted, not owner-approved: "Publish as note" and the address `/settings/bot-settings/<bot number>/profile` go with it. That the engine keeps both is superseded by 0119. Supersedes 0093 item 7 and 0077 item 5 in part. |
| No separate profile or notes for connected apps | proposed | Directed by the user on 2026-12-22 ([0119](docs/adr/0119-no-separate-profile-or-notes-for-connected-apps.md)): the external profile and published notes go from the engine too, an app sees the bot's real name only, and published notes become the bot's documents. Drafted, not owner-approved: `get_profile` staying open to every connection with `name` as its only field, `documents` as the only result of `search_knowledge`, the operations gone without replacement, dropping stored profiles, and migration `0068`. Supersedes 0077, 0093, 0098, and 0112 in part. |
| MCP servers called by a node | proposed | Asked for by the owner on 2026-12-22 ([0099](docs/adr/0099-mcp-servers-called-from-a-node.md)): choosing at registration whether the engine or a paired node calls an MCP server, so that stdio and local HTTP servers such as Figma's work. Drafted, not owner-approved: the separate scope `mcp` (offered by default since the next row; preselected at approval since the accepted [0143](docs/adr/0143-nodes-with-everything-on-by-default.md)); any loopback URL with that scope alone, other URLs and named stdio programs only from the operator's lists on the node; no fallback between engine and node; no OAuth through a node; `node_id`, the route for stdio names, the messages on the node link, limits, and labels. Open: whether loopback URLs should also need an entry on the node, and sign-ins or secrets kept by a node. Amends 0062 items 1, 2, 5, 6, and 7 and 0017 items 3 and 4. |
| Bots chosen for each node | proposed | Suggested by the user on 2026-12-22 ([0117](docs/adr/0117-choose-which-bots-may-use-a-node.md)): choosing, for each node, the bots that may use it. Every bot as the default for a new node is decided since by the accepted [0143](docs/adr/0143-nodes-with-everything-on-by-default.md). Drafted, not approved: one choice for all scopes of a node, `bot_ids` beside the scopes (migration `0067`), where it is checked and the fault codes, devices and the desktop view not limited by it, and the labels. Open: scopes that differ per bot, showing a bot's nodes on its own page, and a note in handoffs to a bot with more access. Amends 0017 items 3 and 4, 0039, 0071 item 1, 0079, 0099 items 4 and 6, and 0104 item 2. |
| Stdio servers entered in the app | proposed | Asked for by the owner on 2026-12-22 ([0102](docs/adr/0102-stdio-commands-entered-in-the-app.md)): entering a stdio MCP server directly in the app instead of an environment variable. Drafted, not owner-approved: `shell` as well as `mcp` for it, the forms and limits of a command, no secrets and no field for variables, a fixed `PATH`, approval in Manual for listing its tools too, the names set up on a node kept for nodes without `shell`, and `mcp` offered by default. Directed by the owner on 2026-12-22 after seeing the form: "Stdio" asks only for "Command" and "Arguments", with no choice of names set up on a node; those stay for saved entries and the API. Open: whether listing should ask each time, secrets kept by a node, and whether the VM image should offer `mcp`. Amends 0099 items 2, 3, 4, 6, and 7, 0062 items 1, 2, 5, and 9, 0053 item 1, 0017 item 4, 0022 item 4, and 0051 item 4. |
| Images in chat | proposed | Directed by the owner on 2026-12-22 ([0113](docs/adr/0113-images-in-chat-in-both-directions.md)): sending images to the AI and the AI showing images, several at once in both directions. Drafted, not owner-approved: PNG and JPEG only, 1 to 6 per message with 4 MiB each and 8 MiB together, storage in PostgreSQL for as long as the chat, only a count in events, the upload before sending with IDs for one device and 10 minutes, the agent's `/images` with public `https` addresses fetched by the engine under "Commands and files", and app chats only. Open: the limits for phone photos, removing metadata such as a location, deleting images, an approval category of its own, and what the real CLIs do. |
| Asking | proposed | Agreed by the user as a design on 2026-12-22 ([0116](docs/adr/0116-the-ai-asks-the-user-with-ask.md)): `/ask` with 17 input types and six presentations, a delegated answer apart from a skipped one, asking apart from approval and never for secrets, what happens to a waiting question, plain text in Discord and Slack, a badge and a notification, and three modes per bot with Balanced as the default. Amended at the user's request on 2026-12-26 ([0178](docs/adr/0178-question-cards-and-remembered-preferences.md)): cards instead of prose, clearer summaries and the bot choosing what to remember instead of the user ticking a box. Amended by owner direction on 2026-12-29 ([0271](docs/adr/0271-a-message-closes-a-waiting-question.md)): a chat message sent instead of an answer cancels the question. Drafted, not agreed one by one: routes, events, and field names, every limit including the 15 minutes, files only as text (text, CSV, and Excel `.xlsx` turned into CSV in the page), a typed place instead of the device's position, storage, and wording. Open: seeing remembered answers and deleting a single one, the mode in `/manage`, a separate notification switch, buttons in Discord and Slack, and what the real CLIs do. The hosted gateway has to accept `answer_needed`. Amends 0107, 0104, 0065, and 0037 in part. Every turn may ask since 0336. |
| Server choice in the iOS and macOS app | proposed | Approved by the owner as a direction on 2026-12-22 ([0114](docs/adr/0114-choose-the-server-in-the-iphone-and-mac-app.md)): entering the server's address in the app on first use, checking it before pairing, changing it under Settings → Server, credentials kept apart per server, correcting the address when the server cannot be reached, and HTTPS for ordinary domain names. Drafted, not owner-approved: the setup screen inside the app, its native commands and who may call them, what is checked, when the address is saved, the 12 seconds, what happens to notifications, and leaving the other platforms as they are. Windows covered by [0179](docs/adr/0179-windows-app.md). Open: Linux and Android, and a list of servers with a way to forget one. Amends 0018 item 6, 0026 item 1, and 0107. |
| Windows app | proposed | [0179](docs/adr/0179-windows-app.md) and [0212](docs/adr/0212-windows-desktop-and-screen.md): pairing and recovery in WebView2, System appearance, local notifications and taskbar count, optional startup, tray node controls, consent per screen stream, signing and install checks. Open: which Windows versions to certify and who will hold signing keys and publish builds. |
| Pairing with the server address | proposed | Directed by the owner on 2026-12-24 ([0152](docs/adr/0152-pair-with-the-server-address.md)): no token step after the server's address in the iPhone and Mac app, but one screen with one address field. Drafted, not agreed one by one: the full pairing link pairs and the address alone works only where the app is already paired, what is refused, handing the link to that server's page once, saving a new server only once the app is paired with it, the two fixed codes with which the page returns to the screen, and leaving browsers and the other platforms as they are. Pairing, its links, and consent before a key is replaced are unchanged. Amends 0114 items 3, 5, 6, and 8 to 10. |
| Opening the app without a loading screen | proposed | Requested on 2026-12-23 ([0124](docs/adr/0124-open-the-saved-server-directly.md)). Drafted: open the saved origin directly on iPhone and Mac unless overridden at run time, keep the 12-second limit, and show a thin progress strip while the web app starts (three dots on mobile under proposed [0207](docs/adr/0207-mobile-activity-dots.md)). Amends 0114 items 2 and 4 for saved launches only. |
| Desktop menu and linked node | proposed | Asked for by the user on 2026-12-24 ([0138](docs/adr/0138-desktop-menu-and-linked-node.md)). The same day the owner, shown a summary, gave the go-ahead for stages 1 and 2: the resident Mac and Windows app and a linked node, then with files only and no bot preselected. Those defaults, the separate window, and stage 3 are superseded by the accepted [0143](docs/adr/0143-nodes-with-everything-on-by-default.md), and the choice of a folder by the proposed [0146](docs/adr/0146-desktop-node-uses-the-home-folder-and-the-web-ui.md). Drafted, not ruled on one by one: states and wording, the node's key in the OS credential store (on a Mac in a private file since the proposed [0150](docs/adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md)), the routes and migration `0077`, when the home folder is refused, what file actions leave out in it, the operating system's confirmation, and what a failed setup does. Open: who signs and publishes the builds, whether Browser should come with what it needs, and runs on a real Mac and Windows computer. |
| Home folder and web dialog for the desktop node | proposed | Directed by the owner on 2026-12-24 ([0146](docs/adr/0146-desktop-node-uses-the-home-folder-and-the-web-ui.md)): no setting for a working folder, and a screen that matches the existing design system. The owner asked whether the web app could show it. Drafted, not agreed one by one: that dialog in the web app, its commands to the app, the original OS confirmation (replaced for manual actions by the local window in [0165](docs/adr/0165-people-and-node-controls.md); see 0149 for automatic starts), the one review for a node set up with another folder, what happens when the home folder cannot be used, and the "All" list for its bots. Supersedes 0143 items 2 and 3, 0138 items 2 and 5, and a point of 0145 in part; amends 0018 item 6. |
| Desktop node starts again with the app | proposed | Directed by the user on 2026-12-24 ([0149](docs/adr/0149-desktop-node-starts-again-with-the-app.md)): once turned on, the node starts by itself when the app is opened; once turned off, it stays off until turned on again. Drafted, not agreed one by one: what counts as on and off, no question at an automatic start, one attempt per start of the app, nodes set up before this staying off, the choice kept with the node's key, and an error when "Stop node" cannot be remembered. Start at login for the app is a separate Windows opt-in under 0212. Supersedes 0138 items 1 and 7, 0143 item 1, and 0146 item 3 in part. |
| Screen set up with the node on a Mac | proposed | Directed by the user on 2026-12-24 ([0153](docs/adr/0153-set-up-the-screen-with-the-node-on-a-mac.md)): a fix for bots that can list windows but not take a picture of the screen, and guidance through screen capture and Computer Use when the node is first set up. Drafted, not agreed one by one: one section in the existing dialog, separate states for croffle and Cua Driver, checks that ask for nothing, a confirmation before macOS is asked or the driver opened, Cua's own page for getting or updating the driver, the node starting regardless, what a failed picture tells the bot, and limits in pixels. Whether the desktop app should bring Cua Driver along is answered by 0280 (proposed). Amends 0051 item 9, 0146 items 2 and 3, and points of 0058 and 0149. |
| Cua Driver inside the desktop app | proposed | Owner direction, 2026-12-29 ([0280](docs/adr/0280-cua-driver-inside-the-desktop-app.md)): ship Cua Driver in the desktop app as OpenMausBot does, using croffle's own macOS permissions, with the command line node unchanged and the unmodified program on Windows. Drafted, not approved individually: the pinned 0.78.0 files, their places, the order in which a driver is chosen, the signature check on a Mac, the states `included` and `damaged`, and what a bot is told. Open: a picture, a click, and the cursor with real permissions in the real app, any run on Windows, whether the archives' other files are missed, and moving to a newer driver. Amends 0153, 0080, 0069, and 0138 item 6 in part, for the desktop app only. |
| Mac app without the Keychain, and saved view settings | proposed | Directed by the owner on 2026-12-24 ([0150](docs/adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md)): no Keychain access at all in the Mac app, not even to move or delete old entries; private files (`0700`, `0600`) instead, with the risk from other programs of the same account explained; pairing and node set up again by hand; and UI settings that are no longer reset when the app is closed. Drafted, not agreed one by one: paths and checks, the App Group file for the preview key, which three settings are kept, per server, in the Mac and Windows apps, and the two commands. Open: the same settings on iPhone and Linux. Supersedes 0007, 0018 item 4, 0114 item 8, 0121 item 2, 0130 item 5, and 0138 item 5 in part, on macOS only; amends 0033, 0043, and 0103. |
| Finding service tools before the browser | proposed | Reported by the user on 2026-12-22 and approved as a fix ([0111](docs/adr/0111-find-service-tools-by-query-before-the-browser.md)): a bot asked for GitHub pull requests should use its service's tools first and not read page after page of them. Drafted, not approved one by one: service names in every normal turn, the exceptions for browser and screen, `query` with at most 5 matches, reading limits, a cache for one turn, an approval per page for a server entered as a command, and Composio's tool catalog with a few general words. Open: whether the limits fit real servers, whether the data notice should name the search words, and a cache for servers a node calls. Amends 0062 item 8, 0070 items 8 and 9, and 0100 item 1. |
| The AI using every feature | proposed | Directed by the owner on 2026-12-22 ([0104](docs/adr/0104-the-ai-manages-croffle-itself.md)): the AI has to be able to use every feature of croffle directly, such as registering MCP servers and setting up Slack and Discord. Drafted, not owner-approved: reading that as a rule for later features too (a new user feature is complete only when the AI can use it, or its record says which step stays with a person), the single `/manage` with fixed operations, an approval on a paired device for every request, reads and Auto included (exceptions in 0140, 0235, 0274 and 0331), credentials typed only in the approval card, what stays with a person, the event log holding only the operation's name, and `local` for the app on the approving device. Open: harmless reads or easily undone changes without asking, approving several steps together, more than one tap for serious ones, and showing an answer before the AI gets it. Supersedes 0074 items 6 and 7, 0099 item 6, and 0102 item 8 in part. Amended by 0336: changes run at once on Auto. |
| Permission to manage croffle | proposed | Directed by the owner on 2026-12-22 ([0118](docs/adr/0118-permission-to-manage-croffle-per-bot.md)): using `/manage` becomes a permission setting, since it should not be open to anyone. Drafted, not owner-approved: one switch per bot, "Manage croffle", originally off by default (changed by 0252); an approval for each request (exceptions in 0140, 0235, 0274 and 0331); only for the user's own messages in the app (and people in Discord or Slack, per 0279), never for connected apps, other bots, or schedules; any active paired device may change it and the AI never; waiting requests ended for good when it is turned off; `bot.<id>.permissions` and `GET`/`POST /api/ai/permissions`. Open: off by default for existing bots, permissions for single areas, and which devices may change it. Amends 0104 items 1, 3, 4, and 10, 0098 item 1, and 0053 item 7. Every turn may use `/manage` since 0336; the switch stays. |
| Chat on a phone and activity in the log | proposed | Owner direction, 2026-12-31 ([0398](docs/adr/0398-chat-on-a-phone-and-quiet-activity.md)): the phone chat header becomes floating parts with a pill in the middle, a long press lifts the message with its menu beside it, consecutive activity is joined by one vertical line without rules, the buttons under a message are smaller, and the Inbox tab no longer slides on a phone. Real devices are unverified |
| One "All" checkbox for bot access | proposed | Directed by the user on 2026-12-24 ([0145](docs/adr/0145-one-all-checkbox-for-bot-access.md)): no confirmation when all bots get access, and checkboxes with one "All" instead of the buttons "Selected bots" and "All bots". Drafted, not agreed one by one: the same list for connected accounts and nodes, what clearing "All" or one bot does, every bot checked not being "All", and the way around the limit of 128 bots. Supersedes 0062 item 10, 0070 item 3, and 0117 item 6 in part. |
| Details of integration providers | open | [0070](docs/adr/0070-optional-integration-providers.md) is accepted; its drafted details and open questions are not settled: an approval category of their own for integration calls, Manual by default for writes; an account chosen for a schedule; and what the check with real accounts shows. Importing accounts that already exist in a Composio project is drafted in [0091](docs/adr/0091-use-existing-composio-connections.md) (proposed). |
| AI delta retention | open | Every coalesced `ai_delta` event stays in the append-only log; retention or compaction is not decided ([0003](docs/adr/0003-transport-and-wire-format.md), [0021](docs/adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)). |

## Out of scope

- **Backups.** Backing up engine data and VMs is the OLLO platform's concern,
  not croffle's.
- **Hosting mutually untrusted tenants.** Local accounts share a trusted
  installation. A friend request does not grant a local
  account. No global account directory or search across installations.
- **Relay tunnels.** The engine is reached directly through its exposed port.

## Glossary

- **engine**: The single service running the installation, its local
  accounts and their workspaces. It serves the web UI.
- **local account**: One person's identity on this engine. Its ID is
  stable; its local `@username`, display name, avatar and status can
  change. This contact profile is neither a credential, an AI login nor
  the private USER document.
- **workspace**: A local account's bots, chats, event log, documents,
  settings, credentials, devices and nodes. Object numbers are local to
  that workspace. Transferring ownership does not move it.
- **owner**, **admin**, **member**: Roles for managing local accounts.
  The single installation owner can transfer the role. A **bot owner**
  is the person whose workspace contains the bot, whatever their role.
- **federation**: Direct exchange between enabled engines. A friend's
  address is their username and home domain, not a sign-in or credential.
- **friend**: Another user after an accepted request. Friendship
  alone shares no bot. Each person chooses which bots to share with
  each friend.
- **node**: A computer (physical machine or VM) that the engine controls. It
  provides screen, browser, shell, and file capabilities and connects
  outbound to the engine. A standalone node is set up with `croffle pair`,
  normally runs as a background service (else with `croffle run`)
  and acts as the OS user that runs it. Its **node name**
  is the one the user gave it, else its host name; the app calls it
  "Unnamed node" when it has neither, and only its number selects it.
- **bot access** (of a node): Which bots may use a node: every bot, later
  ones included (the default), chosen bots, or none. It is stored with the
  grant and holds for all of the node's scopes. It limits bots, not
  devices, and is no sandbox
  ([0117](docs/adr/0117-choose-which-bots-may-use-a-node.md), proposed).
- **linked node**: The one node that a device's own Mac or Windows app runs on
  the same computer, recorded by the engine as that device's. It has its own
  key and grant and is removed when the device is revoked; the link gives no
  rights. A node paired by hand is never one
  ([0138](docs/adr/0138-desktop-menu-and-linked-node.md), proposed).
- **scope**: A capability granted to one node: `shell`, `files`,
  `screen`, `browser`, or `mcp`. A node can use only scopes that are both granted
  in the engine and offered in its own configuration (its **effective**
  scopes). A **pending** node has no granted scopes yet.
- **default browser**: The Compose service `browser`, where each bot has a
  browser of its own without a node or device; the engine reaches it over a
  private Unix socket. It is not a **node**: nothing is paired or granted.
  A node with the `browser` scope, which needs agent-browser and Chrome or
  Chromium installed, is a separate choice, never a stand-in
  ([0079](docs/adr/0079-browser-for-bots-on-a-node.md), proposed).
- **browser control**: Who acts in a bot's browser: the bot, or the one
  viewer that took control. The engine enforces it, unlike **takeover** of
  a desktop, which does not stop the bot
  ([0079](docs/adr/0079-browser-for-bots-on-a-node.md), proposed).
- **node root**: The home folder of the OS user running the node. Files
  works only on permitted paths under it. Shell and stdio MCP commands
  start there but can reach anything that user can.
- **bot**: An agent configured in the engine, with its own chats,
  memory, routines, and its own ordered AI steps (accounts and models).
- **shared room**: A direct or group chat for two to 16 people
  (eight with an older server in it).
  Friends can include up to eight bots total, even from one owner.
  Bringing your bots gives people access here, not in other chats.
  Any current member can add people or bots with access to past posts.
  Only legacy invitation rooms have a fixed roster and one bot per
  person. Choosing who answers never makes a post private. Not a private
  bot group or a channel.
- **private Ask**: A conversation as yourself, one-to-one with a
  friend's bot or with several of that friend's shared bots together.
  Not a room with the friend or a private session with your own bots.
- **private request**: A follow-up for a shared bot's owner, available on
  their devices only after the requester confirms an offer. It grants no
  access to a private Ask chat.
- **private bot chat**: One conversation, stored as one session with its own
  history and reply queue (not the planned node **session** below). A
  **direct chat** belongs to one bot, which may have any number; its
  **primary chat**, "General" at first, is the one `GET /api/bots`
  lists. A **group chat** is one chat with 2 to 64 fixed **members**, one
  of them the **lead**. In these private chats, members are bots, and
  chats with the same members are independent
  ([0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md),
  proposed). Leading `@Name`, `@#<id>`, or `@all` **mentions** name the
  members, or **guests** (next entry), who answer; without one, the lead or
  the direct chat's bot answers. Several answer at
  once as one **batch**
  ([0047](docs/adr/0047-chat-explorer-and-group-chats.md),
  [0064](docs/adr/0064-several-group-members-answering-at-once.md),
  proposed); the bot that alone answers a message may bring in other
  members once, with a **room call** or the same kind of mentions at the
  start of its reply
  ([0054](docs/adr/0054-one-visible-question-between-group-members.md),
  [0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md),
  proposed).
- **guest**: A bot that the user's message names in a private bot chat it is
  not part of. It answers that message there and doesn't join. Not a member,
  and not the guest engine or a guest key of a shared room
  ([0288](docs/adr/0288-mention-any-of-your-bots-in-any-chat.md), proposed).
- **room call**: The agent's `/room call`, with which the bot that alone
  answers a group message brings in other members without a mention (a
  "shadow mention"). They answer after its reply, to the user's message;
  the call carries no text, and the chat shows it only when it failed
  ([0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md),
  proposed).
- **chat folder**: An optional folder in "Chats" that holds subfolders
  and private chats or shared rooms without changing their context.
  **Archiving** a private chat or folder takes it and its contents out of the
  list until restored. Settings → Archived chats opens them read only
  ([0432](docs/adr/0432-archived-chats-open-read-only.md), proposed). A schedule that runs in a
  hidden chat brings that chat back
  ([0295](docs/adr/0295-schedules-bring-archived-chats-back.md), proposed).
  Nothing is deleted and
  shared rooms in that branch stay open. **Organize** puts folders first
  at every level below pins and files related loose bot chats into
  existing folders at any level or new top-level folders
  ([0225](docs/adr/0225-organize-into-existing-subfolders.md), proposed)
  on request using titles, folder paths, bots, short excerpts of the user's
  messages and topic keywords for chats and folders
  ([0057](docs/adr/0057-archived-chats-in-settings.md),
  [0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md),
  [0155](docs/adr/0155-organize-with-bounded-chat-context.md),
  [0176](docs/adr/0176-organize-by-chat-and-folder-topics.md), proposed).
- **helper model**: The one account and model of the engine that names
  new chats, picks their folder and runs Organize. It belongs to no bot, has no tools, and
  never answers in a chat (not the channel **helper** program `croffle`)
  ([0074](docs/adr/0074-flat-chats-folders-and-a-helper-model.md),
  proposed).
- **context compaction**: Shortening what the model carries forward in
  one chat on one AI account. It does not shorten the stored chat, save
  facts in MEMORY or change Compact Mode in the chat list.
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
  Only direct chats have one, also for effort and Fast mode; a bot in a
  group chat always answers with its own saved steps
  ([0085](docs/adr/0085-lead-answers-and-may-bring-in-others.md),
  proposed).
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
- **default model**: What answers a bot unless a chat picks something
  else: the bot's own **model order**, set in Settings → Bots or,
  its first step, when the bot is created or with "Select model" in a chat
  while nothing answers the bot. Not a setting for the whole engine. It
  replaced the "Connect AI" card of M7
  ([0092](docs/adr/0092-default-model-in-settings-and-for-a-new-bot.md),
  [0137](docs/adr/0137-select-a-bots-default-model-in-chat.md), both
  proposed).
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
  `check_back`, `bot_message`, `assignment`, `report`, `job_done`, or `notice`). The app
  shows a turn that called tools or took in steering as several
  messages with its tool steps or the steering message between them;
  it is still one turn.
- **runaway**: How a turn ends that went on calling tools after it was told
  several times to answer, because the identical call had failed 20 times in
  a row or the turn had made 1000 calls
  ([0397](docs/adr/0397-tool-calls-wait-instead-of-being-refused.md),
  proposed), or because one command kept failing with nobody watching
  ([0313](docs/adr/0313-repeated-command-failures-in-unattended-turns.md),
  proposed). The CLI's own web searches and reads count only toward the 1000.
- **AI boundary**: An `ai_boundary` event of a turn, written just
  before a tool call runs; its text is the decimal UTF-16 offset in the
  complete reply where the text after the call begins. It counts only
  where a tool event follows it before the next boundary or the ending
  ([0048](docs/adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md),
  proposed).
- **tool step**: One AI tool call shown in chat as a single line naming
  the action in progress or done and, where the log has it, its target or,
  for a shell command, its purpose or programs; it opens only when there is
  more to read, such as the time it took
  ([0048](docs/adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md),
  [0081](docs/adr/0081-tool-steps-in-plain-words.md),
  [0100](docs/adr/0100-safe-details-and-elapsed-time-of-tool-steps.md), and
  [0285](docs/adr/0285-purpose-and-programs-of-shell-commands.md),
  proposed).
- **purpose** (of a shell command): One sentence in which the bot says what
  a `/run` is for, written as a comment line above the command. The engine
  removes it before the command is classified or sent and logs it with the
  step. A claim of the bot, not proof
  ([0285](docs/adr/0285-purpose-and-programs-of-shell-commands.md),
  proposed).
- **tool step group**: One or more tool steps of one bot in a row, shown
  in chat below a line with their number, in a list that is closed until
  the user opens it and again on return to the chat. A view only; nothing
  in the log marks it
  ([0073](docs/adr/0073-grouped-tool-steps.md),
  [0096](docs/adr/0096-tool-calls-always-counted-and-listed.md), and
  [0108](docs/adr/0108-tool-call-lists-closed-until-opened.md),
  proposed).
- **memory step**: An agent `/doc` `read`, `edit`, or `link` of its
  bot's own SOUL or MEMORY or the shared USER, logged as `ai_tool`
  `/memory <op>` with the kind of memory; like `/doc context`, the chat
  shows and counts it as a tool step, without what was read or saved. Not
  a separate tool
  ([0067](docs/adr/0067-natural-replies-and-quiet-memory-steps.md),
  [0096](docs/adr/0096-tool-calls-always-counted-and-listed.md), and
  [0100](docs/adr/0100-safe-details-and-elapsed-time-of-tool-steps.md),
  proposed).
- **automatic turn**: A turn no user message started: a scheduled
  prompt, a check-back, a bot message, an assignment, a report, a wake
  notice, or the end of a **background command**. It has the tools, permissions
  and approvals of the user's own turns
  ([0336](docs/adr/0336-every-turn-has-the-same-abilities.md), proposed). What it
  starts itself is bounded by its **chain**.
- **chain**: The automatic turns that follow from one **root**, a turn of a
  person or a run of a repeating schedule. Its depth counts the steps between
  them: at depth 4 a turn starts nothing more, and all automatic turns of one
  root start at most 24 schedules, handoff jobs, waking **notices** and background
  commands (0336, proposed).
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
  only for browsers, one persistent profile per bot on each node and in the
  **default browser**
  ([0079](docs/adr/0079-browser-for-bots-on-a-node.md), proposed); every
  bot still shares the same nodes, grants, and desktop screens.
- **pairing**: Joining a device or node to one account with a pairing link
  (engine URL plus a random token, single-use by default), after which a per-device key
  is issued.
- **device**: A client (app or browser) paired with a local account. Any
  active device can list and revoke that account's devices in the app.
  Revoking deletes the device; the list holds active devices and
  nodes only, with when each was paired and last connected, its last
  address, and a coarse **client label** such as "Chrome on macOS"
  ([0042](docs/adr/0042-device-list-details.md), proposed). Active
  means its key is accepted, not that it is online. A device keeps its
  key across restarts until it is revoked or disconnected. All active
  devices of one account share the same bots and private conversations.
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
  fallback mode, set to manual, except for actions that always ask.
- **Vault**: A workspace's saved values or explicit references to external
  fields, with rules for which bots may use them and where.
- **readable field**: A Vault field of kind Email, Text or URL. A bot with
  automatic use of the item can read it, unless it looks like a credential
  (proposed 0292). Every other kind stays out of the bot's sight.
- **secure form**: A `/secrets` request to fill fields in a page or send a
  separate POST without returning the values to the bot. Independent of
  saving in Vault.
- **desktop typing**: The engine typing one saved Vault field on a node's
  screen when a bot asks for it by name. Allowed per item. Not a secure
  form: no website is checked and the screen isn't hidden.
- **trusted site**: A paired user's standing consent for one bot to use
  one login revision on one exact origin that differs from the
  login's website. Not a bot grant or a change to the login.
- **asking**: A bot putting questions to the user on a card in the chat with
  `/ask` and receiving the answer inline or in a continuation
  ([0431](docs/adr/0431-questions-without-a-deadline.md), proposed). Not an
  **approval**: an answer is information and allows nothing. Not the
  permission `questions:ask` of connected apps, which lets an app write to a
  bot.
- **asking mode**: How often a bot asks: `autonomous`, `balanced` (the
  default), or `collaborative`; "Rarely", "Normally" and "Often" in the app
  (0430, proposed). It guides the model and is separate from the
  **approval settings** (0116, proposed).
- **remembered answer**: A card answer the asking bot saves as a preference
  for its later direct chats. Separate from the summary in chat,
  **MEMORY** and **automatic learning** (0178, proposed).
- **approval settings**: A bot's own `auto` or `manual` choice for each
  of ten categories (commands and files, MCP tools, MCP setup, Croffle settings,
  Computer use, channel messages, SOUL changes, skills, schedules, bot handoffs),
  set in Settings → Bots
  ([0053](docs/adr/0053-approval-settings-per-bot.md),
  [0140](docs/adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  and [0336](docs/adr/0336-every-turn-has-the-same-abilities.md), proposed).
- **management request**: One `/manage` request with which the AI uses a
  feature of the app itself, such as adding an MCP server. The bot needs the
  **manage permission** for it. A lookup runs at once (0331, proposed), and so
  does a change with "Croffle settings" on Auto (0336, proposed). Otherwise it
  waits for an approval on an active paired
  device, runs once with that device's rights, and has secrets typed
  only in its approval card
  ([0104](docs/adr/0104-the-ai-manages-croffle-itself.md), proposed). Every turn
  can ask for one, whoever started it.
- **manage permission**: A bot's own switch "Manage croffle", on by
  default, that decides whether it may make a **management request** at all.
  It is not an approval and not one of the **approval settings**. Only a
  paired device changes it, in Settings → Bots → the bot →
  "Access"
  ([0118](docs/adr/0118-permission-to-manage-croffle-per-bot.md), proposed).
- **approval mode**: How a bot handles a new action gated by one of its
  **approval settings**: `auto` proceeds without asking; `manual` waits
  for approval. Without saved settings, all ten default to Auto
  ([0252](docs/adr/0252-bot-access-defaults.md), proposed).
- **action**: A `/run`, `/write`, `/read`, or `/computer` chat command meant
  for a node, as opposed to chat for the AI.
- **event log**: The append-only record of everything that happens in the
  engine. Clients read it as a stream from a cursor and can resume where they
  stopped. Since migration `0027`, `created_at_ms` records when the
  engine appended the event, except for imported messages, which
  carry the source time. Zero means unknown. Chat uses these times for
  **date dividers**
  ([0052](docs/adr/0052-date-dividers-and-event-times.md), proposed).
- **Computer Use**: The ability of an LLM agent to operate a computer through
  screen, mouse, keyboard, browser, shell, and file actions. Nodes expose it
  to the engine as an MCP server; in M3 screen input goes through Cua
  Driver, and since the proposed
  [0058](docs/adr/0058-ai-screen-observation-through-cua-driver.md) the
  agent also sees the screen through it (**screen observation**).
- **MCP server**: A Model Context Protocol endpoint registered
  under Settings → Integrations → MCP servers and **assigned** to chosen
  bots, to all bots (including later ones), or to none; the agent of an
  assigned bot reaches it only through its `/mcp` action. The engine calls
  it over Streamable HTTP
  ([0062](docs/adr/0062-mcp-servers-assigned-to-bots.md), proposed), or one
  chosen **node** does, over HTTP or stdio
  ([0099](docs/adr/0099-mcp-servers-called-from-a-node.md), proposed); a
  stdio server is a command entered in the app
  ([0102](docs/adr/0102-stdio-commands-entered-in-the-app.md), proposed) or,
  in saved entries and the API, a name set up on the node. Its name, address
  or command, and caller can be edited
  ([0273](docs/adr/0273-edit-mcp-servers.md), proposed).
  Not the node's own MCP server of **Computer Use**.
- **MCP sign-in**: An optional OAuth sign-in of one **MCP server**,
  started from Settings or by approving a bot's **management request**, in
  a browser or the **native shell**, and shared by every bot the server is
  assigned to; its tokens live only encrypted on the `ai-profiles` volume under
  the **engine secret key**, never in PostgreSQL. **Disconnect** forgets
  it on the engine and makes the server anonymous again
  ([0068](docs/adr/0068-oauth-sign-in-for-mcp-servers.md), proposed), and so
  does changing the server's address or caller (0273, proposed).
- **connected app**: An AI app outside croffle that signed in through
  OAuth at the engine's own MCP address, `/mcp`, and may talk to the one
  bot the user picked while approving it. It is no **device** and no
  **MCP server**: itself it reads only the bot's name, if
  permitted the bot's current MEMORY and knowledge **documents**,
  and what was exchanged over its own connection. If
  allowed to chat, it talks to the bot in one direct chat of its own, as
  the user does, and can have it use everything it has
  ([0077](docs/adr/0077-external-ai-apps-connect-to-a-bot.md),
  [0093](docs/adr/0093-connected-apps-read-the-bots-live-knowledge.md),
  [0098](docs/adr/0098-connected-apps-chat-with-the-bot.md),
  [0119](docs/adr/0119-no-separate-profile-or-notes-for-connected-apps.md),
  proposed).
- **integration provider**: An optional outside service, for now only
  Composio, that gives bots access to apps. It can have several
  **provider profiles** (each with its API key: a Composio project, or one
  person's **Composio For You**; the app lists them as "Providers"), and
  each profile several **connected accounts** ("App accounts" in the
  app), also of the same app; each
  account is its own `/mcp` target, assigned to bots separately
  ([0070](docs/adr/0070-optional-integration-providers.md)). Not an
  **MCP server** registered by URL.
- **Composio For You**: Composio's place for the connections a person made
  for their own use, kept in their organization's one consumer project and
  opened with that person's **user API key** (`uak_…`). Not a **developer
  project**, which holds the connections of an application's users and is
  opened with a **project API key** (`ak_…`)
  ([0094](docs/adr/0094-composio-for-you-connections.md), proposed).
- **channel**: An external chat service (Slack, Discord, Telegram) through
  which bots receive events and reply. In M5 each enabled platform has one
  **linked room** (a Slack or Discord channel, or a Telegram chat), set
  by the operator; it is the only place messages are read from and sent
  to.
- **channel connection**: One Discord or Slack bot, or one incoming or
  outgoing webhook, set up under Settings → Connections → Channels. It
  has one **owner bot** ("Answering bot" in the app), which alone receives
  and answers its events and can be changed, except for an outgoing
  webhook; other bots use it only through a **grant** (send, react, read,
  history)
  ([0076](docs/adr/0076-channel-connections-owned-by-one-bot.md),
  [0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md),
  and [0115](docs/adr/0115-read-older-discord-and-slack-messages.md),
  proposed). Separate from the **linked rooms** of M5.
- **sender ID** (channels): The Discord or Slack user ID of whoever wrote a
  message, given to the AI as context and named in notes about that person.
  It says which platform account wrote, not who that is; the AI judges that.
  It replaces the former linked account
  ([0144](docs/adr/0144-discord-learning-without-account-linking.md),
  proposed).
- **Discord turn**: A person's message in Discord together with the answer of
  the bot that was posted, noted in `croffle.discord_turns` so that
  **automatic learning** can read it (0144, proposed).
- **ambient message** (channels): A message in an allowed channel that
  starts no answer, such as an alert of another bot, kept for a set time
  as untrusted context for later answers there (0097, proposed).
- **platform history** (channels): The messages Discord or Slack itself still
  has of a channel, thread, or direct conversation, also from before the
  **channel connection**. The AI reads it on demand and only where allowed,
  unlike the messages croffle received and kept (0115, proposed). This uses
  the distinct `history` permission; managed `recent` searches and pages only
  messages still stored by croffle, without a grant for the current
  answering bot alone (0128, proposed).
- **follow-up** (channels): A message that a channel connection answers
  without a new mention or keyword because its bot is already taking part
  in that thread or channel, for a set time.
- **channel event**: A message received from a linked room, stored in the
  receiving bot's primary chat as an event of kind `channel`. It is untrusted
  external text: never a command or an approval, and never forwarded to
  the AI on its own; since M6 the agent can pull recent ones as untrusted
  data. The messages, answers, and results of a **channel connection** are
  stored as events of the same kind. None of them is sent to the app
  ([0087](docs/adr/0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md),
  proposed).
- **channel-only chat**: A chat the engine made for a conversation of a
  **channel connection**, in which the user never wrote. It is kept for
  context but not listed in the app (0087, proposed).
- **channel tools**: actions the AI agent calls during a turn through its
  `croffle` tool, not user commands. Managed `/discord` and `/slack`
  `recent` read stored messages for the connection's current answering
  bot only, without a grant; platform history uses `history`. Only the
  actions for environment-linked rooms (`/say`, `/react`, `/recent`)
  are also available through `croffle channel`
  (M6; proposed [0128](docs/adr/0128-answering-bot-reads-stored-channel-messages.md)).
- **sponsoring device**: The active paired device named by
  `CROFFLE_CHANNEL_DEVICE` that channel events are attributed to; channels
  stop accepting and sending while it is not active.
- **routine**: A scheduled or triggered task that a bot runs without a direct
  user message. Today a repeating scheduled prompt or waking reminder.
- **schedule**: An approved future delivery in one chat (approved by a
  device in manual mode, by the turn's device at once in auto mode),
  created by the agent with `/schedule` or, for prompts, by a paired device in
  Settings → Schedules
  ([0330](docs/adr/0330-a-page-to-manage-schedules.md), proposed): a
  **reminder** wakes the bot
  for a **check-back** turn in that chat on its note (one from before
  [0045](docs/adr/0045-check-back-reminders-and-work-between-bots.md)
  posts its text without AI until upgraded); a **scheduled prompt**
  runs a turn of the bot on its text, without a user message, in that chat
  or in a new one for each run
  ([0329](docs/adr/0329-schedules-in-a-new-chat.md), proposed). It acts
  with the approving device, which an edit changes to the device that saves
  it, and ends with that device's revocation
  ([0044](docs/adr/0044-scheduled-reminders-and-prompts.md), proposed). While
  **paused** it keeps its row and is never due. A **run** is one start of it,
  due or asked for with Run now.
- **cron expression**: Five fields (minute, hour, day of month, month, day
  of week) that say when a schedule with `repeat` `cron` runs, in the
  schedule's time zone. It sets times only and never runs a command
  ([0120](docs/adr/0120-cron-expressions-for-schedules.md), proposed).
- **handoff**: A one-way message (`send`) or a delegation (`delegate`,
  1 to 4 jobs) from one bot's chat to other bots with `/bots`; each job
  is a turn in the target's primary chat on a brief, and a delegation
  ends in one **report** turn in the source chat. Its approving device
  is the actor of those turns, and revoking it drops what has not
  started
  ([0045](docs/adr/0045-check-back-reminders-and-work-between-bots.md),
  proposed). A delegated job may delegate parts of itself, so handoffs can
  form a tree of at most 4 levels; the job is **waiting** until those have
  ended ([0304](docs/adr/0304-resumed-and-nested-delegation.md), proposed).
- **background command**: A shell command a bot starts on a node with
  `/job`. It goes on after the turn, for up to 24 hours or the 1 to 168 hours the bot
  asks for ([0353](docs/adr/0353-background-commands-for-days.md), proposed), and ends with
  the croffle program on that node. Not a **handoff** job
  ([0303](docs/adr/0303-background-commands.md), proposed).
- **notice**: A fact that the AI of a private direct or group chat told another
  private direct chat with `/notify`, shown in both. A group never gets one.
  The other chat's AI reads it once, as untrusted data and not as a request. A **wake notice** also starts a turn there. Not a
  **handoff** and not a message from the user
  ([0278](docs/adr/0278-notices-between-chats.md), proposed).
- **document**: One note of one bot (USER, of no bot, is the one
  exception), stored as a row in the database:
  a Markdown body with front matter in separate fields (title, summary,
  tags, aliases, status, metadata), outbound **links** to other
  documents of the same bot by ID, versions, and **sources** (the events
  it came from). Decisions, knowledge, and journals are all documents
  ([0031](docs/adr/0031-bot-documents-memory-and-search.md), proposed).
- **bot profile**: A private view of one bot's identity, memories, skills
  and document changes. Its **memory map** shows links between stored
  documents, not associations inferred by a model
  ([0166](docs/adr/0166-bot-profile-and-memory-browser.md), proposed).
- **SOUL**: The document that states a bot's identity and voice; loaded
  into every new AI session, changed only when the user explicitly
  changes who the bot is, by a device or by the agent (with approval in
  manual mode).
- **USER**: The one document per workspace, of no bot, that holds durable
  facts the user stated about themselves (name, how to be addressed,
  general communication preferences) as third-person facts; content
  only, given to every bot in direct chats, and to a bot's answers in
  Discord and Slack unless turned off or narrowed to chosen people,
  also to bots answering in shared rooms, never to private bot groups
  as context (their agent may still read or edit it on request) or to
  automatic learning
  ([0060](docs/adr/0060-one-user-profile-shared-by-every-bot.md),
  [0063](docs/adr/0063-group-chat-bots-with-direct-chat-tools.md),
  [0089](docs/adr/0089-change-the-answering-bot-and-opt-in-memory-in-channels.md),
  [0097](docs/adr/0097-open-defaults-and-live-context-in-channels.md),
  proposed).
- **MEMORY**: The document that holds a bot's confirmed work, facts, and
  decisions, and what people in Discord told it about themselves, in short
  lines and points to other documents for detail;
  loaded into every new AI session and kept short by the agent, Capture,
  Dream and Consolidation.
- **Capture**: A separate, one-shot run of a bot's own AI, without tools,
  that proposes facts from recent direct chats and **Discord turns**; the
  engine checks them and
  files them in MEMORY or topic documents. Called **idle review** before
  the proposed
  [0090](docs/adr/0090-capture-consolidation-and-skill-learning.md).
- **topic document**: A document that the engine made for one subject, with
  `metadata` `{"kind":"topic","learned":true}` (0090, proposed).
- **Consolidation**: The engine's own tidying of MEMORY and topic
  documents, without a model: archiving replaced and expired notes,
  dropping repeats, and making room (0090, proposed).
- **Skill Learning**: A separate run of a bot's own AI that writes a
  **skill** from finished work in a chat, or improves its own draft (0090,
  proposed). A new one may become active by itself (0109 and 0275,
  proposed).
- **Dream**: A bot's nightly review of separate conversations for
  repeated patterns, outdated notes and ideas, independent of Capture.
  A new **episode** starts in another chat, on a new date in the bot's
  Dream time zone or after at least six quiet hours for that speaker
  ([0164](docs/adr/0164-dream-evidence-and-ideas.md), proposed).
- **automatic learning**: Capture, Consolidation, Dream and Skill Learning
  together; on by default and set per bot
  ([0109](docs/adr/0109-automatic-learning-on-by-default-and-set-per-bot.md),
  proposed).
- **chat notes**: One short text kept for a single direct chat with
  `/thread`, never loaded elsewhere; not a document, and not **MEMORY**
  (0090, proposed).
- **memory skill**: The fixed, read-only instructions bundled in the
  engine that every chat turn gives the AI outside the user's message,
  explaining how to use `/doc` as its memory and, since 0039, the other
  agent tools, since 0135 only in short, with the details in **built-in
  guides**; not a document
  ([0038](docs/adr/0038-built-in-memory-skill.md), proposed).
- **built-in guide**: A fixed, read-only text of the engine on one feature,
  such as `browser` or `manage`, or one kind of work, such as
  `croffle-help`, which the agent reads by name with
  `/skill` when it needs it. It grants nothing and is neither a document nor
  a **skill** of a bot
  ([0135](docs/adr/0135-built-in-guides-read-when-needed.md), proposed).
- **task**: A document of a bot with `metadata.kind` `task`, a state
  (`pending`, `in_progress`, `done`), and a priority, kept by the agent
  with `/task`; a list entry, not a reminder
  ([0039](docs/adr/0039-agent-history-task-skill-and-node-tools.md),
  proposed).
- **skill**: A document of a bot with `metadata.kind` `skill` holding a
  procedure, drafted by the agent with `/skill` or written by **Skill
  Learning**; only an enabled version
  (approved by the user in manual mode, unless Skill Learning or a bot import
  enabled it; 0275, proposed) is **active**, and only active
  skills are listed to the model. A **shared skill** is one that every bot of
  the account uses (0359, proposed). Not to be confused with the built-in
  memory skill
  ([0039](docs/adr/0039-agent-history-task-skill-and-node-tools.md),
  proposed).
- **engine secret key**: The one key, known only to the engine, from
  which it derives the keys that encrypt MCP sign-ins, integration API
  keys, the secrets of channel connections, gateway send tokens and preview
  keys, and Web Push subscriptions. Separate derivations give the Web
  Push signing key and guest credentials for shared rooms. It is
  `CROFFLE_SECRET_KEY` or, without that, a key the engine generated and
  keeps in `engine.key` outside the AI home
  ([0078](docs/adr/0078-one-engine-secret-key.md), proposed). Not the
  **proxy key**, a device key, or a provider's API key.
- **proxy key**: The random `CROFFLE_PROXY_KEY` shared by Caddy and the
  engine. Caddy sends it with each request to prove that the forwarded
  client address came from Caddy.
- **OLLO**: The commercial cloud brand that sells VMs running the OLLO VM
  image (engine and node preinstalled). Not involved in notifications.
- **notification gateway**: A separate hosted service that forwards generic
  alerts and, when a key is available, encrypted previews through Apple push
  for iPhone and Mac or through FCM for Android. It has no accounts, sees
  no chat content and must match in the
  engine and app build ([0107](docs/adr/0107-phone-notifications-without-an-account.md)
  and [0130](docs/adr/0130-notification-previews-and-opening-the-chat.md),
  proposed). It is not part of this repository.
- **notification binding**: A random, non-secret value identifying a pairing
  for notification clicks. It grants no access.
- **preview key**: A random secret shared by the paired engine and the
  Android app or Apple app and its extension, not the gateway. Protects the preview and chat
  destination. Not the device key or the **send token**.
- **Web Push**: Browser alerts sent by the engine to the browser's push
  service, encrypted for its subscription and signed by the engine with
  VAPID, without the **notification gateway**
  ([0127](docs/adr/0127-notifications-on-mac-iphone-and-web.md), proposed).
- **send token**: What the engine needs to send gateway alerts to
  one device. The **notification gateway** issues it after the app's proof;
  it contains the device's push token, encrypted so only the gateway can
  read it. Its counterpart, the **revoke token**, ends the
  registration and never leaves the device except to the gateway
  ([0121](docs/adr/0121-send-tokens-that-carry-the-phones-address.md),
  proposed).
- **native shell**: The Tauri v2 app in `native/` that opens the
  engine-served web UI of one engine origin at a time and keeps the
  device key in the operating system's credential store, on macOS in a private
  file ([0150](docs/adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md),
  proposed). On iOS, macOS, and Windows
  the user chooses that origin, called the **server** in the app; elsewhere
  it is configured.
- **setup screen**: The page inside the iOS, macOS, and Windows **native shell** where
  the user enters the server's address or pastes a pairing link. It
  is part of the app, not of the
  engine's web UI, so it works while no engine can be reached
  ([0114](docs/adr/0114-choose-the-server-in-the-iphone-and-mac-app.md) and
  [0152](docs/adr/0152-pair-with-the-server-address.md), proposed).
- **floating screen**: The view over the open chat of its
  **source**: a computer (one node's desktop) or a browser (one bot's, the
  **default browser** or one on a node), chosen with the switch below the
  picture. The user opens it
  from "Screen", which also pins it, **on standby**: not connected until
  "Preview" is pressed. Or it opens on its own, live, when a bot in
  that chat uses the screen or its browser, which the engine marks with
  an `ai_screen` event
  ([0071](docs/adr/0071-nodes-in-settings-and-a-floating-screen.md) and
  [0082](docs/adr/0082-one-screen-for-computer-and-browser.md),
  proposed). Its live picture always starts view-only.
- **step screenshot**: The image that the AI itself got from a look at a
  computer or a browser, shown in the open chat only inside the opened tool
  step that asked for it, or under a closed line in its approval card. That
  page keeps it in memory only, and it is independent of the
  **floating screen**
  ([0086](docs/adr/0086-continue-work-in-the-same-window-and-tab.md) item
  10 and [0154](docs/adr/0154-ai-screenshots-inside-their-tool-call.md),
  proposed). The engine does not store it, but holds the newest one until
  the reply ends, for an upload to Discord or Slack
  ([0148](docs/adr/0148-upload-a-screenshot-the-ai-just-took.md), proposed) or
  to show it in the chat, which makes a stored **chat image** of it.
- **chat image**: A PNG or JPEG imported with a message, attached by the
  user or shown by a bot, a screenshot it just took included
  ([0157](docs/adr/0157-show-a-screenshot-the-ai-just-took-in-the-chat.md),
  proposed). It is stored with that message, unlike a **step
  screenshot**; the event log holds only how many there are
  ([0113](docs/adr/0113-images-in-chat-in-both-directions.md), proposed).
- **chat file**: A text, code, CSV, `.xlsx` or PDF file the user attached to a
  message, stored with it. Its name is in no event or log
  ([0318](docs/adr/0318-files-in-chat.md), proposed).
- **takeover**: The interactive mode of the live, expanded **floating
  screen** of a computer (a browser has **browser control** instead),
  in which the user's mouse and keyboard reach the node's screen; the
  default preview is view-only. Preview and takeover are states of the app's viewer, not
  a separate permission: the node accepts input from the one authorized
  viewer. On macOS the node posts takeover input itself as `CGEvent`s
  ([0051](docs/adr/0051-built-in-screen-on-macos-nodes.md), proposed).
- **telemetry preference**: The per-account choice whether the app may
  send usage and crash reports, stored as the `telemetry` setting. It
  starts enabled and unanswered; nothing is sent until a device answers.
