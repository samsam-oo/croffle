# AI engines: Codex and Claude Code

**App transport amendment, 2026-12-31:** the coordinated engine/web/native
1.0.3 switch uses the [named AI RPC methods](rpc.md), not the paired HTTP
routes named in older API examples below. Those endpoint/body references
are historical interfaces; their HTTP Bearer/header instructions no longer
apply. There is no 1.0.2 REST or `/ws` fallback. The provider CLI protocols,
profile storage and login permissions are unchanged; this amendment is not
verification of real sign-in or a completed coordinated deployment.

How the engine talks to the Codex CLI and Claude Code, how an operator
signs accounts in and upgrades an existing stack, and how to check a real
CLI by hand. The decisions behind this are in
[ADR 0021](adr/0021-m6-cli-ai-engines-multi-login-and-streaming.md)
and, for signing in from chat,
[ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md), and, for the guided
sign-in and models read from the CLIs,
[ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md) and
[ADR 0234](adr/0234-refresh-models-and-choose-a-custom-id.md) (all
proposed); the
security boundaries and risks are in
[docs/security.md](security.md#m6-ai-clis-and-accounts).

Here “account” means a **provider login**, not a [local croffle
account](../README.md#local-accounts). Each local user signs in separately.
Their bots, models, settings, credentials and fallback choices are private
to that workspace. The original workspace keeps the AI home below; others
use `user-<USER_ID>/` inside it. The OS identity and volume are shared:
[trust the operator and CLI programs](security.md#local-accounts).

**Status.** Every automated test runs against fake CLI programs that
speak the same protocols. Since M7, the
[sign-in start check](#real-sign-in-start-check-script) can start and
cancel the real pinned logins without signing in. It is manual; an
earlier version passed once on 2026-12-20 against the M7 engine
image of that date (both CLIs' prompts, retries, cleanup, and
leak scans; see the script section). No real Codex
or Claude Code sign-in has been completed, and no real chat, rate limit,
or quota error has been run as part of this work, so everything after
the sign-in prompt is unverified until the
[manual check](#manual-real-cli-check) below has been done.

## How it works

- **Through the CLI only.** croffle never reads, imports, or copies a
  credential. Each account signs in with the CLI's own login command, run
  by the engine, and the CLI keeps its login in its own config directory:
  `CODEX_HOME` for Codex, `CLAUDE_CONFIG_DIR` for Claude Code.
- **One directory per account.** Every account gets a profile directory
  with a random 32-character hexadecimal name (never derived from what you
  type), mode `0700`, under `CROFFLE_AI_HOME`. In Docker that is
  `/var/lib/croffle/ai` on its own named volume. Any number of accounts
  per provider can exist side by side; each login, status check, and run
  uses only its own directory. The CLI starts in a cleared environment
  that holds only `PATH`, `HOME` and `TMPDIR` inside the profile, the
  config directory variable, `BROWSER=true` (it never opens a browser),
  `NO_COLOR=1`, and for Claude Code `DISABLE_AUTOUPDATER=1` and
  `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` (a
  [Fast mode](#models-effort-and-fast-mode) run instead turns off
  telemetry, error reporting, feedback, and feature flags one by one, so
  the CLI can ask its vendor whether Fast mode is available). A Claude Code
  run that gets a prompt also has `CLAUDE_CODE_AUTO_COMPACT_WINDOW`
  ([when it compacts](#when-a-turn-is-compacted)). Its
  working directory is
  an empty, read-only `work` directory outside every profile. A chat run
  (never a login or status check) also gets the
  [channel helper](#channel-tools) variables.
- **Login metadata in PostgreSQL.** The database holds the provider, your
  account name, the directory name, the sign-in status, the time of the
  last check, and an account label (an email or user name) only when the
  CLI reports one in a form the engine can parse safely. No token, OAuth
  value, `auth.json` content, or API key is ever stored in the database,
  an event, or a log.
- **Per-bot choice in the database.** Accounts are rows of
  `croffle.ai_accounts`; provider session IDs per chat and account are in
  `croffle.ai_sessions`, scoped to the workspace, chat and account.
  The session/cache audit for
  [0413](adr/0413-strict-recall-and-explicit-context-provenance.md) found
  no concrete routing defect; runtime behavior is unchanged and independent
  same-bot chats have isolation regression coverage. Existing sessions are
  not purged, so they can retain excerpts sent before stricter recall.
  Each bot's ordered list of account and model
  **steps** (never empty; a bot without an account holds the single
  unbound Auto step, see [Order](#how-it-works)) is the setting
  `bot.<id>.ai` in `croffle.settings`, changed at runtime in the app and
  announced as a `settings_changed` event
  ([ADR 0034](adr/0034-ordered-account-and-model-steps.md), proposed). A
  bot without its own setting uses one automatic step of the default
  provider (`ai.default`): every account of that provider, oldest
  first, with its CLI's default model ("Auto"); while `ai.default` is
  `null` it shows the unbound Auto step instead.
  On upgrade, migration `0018_ai_steps.sql` turns each saved M6 choice
  into steps in the same order without widening it: accounts of the old
  provider keep the old model, the others get "Auto" (what they ran
  with), an empty account list becomes that single automatic step, and
  "not connected" stays empty; migration `0019_ai_auto.sql` then turns
  every stored empty list into the unbound Auto step
  ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md),
  proposed). The API is `GET /api/ai` and
  `POST /api/ai/settings` with `{bot_id, steps:[{provider, account_id,
  model, effort?, fast?}]}` (`effort` and `fast` left out for Auto and
  off; steps saved before them have none and are not migrated); the
  older `{provider, model, accounts}` is refused
  ([security.md](security.md#implementation-boundaries), AI settings).
  With `{bot_id, expected_steps, default_model:{account_id, model}}` the
  same route puts a first step before the saved ones of a bot nothing can
  answer, unless its order is no longer `expected_steps`
  ([ADR 0147](adr/0147-one-model-list-and-a-guarded-default.md), proposed).
  `POST /api/bots` can set a new bot's first step with
  `"ai":{"account_id","model"}`
  ([ADR 0092](adr/0092-default-model-in-settings-and-for-a-new-bot.md),
  proposed).
  `CROFFLE_AI` (`codex`, `claude`, or unset or
  empty for none) only sets `ai.default` when none is stored; after that
  it is ignored. Since the proposed
  [ADR 0030](adr/0030-remove-echo-provider.md) there is no Echo
  provider; `CROFFLE_AI=echo` or any other value stops the engine at
  startup.
- **Streaming.** Replies arrive as events in the shared event log while
  they are written, so every paired device sees them live and a
  reconnecting device catches up from its cursor. The provider's session
  ID is stored per chat and account and normally resumed on the next
  turn. [Compaction and recovery](#context-in-long-chats) can replace
  that session without replacing the chat.
- **No reply.** A bot that has nothing to say ends its turn with `NO_REPLY`
  as its whole final message. The engine takes it out before anything is
  stored or posted and ends the turn with an empty `assistant` event. An
  empty message would not do: Claude Code asks the model again for visible
  text ([ADR 0395](adr/0395-turns-that-end-without-a-reply.md), proposed).
- **Tools.** The CLIs get no shell, file, or other built-in tool on the
  engine. Their only tool is croffle's own, which carries one node command
  (`/run`, `/read`, `/write`, `/computer`) through the same risk
  classifier and approval rules as a command typed in chat, or one
  [channel action](#channel-tools). Risky calls wait for an approval
  only when the bot's approval for that category ("Commands and
  files", "Computer use", or "Channel messages" in Settings → Bots)
  is Manual, read at each call; in the default `auto` they
  run like allowed ones ([security.md](security.md#approval-mode)).
- **Browser.** Through the same tool the agent sends
  `/browser <JSON object>` to use the turn's bot's own browser in the
  default browser service, which is not a node, or
  `/browser@<node> <JSON object>` for its browser on a node with the
  `browser` scope ([ADR 0079](adr/0079-browser-for-bots-on-a-node.md) and
  [ADR 0261](adr/0261-browser-answers-that-show-the-page.md), both
  proposed, list the actions) that the bot may use
  ([ADR 0117](adr/0117-choose-which-bots-may-use-a-node.md), proposed).
  If the one it names is not available, the
  answer is `unavailable`; the other is never used instead. `open` goes
  back to a tab already at
  exactly that address without loading it again; `new_tab` always opens
  another ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md),
  proposed). Every action follows the bot's "Computer
  use" approval. On Auto the answer to an action that worked is the page's
  elements after it or what changed on the page, which the engine reads
  with a second call; on Manual, or if that call fails, only where the
  browser is now. `snapshot` and `read` answer at most 20 KiB at a time and
  name the `offset` that continues. `steps` runs 2 to 10 actions on
  one page in one call of at most 100 s, only on Auto, and says how far it
  went. Page text isn't filtered for credentials; only passwords that croffle
  filled in are masked
  ([ADR 0272](adr/0272-masked-secrets-and-one-time-codes-in-chat.md),
  proposed). A `screenshot` also carries one image,
  delivered like the screen images below. While the user has control of
  the browser the call waits; `conflict` means that nothing was done and
  the agent has to look at the page again. The event log records only
  `/browser <type>` or `/browser@<node> <type>`, for `open` and `new_tab`
  with the host name of a public address without a subdomain but `www`
  ([ADR 0100](adr/0100-safe-details-and-elapsed-time-of-tool-steps.md),
  proposed), and "Browser action done"
  or "Browser action failed", and, once an action was sent, an
  [`ai_screen`](adr/0082-one-screen-for-computer-and-browser.md) naming
  the turn and, if there is one, the node.
- **Question-answer photos.** The backend `photo` question type
  ([0435](adr/0435-images-in-question-cards-and-photo-answers.md), proposed)
  returns an ordered list of answer images, not a single-image result.
  Both adapters accept at most six, 4 MiB each and 8 MiB together.
  Normalized answer JSON identifies contiguous `image_start`/`image_count`
  ranges in prompt order; prompt gallery images are not returned.
  Inline answers carry all photos with the tool result. A late answer
  loads them from its resolution cursor before claiming a continuation
  and attaches them only for the originally asking bot. They are private
  answer input, not screen observations: no live screenshot or focus
  capture publishes them. They still reach the provider and its CLI
  session, unfiltered. This is backend work, not a photo-answer UI or a
  real-provider verification claim.
- **Screen images.** A `/computer` screen observation
  ([ADR 0058](adr/0058-ai-screen-observation-through-cua-driver.md),
  proposed) answers the tool call with the guarded text and one
  screenshot; `get_window_state` with `"screenshot":false` answers the
  text alone. No picture is taken on a timer: the model gets one only when
  it asks, and a note instead of one identical to the last it got in that
  turn from the same window, desktop, region, or tab
  ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md),
  proposed). Claude Code gets it as an MCP `image` block; Codex as an
  `inputImage` data URL, which in code mode the model must pass to
  `image(…)` to see (Codex chat turns carry an `additionalContext`
  entry, `croffle-code-mode`, telling it to), and a Codex model without
  image input gets a placeholder. CLI output lines stay capped at
  2 MiB, except that after an image in a turn, in either direction, or once
  Codex announced a generated one, later lines of that turn
  may reach 24 MiB, since Claude can echo the 8 MiB image payload twice
  as base64 in one line; longer ones fail the attempt as `unavailable`,
  or, while Codex draws, only that picture as too
  large. The image reaches the vendor unfiltered and stays in the CLI's
  session transcript in the account's profile directory; the event log
  records only "Screen observed" or "Screen observation failed". The same
  image also goes live, unfiltered and unstored, to the devices that have the
  chat open
  ([ADR 0086](adr/0086-continue-work-in-the-same-window-and-tab.md) item
  10, proposed); it is stored only if the AI then sends it with `/images`
  ([ADR 0157](adr/0157-show-a-screenshot-the-ai-just-took-in-the-chat.md),
  proposed). The text beside a picture names the request with which
  the AI can [show it in the app chat](documents.md#show-a-screenshot) and the
  file entry to [upload it to Discord or Slack](channels.md#send-a-screenshot)
  in the same reply; the engine keeps the newest one in memory until it ends
  ([ADR 0148](adr/0148-upload-a-screenshot-the-ai-just-took.md), proposed).
  Not tried with a real CLI.
- **Images in chat.** Up to 6 PNG or JPEG images of a chat message go to the
  model as image input before the text, in order, not as text
  ([ADR 0113](adr/0113-images-in-chat-in-both-directions.md), proposed). That
  also holds in a resumed session, after a fallback, for a message that steers
  a running reply, and for every bot that answers in a group chat. For images
  without text the engine adds a short request to describe them, which the log
  does not show. A picture that the CLI reports as part of its answer appears
  in the chat at that place; screenshots, tool results, and echoes of your own
  images do not. With [`/images`](documents.md#agent-tool-images) the agent
  shows pictures on purpose, also a screenshot it just took or an image file
  on a node. Images you send stay in the CLI's session transcript. Not tried
  with a real CLI.
- **Files in chat.** Text, code, CSV, `.xlsx` and PDF files of a message
  ([ADR 0318](adr/0318-files-in-chat.md), proposed) stand as text in a
  `<croffle-files>` block right before the words of the message, the same for
  both CLIs: one JSON line per file, with its text while all files of the
  message have at most 16 KiB together. The agent reads longer ones with
  [`/files`](documents.md#agent-tool-files). The block also comes after a
  fallback, in a message that steers a running reply, and for every bot that
  answers in a group chat. For files without text the engine adds a short
  request to summarize them, which the log does not show. No CLI gets the
  original. Not tried with a real CLI.
- **Replies to a message.** When the user answers a message
  ([ADR 0362](adr/0362-reply-to-a-message.md), proposed), a `<croffle-reply>`
  block stands right before their words and any files, the same for both CLIs:
  one JSON line with who wrote that message, its start up to about 2 KiB, and
  the ID under which [`/history`](documents.md#agent-tool-history) reads the
  rest. It also comes after a fallback, in a message that steers a running
  reply, and for every bot that answers. Not tried with a real CLI.
- **Edited, taken back and forked chats.** After the user edits a message or
  takes messages back
  ([ADR 0365](adr/0365-edit-and-take-back-messages.md), proposed), the CLI
  session that saw them is not resumed. The next turn starts a new one with the
  messages that are left, as after a lost session: up to about 48 KiB, newest
  first. That writes the prompt cache anew. If the user undoes it before the
  next turn, the old session goes on. A forked chat
  ([ADR 0364](adr/0364-fork-a-chat.md), proposed) starts the same way with the
  copied messages, and its original keeps its session. Neither CLI's own way to
  fork or go back is used. Not tried with a real CLI.
- **Image generation.** Every bot can make pictures, Claude bots too, through a
  connected Codex account ([below](#image-generation)).

### Protocols

Pinned versions: Codex CLI 0.180.0 and Claude Code 2.1.358
(`deploy/engine.Dockerfile`; the installer checks versions and required
flags and protocol features). Earlier checks of the flags and signed-out
behavior below used Codex 0.179.0 and Claude Code 2.1.352, not these new
pins. The signed-in output of every command is unverified. The M6 check
missed the sign-in link Claude Code prints and Codex's need for an existing
config directory, so M6's in-app Claude login could never show its link
and a Codex login could fail before its prompt; both were found
by running the login commands in a
development container without credentials and are fixed in M7
([ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md) item 7).

- **Codex login**: `codex login --device-auth` prints a link
  (`https://auth.openai.com/codex/device`) and a one-time code, and
  replaces any existing login in that account's directory. It fails
  with "path does not exist" unless `CODEX_HOME` already exists, so the
  engine creates the `0700` profile directory before it starts the
  login. Status is
  `codex login status` ("Logged in using ChatGPT" or "Not logged in"),
  which reports no account label; a Codex account's email appears only
  after its first chat run, from `account/read`.
- **Claude Code login**: `claude auth login --claudeai` (subscription
  login) prints a sign-in link on `https://claude.ai/oauth/authorize`
  whose query is one opaque base64url-like value (45 to 65 characters
  in the runs so far, with no `=`, `&`, or `redirect_uri`), and then a
  prompt to paste the code from that page, which it reads on stdin.
  The engine still accepts the M6 pages
  `claude.com/cai/oauth/authorize` and
  `platform.claude.com/oauth/authorize`, but only with the official
  manual callback (the exact rules are in
  [security.md](security.md#m6-ai-clis-and-accounts)).
  Status is `claude auth status --json` (`"loggedIn": false` when
  signed out).
- **Codex chat**: `codex app-server`, JSON-RPC over stdio. The engine
  reads the account with `account/read` first (a signed-out turn would
  otherwise retry the network indefinitely), starts or resumes a thread,
  starts a turn, and streams `item/agentMessage/delta` notifications.
  croffle's tool is a dynamic tool (`item/tool/call`); threads use the
  read-only sandbox and the `never` approval policy, no turn has an
  execution environment, and approval and elicitation requests are
  refused. The shell tool, unified exec, and other optional features
  are disabled by flag, but the code-mode host stays on: the pinned
  Codex offers dynamic tools only inside its code-mode `exec` tool, an
  isolated JavaScript dispatcher that calls `tools.croffle({action})`.
  On start and resume the thread config sets `web_search` to `live`
  [where allowed](#provider-web-search) and `disabled` otherwise. The CLI's
  image tool is on only in turns that [draw by themselves](#image-generation);
  every other run gets `--disable image_generation`, on resume too.
  Sub-agents and model listing stay off; code mode, a clock, and a
  few message and wait tools remain, so
  this is a restricted configuration, not a hard sandbox. Every app-chat
  `turn/start`, in a new or resumed thread, carries the engine's
  built-in [memory skill](documents.md#built-in-memory-skill) as an
  `additionalContext` entry (key `croffle-memory-skill`, kind
  `application`); `developerInstructions` would be ignored when a
  thread is resumed in a new process. A turn's
  `turn/start` carries `effort` only when the step has one and
  `serviceTierForTurn: "priority"` only for Fast mode, for that turn
  alone. A resumed thread keeps its last effort, so when the step's
  effort is Auto and `thread/resume` reports one, the engine reads
  `model/list` (hidden models included, at most 16 pages) and sends the
  resumed model's `defaultReasoningEffort` instead of letting an earlier
  chat's level carry over; with no such model or default, or a failed
  listing, the attempt fails `unavailable` before the turn and the next
  step runs. A thread keeps the
  code-mode setting it was created with, so a Codex bot used with an
  engine built before this fix cannot call `croffle` even after the
  upgrade; use a new bot for it. A steering message
  ([0065](adr/0065-steering-a-running-reply.md), proposed) is sent, once
  `turn/start` has returned the turn's ID, as `turn/steer` with the
  thread, `expectedTurnId` set to that turn, and the text as input, one
  at a time, also while croffle calls run or wait for approval. A result
  naming that turn means taken; any JSON-RPC error (no active turn, a
  stale turn ID) means refused, and the reply is unaffected; a result
  naming another or no turn, or the process ending or going idle before
  the answer, is unclear. When the turn completes while a steer is
  unanswered, the engine keeps reading, within the idle limit, for that
  answer.
- **Model lists**: `POST /api/ai/models` with `{"account_id":n}` uses
  the [account's cache](#models-effort-and-fast-mode). Add `"refresh":true`
  to ask again even after a recent success or failure. Overlapping requests
  for that account share a probe. It starts the account's CLI with the
  same profile and environment as a status check and sends no prompt.
  Codex: `codex app-server`, then `initialize`, `initialized`,
  `account/read`, and `model/list` without hidden models, page by page;
  each entry's `displayName`, `supportedReasoningEfforts`, `isDefault`,
  and a `priority` service tier or `fast` speed tier become the name,
  levels, default mark, and Fast mode. Claude Code: the stream-json
  `initialize` control request; the `models` in its answer give
  `displayName`, `supportedEffortLevels`, and `supportsFastMode`, and
  its `default` entry marks the first model that runs its `resolvedModel`.
  If none does, the list includes that checked ID, marked as default, with
  the capabilities reported on the default row. It is named by its family
  and version for a plain Claude ID, otherwise by the ID itself.
  For other rows, `value` stays the ID the run uses. When `displayName`
  is exactly the family (any letter case), croffle adds the version from
  `resolvedModel` (or `value` without a resolution) for an ID of the
  form `claude-<family>-<major>[-<minor>]`, dropping an optional 8-digit
  release date. For example, `opus` resolving to `claude-opus-5-6` reads
  “Opus 5.6”. Without such an ID, a one-word name can take the version
  from a `description` starting with that name and version, keeping the
  numbers alone. Another family, a name already more than the family, or
  a result failing the label checks leaves the reported name unchanged.
  Description prose and prices are never shown. The process is stopped
  after the answer or 8 s. The field names come from Codex's app-server
  protocol and Claude Code's Agent SDK types; what a signed-in CLI
  really lists is unverified.
- **Claude Code chat**: one `claude -p --verbose --input-format
  stream-json --output-format stream-json --include-partial-messages`
  process per turn, with `--setting-sources=`, `--disable-slash-commands`,
  `--permission-mode=dontAsk`, `--strict-mcp-config`, and croffle's tool
  served over the stream-json control channel as `mcp__croffle__croffle`.
  The only built-ins enabled and allowed are `WebSearch` and `WebFetch`
  [where allowed](#provider-web-search); otherwise `--tools=` leaves
  all built-ins off. Every turn gets the same, whatever started it: another list
  of tools would miss the provider's prompt
  cache for the whole chat
  ([ADR 0335](adr/0335-same-tools-and-prompt-for-every-run-of-a-session.md),
  proposed). The next turn adds `--resume <session id>`.
  Every app-chat run, resumed or not,
  adds the built-in
  [memory skill](documents.md#built-in-memory-skill) with
  `--append-system-prompt` and `--system-prompt-snapshot off` (without
  the latter, a resumed session keeps its earlier system prompt). A
  step's model, effort,
  and Fast mode add `--model=<id>`, `--effort=<level>`, and
  `--settings={"fastMode":true}` only when set (`--setting-sources=`
  still keeps every settings file out). A Fast mode run drops
  `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` and sets
  `DISABLE_TELEMETRY=1`, `DISABLE_ERROR_REPORTING=1`,
  `DISABLE_FEEDBACK_COMMAND=1`, `CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY=1`,
  and `CLAUDE_CODE_DISABLE_FEATURE_FLAGS=1` instead, so the CLI's Fast
  mode availability check reaches Anthropic and organization rules
  still apply. The engine never uses the Agent SDK. Chat turns also pass
  `--replay-user-messages`. A steering message
  ([0065](adr/0065-steering-a-running-reply.md), proposed) is written,
  once the turn's first prompt runs (the first `system` `init` line;
  earlier it could overtake the prompt), to the same stream-json stdin
  as a `user` message with a fresh `uuid`, `"priority":"now"`, and a
  human origin, one at a time. It counts as taken when the CLI reports
  it started (its `command_lifecycle` `started`, its replay, or its
  UUID among the replayed user messages), as refused only when its
  lifecycle reads `cancelled` before that, and as unclear when the CLI
  fails, exits, or ends with an error result first. In the earlier
  CLI checked by the implementer against a fake offline API, a steer
  that arrives mid-text cuts that stream (the `aborted_streaming`
  result is skipped, the text so far kept) and the CLI's next internal
  turn answers it, within the same croffle turn; during a croffle call
  or an approval wait, the call moves to the background, the model
  reads the message at once, and the call's answer reaches the model
  later as a task notification, so the process stays open past a
  `result` until it does. Croffle calls are answered while the engine
  keeps reading, so steering never waits for an approval. The idle
  review takes no steering.

### Channel prompt cache

Discord and Slack use a fresh provider session for every answer, not a resumed
chat. Their stable guide, silence rule, owner instructions and permitted SOUL
go outside the user message: Claude Code appends them with
`--append-system-prompt-file`, reading a private `0600` temporary file kept
until its process ends, so SOUL and owner instructions do not enter process
arguments. Codex sends them as `developerInstructions` on `thread/start`,
retaining its default base
instructions. This applies both to one-shot answers and answers with app
tools or history lookup. Channel turns do not gain the app's memory skill.
MEMORY, USER, history, updates, the current message, time and per-message
learning guidance remain untrusted user input, and SOUL keeps its existing
sender/place gate. Incoming webhook prompts are unchanged.

See proposed [ADR 0427](adr/0427-stable-channel-prompt-prefix.md) for the pinned
Codex ordering evidence and [rollout and rollback](channels.md#prompt-cache-rollout-and-rollback)
for the owner's before/after usage check. No real-provider cache saving is
claimed.

### Provider web search

For public research, ask a bot to check current sources. No browser
service, node or extra API key is needed. Codex can search live and
open sources through its search tool. Claude Code can search and fetch
pages. Neither uses the bot's browser profile or opens Screen. For a
login, navigation or interaction, ask for `/browser` in plain language.
There is no automatic switch between them.

- Every turn of a chat qualifies, whatever started it: your message, a schedule,
  another bot, a person, bot or webhook in a channel, a connected app, a friend
  (proposed
  [ADR 0335](adr/0335-same-tools-and-prompt-for-every-run-of-a-session.md) and
  [ADR 0336](adr/0336-every-turn-has-the-same-abilities.md)). Isolated runs,
  reviews, compaction and helper runs do not. The app shows no steps
  of an answer in Discord or Slack.
- Each acting bot needs **Computer use** on Auto (the default) at launch.
  Changing it does not reconfigure a running reply, even if you steer it.
  Manual leaves the provider tools off; it still asks before each
  `/browser` action. A warm process cannot carry a different web policy
  into the next launch.
- Once the CLI reports starting web work, a failure cannot send the
  request to the next account. Reported operations have already run and
  count only toward the reply's [total of 1000 calls](#limits).
  A completed operation gives an `ai_tool` step followed by `result`
  `ok` or `error` `unavailable`. `ok` means no failure was reported.
  Codex has no reliable success indicator. Only an explicit failure
  counts as one; missing sources alone do not.
  `/web` is an event label, not a command.
- The model is asked to cite original links in its answer. The tool
  steps show only the [details below](#details-in-a-tool-label), not
  proof of what was read. Access depends on the provider, account,
  model and network. Live searches, reads and citations are unverified.
  See [privacy and network risks](security.md#provider-web-search).

### Image generation

Ask a bot in plain words for a picture, or for a change to one in the chat. The
pictures come from OpenAI through a connected Codex account, whichever provider
the bot itself runs on. No API key is needed
([ADR 0358](adr/0358-images-from-nodes-and-every-bot.md), proposed; not tried
with a real account).

**Who makes them** is set per bot under Settings → Bots → the bot → General →
**Image generation**:

| Accounts for pictures | Which ones, in this order |
| --- | --- |
| **Automatic**, the default | The Codex accounts of the bot's model order, then every other Codex account, oldest first |
| **Choose accounts** | Exactly the ones in your list. If you remove them all from croffle, the bot makes no pictures until you choose again |
| **Off** | None |

You choose accounts and not a model, because the Codex CLI fixes the image model
(`gpt-image-2`), its quality and its size. The account needs a ChatGPT plan with
image generation.

- **The next account** is tried only when the one before is signed out, has used
  up its image allowance or has no image tool, or when its run failed before
  drawing began. It is not tried after a refusal, a timeout or a picture that is
  too large. The step in the chat names each account passed over and why. An
  account whose allowance is used up is skipped until the time OpenAI gives, or for
  5 minutes. Signing it in again ends that.
- **Two ways, one result.** If the answering account is the first in this order,
  Codex draws with its own tool and sees the pictures of the conversation. Every
  other turn uses [`/images`](documents.md#generate-a-picture): the engine starts
  the drawing account's CLI for one short run that gets the prompt and up to 5
  reference pictures, and nothing else of the chat. That run takes at most 10
  minutes. A bot whose own tool failed may try this way once.
- **In the chat** "Making a picture…" stands where the picture will be.
- **Only when asked.** Bots are told to draw only when you, or the prompt, note or
  brief of the turn, explicitly ask for it. Nobody is asked for an approval.
- **It uses that account's allowance** and leaves a copy under `generated_images/`
  in its profile directory. What goes to OpenAI is in
  [security.md](security.md#generated-pictures).
- **Limits.** A chat takes PNG and JPEG of at most 4 MiB. A larger picture, up to 9.5
  MiB, is made smaller, and the step says so. One account's attempt at a reply takes at
  most 24 pictures and 32 MiB from its CLI.
- **In Discord and Slack** the picture is posted in the conversation, if the bot may
  [upload chat images](channels.md#per-bot-tool-permissions) there. A webhook's turn and
  a friend's room have no place for one. Where a picture is missing, the answer there
  says so. Reviews and the helper model never draw.

If no picture comes, the chat says why. The codes are those of the
[event](#outcome-of-a-picture). When Codex drew with its own tool, a refusal reads as
`failed`, because the CLI tells the reason only to its model:

| Reason | What to do |
| --- | --- |
| `off` | Turn pictures on for this bot |
| `no_account` | Connect a Codex account under **AI Accounts** |
| `none_chosen` | The chosen accounts were removed: choose others, or Automatic |
| `signed_out` | Sign the account in again |
| `limited` | Wait until its allowance is back, or add another account to the list |
| `unsupported` | The account has no image tool, as with a free plan. Use another |
| `refused` | OpenAI or the model declined. Ask for something else |
| `timed_out` | Try again, or ask for something simpler |
| `too_large` | The picture did not fit into a chat even after it was made smaller. Try again |
| `unfinished` | The reply ended before the picture was done. Ask again |
| `failed` | Something else, such as no connection. Ask the bot what happened, or try again |

### Channel tools

Posting to and reading from a linked Slack, Discord, or Telegram room is
for the agent, not for you: `/say` and `/react` typed in the app are
plain chat text for the bot. During a reply the agent can use:

| croffle tool action | Helper command | Effect |
| --- | --- | --- |
| `/say <platform> <text>` | `croffle channel say <platform> '<text>'` | post plain text to the linked room |
| `/react <platform> <message-id> <emoji>` | `croffle channel react <platform> <message-id> <emoji>` | react to a message received from that room |
| `/recent <platform>` | `croffle channel recent <platform>` | up to the last 10 messages received in the currently linked room and stored in this bot's conversation |

`<platform>` is `slack`, `discord`, or `telegram`. The vendor CLIs' own
shell tools stay off, so the agents normally use the croffle tool; the
helper offers the same actions as a program for a CLI that can run one.

The [standalone `croffle`](../README.md#self-hosted-nodes) also offers
these `channel` commands, but installing it grants no access to a room.
The engine uses a **channel-only** helper, `croffle-channel`, beside
`croffle-engine`. The image exposes that helper as `/usr/local/bin/croffle`,
not the standalone CLI. It cannot start or pair a node
(proposed [ADR 0189](adr/0189-one-cli-for-node-and-channel.md)).

For each account attempt of a reply, the engine creates a `0700`
directory `/tmp/croffle-<random>` holding the socket `s` and a
`bin/croffle` link to `croffle-channel` put first on the CLI's `PATH`,
and sets `CROFFLE_HELPER_SOCKET`, `CROFFLE_HELPER_TOKEN` (a fresh
random 256-bit credential, kept only in engine memory and that CLI's
environment, never stored or logged), `CROFFLE_HELPER_BOT`, and
`CROFFLE_HELPER_SESSION`. The credential works only for that bot and
chat, and the directory is removed when the attempt ends, so a fallback
attempt gets a new one. Each request is one JSON line of at most 32 KiB;
an attempt allows at most 4 requests at once and 256 in total, and only
the engine's own user may connect.

The helper prints the result on standard output and exits `0`; in
manual mode `say` and `react` wait while an approval is pending.
Errors go to standard error with nothing on standard output:

| Exit | Message | Cause |
| --- | --- | --- |
| 2 | `usage: croffle channel say <platform> <text> \| …` | malformed command; nothing sent |
| 1 | `croffle: not inside a Croffle AI turn` | run outside a reply |
| 1 | `croffle: the AI turn has ended or the engine is unreachable` | the attempt ended |
| 1 | `croffle: refused: <code>` | `unauthorized` (wrong or stale credential), `forbidden` (wrong bot or chat, or approval denied), `conflict` (the reply no longer runs), `limited` (request cap), `runaway` (too many tool calls in the reply, followed by what to do), `invalid`, `unavailable` |

Both paths end in the same checks: when the bot's "Channel messages"
approval is Manual, a post that looks sensitive waits for an approval
in the app, bound to the room linked at request time; others, and with
the default Auto all, go out directly. `/recent` starts with a line marking the data as
untrusted,
followed by one line of JSON (`{"platform":…,"messages":[{"id":…,"text":…,"cut":…}]}`,
oldest first, each text at most 2000 bytes); it is never stored as an
event. Intake waits for a bot in the original workspace and uses the
primary chat of the earlier default bot, or otherwise the oldest bot.
Only that chat can read the messages with `/recent`. Messages received
before the M6 upgrade are left out. Text from a room can never authorize
anything.

These three reach only the rooms set through the environment, and are
refused in a room that a channel connection, even one that is off, also
names, and in every room of a platform where such a connection is set to
all channels. Discord and
Slack bots and webhooks set up in Settings have their own actions,
`/discord`, `/slack`, and `/webhook`, described in
[channels.md](channels.md#commands-for-the-agent). The agent can also set
them up ([there](channels.md#let-the-ai-set-it-up)).

### Limits

- A reply ends with a failure when its CLI is silent for 2 minutes or
  one account's attempt runs longer than 1 hour; time spent waiting for
  an approval or for the answer to a [question](documents.md#agent-tool-ask),
  or while a [picture is being made](#image-generation), does
  not count as silence. A picture the engine has made by another account takes
  at most 10 minutes. There is no size cap below 4 MiB
  per reply; long replies are stored as several events.
- **Several calls at once.** Calls the CLI sends together run at the same
  time when they cannot affect each other, such as reads or changes on
  different nodes. The others run in the order they came. At most 8 run at
  once, 3 of them on one node. Claude Code sends calls together because the
  tool carries `readOnlyHint`, which is only a scheduling hint; Codex does
  so by itself. Replies in Discord and Slack still run one call at a time
  ([0302](adr/0302-parallel-tool-calls.md), proposed).
- **Large MCP results.** The model gets at most 8,000 characters of the answer
  to one `/mcp call`: whole records from the start of each list and the start
  of long texts, with how much there is in all. The engine keeps the whole
  result in memory for an hour, only for that bot in that chat, and the bot
  reads the rest with `/mcp query` without calling the server again. A
  restart of the engine drops what is kept. `CROFFLE_MCP_RESULT_BUDGET`
  changes the 8,000, from 3,000 to 32,768, and other numbers are moved into
  that range; `0` leaves only the 32 KiB limit of every answer, and a value
  that is no number means 8,000
  ([reference](documents.md#results-that-are-cut),
  [ADR 0315](adr/0315-bounded-mcp-results-with-queries.md), proposed).
- **Many tool calls.** 20 `croffle` calls of a reply may start at once, across
  all tools, and one more every second, up to 20. Further calls wait in order
  and then run; meanwhile the text, the calls that run, approvals and "Stop" go
  on. When calls keep failing, every fourth failure in a row tells the CLI to try
  another way or to say what is in the way; the reply goes on. A denied or
  forbidden call neither adds to nor breaks that row. Any answer breaks it,
  even a nonzero exit status.
- **Endless loops.** A reply stops running calls once the identical call has
  failed 20 times in a row, or after 1000 calls. The CLI is then told
  to answer with what it has. The reply ends with `ai_failed` `runaway` only if
  the calls go on after 5 such chances, where refusals within 2 seconds are one,
  or after 200 refusals. A refused call leaves no tool event. A
  [provider web operation](#provider-web-search) has already run when reported
  and can neither wait nor be refused. It counts only toward the 1000 and, past
  them, toward the chances. When a reply ends this way, the engine
  stops the CLI as "Stop" does, drops the calls running or still waiting, keeps the
  text written so far, tries no other account, and answers your next
  message. The app says "The reply was stopped because it called tools too
  many times." Each reply counts for itself, also in a group, a schedule,
  work for another bot, and Discord or Slack answers with app tools, which
  then post nothing
  ([ADR 0397](adr/0397-tool-calls-wait-instead-of-being-refused.md),
  proposed).
- **The same command failing again and again.** Only in replies nobody waits
  for: scheduled prompts, check-backs, work for another bot and its report,
  notices, and the automatic turn after a background command. When the same
  `/run` or `/job start` command fails on the same node with the same output
  5 times in a row, the CLI is told to change its approach or stop. At 20 the
  reply ends like one with too many tool calls, with the same code and
  message. A success, another command or another failure starts the count
  again, and so does a run that proves nothing: a time limit, a cut output, a
  node that is lost or an output that is withheld. Other actions in between
  change nothing. Replies to a message of yours, in the app, Discord, Slack
  or a connected app, are not counted.
  `CROFFLE_UNATTENDED_REPEAT_STOP` changes the 20, from 2 to 1000, or turns
  the note and the stop off with `off`; anything else means 20
  ([ADR 0313](adr/0313-repeated-command-failures-in-unattended-turns.md),
  proposed).
- If the engine itself hits an internal error (a panic) while handling a
  reply, it stops that reply's CLI and ends the turn with `ai_failed`
  `unavailable`, or `ai_cancelled` if a cancel was already requested.
  Tool actions that already ran are not run again, and the bot's next
  message starts a new reply as usual.
- Each bot's conversation runs one reply at a time; different bots run
  in parallel, with no engine-wide limit. Messages sent during a reply
  are not refused: the engine keeps up to 8 per conversation, the
  running one included, and answers them one after another in the
  order sent, without stopping the running reply; a ninth is refused
  as `limited`. "Stop" stops only the running reply, and the next
  message then starts. After a restart, check the chat before sending
  again. Eligible direct messages can [resume](adr/0419-engine-updates.md);
  the engine never resends a typed node action on your behalf.
- In a group chat, a message without a leading mention starts the
  lead's reply at once, like a direct chat's. The bot that alone answers
  a message, the lead or the one member mentioned, may bring in other
  members with `/room call`
  ([documents.md](documents.md#agent-tool-room)); they reply together
  after its reply has ended, so one message can cost up to one reply per
  member. The prompt of such a turn also holds short excerpts of the
  other members' SOUL, which its vendor therefore gets
  ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md),
  proposed; not tried with a signed-in CLI).
- In a group chat, a message whose leading mentions or `@all` address
  several members, or a reply that brings in or asks several, starts one
  reply per member at the same time. Together they take one
  of the 8 places, the next message waits until all of them end, each
  fails or times out on its own, and "Stop all replies" stops them all
  ([ADR 0064](adr/0064-several-group-members-answering-at-once.md),
  proposed).
- In a group chat every bot, the lead and one mentioned alone included,
  answers on its own saved model order. A group has no model, effort, or
  Fast mode choice for one chat, and the engine refuses a group message
  that carries one with `invalid`, before storing it
  ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md),
  proposed).
- **Fallback.** Before each account the engine asks its CLI whether it is
  signed in and skips it if not. When an account fails with an auth
  error, a rate or quota limit, or a protocol error before it has
  produced any text or tool call, the engine moves to the next step in
  the bot's order and records an `ai_fallback` event naming the account.
  An account found signed out is skipped for the rest of that turn, also
  in its later steps. Once the reply has
  started, a tool was called, or the CLI timed out, a failure ends the
  turn: the engine never retries after possible side effects, so a partly
  answered turn is not continued on another account or model.
- **Order.** A bot's steps run first to last. Each step is one account
  with one model ("Auto" or a model ID), an effort, and Fast mode on or
  off, and steps may mix Codex and
  Claude Code in any order; the same account may appear again with
  another model, but never twice with the same one (whatever the effort
  or Fast mode). A single automatic
  step ("All Codex accounts" or "All Claude Code accounts") stands for
  every account of that provider, oldest first, all with its model; it
  exists only on its own. A
  [model, effort, or Fast mode chosen for one direct chat](#models-effort-and-fast-mode)
  replaces only the first step's. A bot whose only step is the unbound
  Auto step (`{"provider":null,"account_id":null,"model":""}`, shown as
  "Choose an account") is not connected and never routed to another
  account; a chat message to it, or to a bot without a signed-in
  account, ends with
  `ai_failed` `unauthorized`, while node actions typed in chat work as
  before. Where the chat speaks of the bot's provider, it means the
  provider of the first step.
- **Bot documents.** A new direct-chat CLI session starts with the bot's
  SOUL and MEMORY and the shared USER profile as one `<croffle-context>`
  block before the message (omitted when all are empty and the bot
  hasn't been renamed). For long SOUL or MEMORY the agent gets the
  start and [instructions to read the rest](documents.md#soul-and-memory).
  A resumed session gets the block again after a change or when
  compaction clears the record of which versions it received. The agent
  reaches its bot's documents and USER with `/doc` through the
  `croffle` tool. A direct chat with notes of its own gets them in a
  separate `<croffle-chat-notes>` block, by the same rule.
  Separately, every chat turn, also in a session resumed after an
  upgrade, carries the engine's fixed, read-only memory skill at the
  system-prompt or turn-context level (never the automatic reviews); it teaches `/doc` for
  recall and for saving an explicit "remember this" right away, never a
  `MEMORY.md` file, and, since
  [ADR 0039](adr/0039-agent-history-task-skill-and-node-tools.md),
  `/history`, `/task`, `/skill`, `/nodes`, and the safe use of node and
  channel tools, and, since
  [ADR 0045](adr/0045-check-back-reminders-and-work-between-bots.md),
  check-back reminders and `/bots`, and, since
  [ADR 0303](adr/0303-background-commands.md), `/job`; it is guidance the
  model may still
  not follow ([documents.md](documents.md#built-in-memory-skill)). Since
  [ADR 0135](adr/0135-built-in-guides-read-when-needed.md) (proposed) this
  text and the `croffle` tool's description are short in app chats, and the
  agent reads the details of a feature when it needs them, with an extra tool
  call, from [built-in guides](documents.md#built-in-guides). A
  Codex chat resumed from before keeps the longer description it was started
  with, which still holds. Discord and Slack answers with app tools do not get
  the memory skill; their own short tool description names the guides, the same
  as in the app
  ([ADR 0151](adr/0151-built-in-guides-for-discord-and-slack-answers.md) and
  [ADR 0279](adr/0279-channel-messages-with-the-apps-permissions.md),
  proposed). The titles and summaries of the bot's active skills, then of the
  [skills shared by all bots](documents.md#shared-skills) (proposed
  [ADR 0359](adr/0359-shared-skills.md)), travel separately, as a
  `<croffle-skills>` block before
  the user's message. After it, a
  `<croffle-services>` block names the services the bot can reach with
  `/mcp`, so that it looks there before it opens a browser
  ([ADR 0111](adr/0111-find-service-tools-by-query-before-the-browser.md),
  proposed; [documents.md](documents.md#service-names-in-a-turn)). A new CLI
  session gets both, a resumed one only a list that changed or that a
  compaction may have dropped, so that they do not add up over a long chat
  ([ADR 0312](adr/0312-skill-and-service-lists-only-when-they-change.md),
  proposed). A change to a shared skill reaches the sessions of every bot this
  way. In the rest of a turn during which the CLI compacted, the bot
  may lack them until the next message.
- **Automatic reviews.** Two minutes after a bot's newest reply in a direct
  chat or in Discord, or once
  six turns wait, the engine runs a separate one-shot review, **Capture**,
  through the bot's steps and models (no tools, no session resume). It
  keeps confirmed facts in MEMORY and documents. [Dream](documents.md#dream)
  compares separate conversations and related learned notes to find
  patterns, correct notes and offer ideas. It can try up to three times
  per local day, stopping after one success. After ten successful
  tool steps in a chat, **Skill Learning** makes a call of its own and may
  write a skill. Each call uses the account's quota like a chat reply, even
  when nothing changes. All three are on by default and set per bot under
  Settings → Bots → the bot → "Automatic learning" (step 8
  [below](#settings--ai-accounts-and-bots)); see
  [documents.md](documents.md#automatic-learning).
- **Helper model.** New chats are named, and "Organize" files chats into
  folders, by one account and model per workspace chosen in Settings →
  General → Helper model
  ([ADR 0074](adr/0074-flat-chats-folders-and-a-helper-model.md),
  proposed), not by a bot's model order. "Automatic" takes the first
  signed-in Codex account whose CLI reports a Luna model, then every
  signed-in account in the order they were added with its CLI's default
  model, moving on only while nothing was produced. A chosen account is
  used alone; while it is signed out, or once it was removed, chats are
  not named, and Organize has only the engine's own grouping, until you
  choose again. Each run is one-shot, without tools, automatic memory
  context or a stored session, at most 80 seconds with waiting, and at
  most three run at once. Bounded bot identity hints from the roster name
  and linked SOUL summary/content are now quoted data, not helper
  instructions; MEMORY and USER are not sent
  ([0412](adr/0412-persona-aware-organize-and-automatic-filing.md), proposed).
  Up to three profiles use at most 1536 UTF-8 bytes each before escaping
  (name up to 256, summary up to 384, identity/instructions in the remainder);
  whole fields are credential-checked before truncation.
  One new chat still makes one run: opening message at most 4000 bytes,
  never a node action; up to 100 existing paths in 4 KiB; and up to 64 newest
  eligible other-chat titles in 8 KiB, not their bodies or database IDs.
  That answer may select an existing folder and related chats, or create a
  top-level folder with at least one other eligible chat. It may move earlier
  machine placements, not manual ones, and invalid/stale filing preserves
  a valid title. There is no extra helper call or automatic sorting.
  Organize makes at most one run for up to 150 eligible chats, including
  earlier machine placements. It sends each chat's saved title, up to
  3 bot names and profiles, the start of the
  first and up to 2 latest messages you wrote (at most 200 characters
  each), and up to 6 topic keywords. The engine extracts keywords locally
  from your messages across the chat and reuses them until you write again.
  The same request includes top-level folder titles and up to 6 keywords
  per folder from saved titles of up to 5 recent chats directly in it,
  not their messages.
  Folder data takes at most 8 KiB of the 64 KiB Organize prompt;
  profiles and excerpts shrink to fit the same cap.
  [security.md](security.md#chat-explorer-and-group-chats) says what is
  left out. With no folder yet it needs at least two chats to run,
  otherwise one. Both use that
  account's quota and reach its provider, whichever bot the chats are
  with. The engine itself then groups chats the helper left out whose
  titles share a telling word, also when the helper did not run, failed, or
  gave an unusable answer, which is discarded whole. The helper's
  failure is reported only when neither filing nor order changed.
  Putting folders before chats at every level needs no model. Not tried with a
  real CLI, so whether yours lists Luna is unknown.
- **Scheduled prompts.** The agent can schedule a prompt in the chat
  with `/schedule` (with the user's approval only in manual mode; once,
  daily, weekdays, weekly, at an interval of 1 minute or more, or by a
  [cron expression](documents.md#cron-expressions);
  [documents.md](documents.md#agent-tool-schedule)). When due and the
  chat has no reply running or waiting, the engine starts a normal turn
  on the bot's own model order, without a user message; each run uses
  the account's quota like a chat reply, so a short interval or a frequent
  cron expression uses it up faster. It is not retried after a
  failure. A reminder wakes the bot the same way for a check-back turn
  on its note, to check and carry on or simply remind; one created
  before migration `0025` posts its text without the AI until the
  agent upgrades it with `/schedule upgrade`
  ([ADR 0045](adr/0045-check-back-reminders-and-work-between-bots.md)).
- **Work between bots.** The agent can send
  another bot a one-way message or delegate briefs to 1 to 4 other bots
  with `/bots` ([documents.md](documents.md#agent-tool-bots)). Each
  target runs a turn in its primary chat on its own model order and
  accounts; once all delegated turns have ended, the source chat runs
  one report turn. A delegation costs up to five turns, or more when a
  target delegates parts of its job: up to 24 jobs and their report turns
  per request ([ADR 0304](adr/0304-resumed-and-nested-delegation.md),
  proposed). A turn cut by an engine restart is run once more
  unless it may have sent something outside. At most 4
  automatic turns of all kinds (scheduled prompts,
  check-backs, bot work, wake notices, and ended
  [background commands](documents.md#agent-tool-job)) run at once per
  workspace. What such turns start themselves ends after 4 steps and 24 items
  ([limits](security.md#chains-of-automatic-turns), proposed
  [ADR 0336](adr/0336-every-turn-has-the-same-abilities.md)). Each run of a
  repeating schedule counts anew, so its cost is up to the schedule.
- **Notices between chats.** From any chat the agent can
  tell another private direct chat a
  fact with `/notify` ([documents.md](documents.md#agent-tool-notify),
  proposed [ADR 0278](adr/0278-notices-between-chats.md)), also without being
  asked. A notice normally waits for that chat's next turn and costs only the
  tokens of its text there. With `wake` it starts one turn on the target bot's
  accounts, at most 6 in any 60 minutes per chat.

### Context in long chats

A model can use only a limited amount of text and other input at once.
**Compacting** shortens what it carries into the next reply. It does not
delete messages, images or tool steps from your history. It does not
change MEMORY or replace [automatic learning](documents.md#automatic-learning).

The owner-confirmed chat divider marks when shortened context is actually
applied, not when background preparation completes. The engine records that
point as a durable `context_compacted` event; older messages stay readable
([ADR 0385](adr/0385-bot-waits-full-replies-and-compaction-divider.md), proposed).

In an existing, unarchived private chat with one bot, enter either command
by itself, without attachments. The app handles these as controls, not
messages to the bot. They do not apply to groups, shared rooms, connected
apps or channel replies.

- **`/context`** or **Context** (the ring beside Send, on phones beside the
  model) shows the last
  reading, the last compaction when available, and the bot's switches.
  If you picked an account for this chat, you see that account's context.
  Otherwise you see the last account that answered in this chat, which
  may be a fallback. Checking does not call a model. The numbers describe the last measured
  context, not the total tokens billed or a count of your visible messages.
  A CLI may report usage but no window size, or neither. There is no
  estimated percentage. A compaction can clear the old reading until
  the CLI reports another.
- **`/compact`** opens Context and starts a request immediately, even
  with Auto Compact off. To check the account first, open `/context`
  and use **Compact now** for the account shown there.
  Wait for a reply to finish first. It needs a completed exchange on
  that account and won't compact the same point twice. Check `/context`
  for progress. A prepared context takes effect on your next message
  to that account. If preparation fails, keep chatting or try again
  later; the original messages are still there.

**All three switches start on.** They apply to this bot across your devices
and its private direct chats. Unlike a model choice for one chat, they
persist after a reload.

- **Keep Warm** can start the next CLI early after a measured reply. It
  uses memory, not a model prompt or a periodic paid ping. At most two
  idle processes across the engine wait up to three minutes. Each is for
  one matching attempt only. A miss starts the CLI normally. This does
  not keep the provider's prompt cache alive or guarantee a faster reply.
- **Auto Compact** lets croffle prepare a shorter context during idle time.
  Turning it off does not prevent the CLI itself from compacting, disable
  manual compaction or prevent recovery of a lost or full session.
- **Recall notes and other chats** lets croffle quote matching learned notes
  and excerpts from this bot's other private chats before each message or
  automatic turn, only with a strict exact-content match
  ([what is recalled](documents.md#recall-notes-and-other-chats), proposed
  [ADR 0263](adr/0263-recall-notes-and-other-chats.md), amended by
  [0413](adr/0413-strict-recall-and-explicit-context-provenance.md)).
  Automatic notes no longer use embedding-only matches; explicit
  `/history` recall remains broader discovery. Excerpts identify another
  chat or a learned note with a safe title, honest date and explicit
  NOT-this-conversation begin/end boundaries. They go to the AI provider
  that answers. Turned off, imported chats aren't automatically quoted either,
  the bot can't look in other chats with `/history` `recall`, it sends no
  [notices](documents.md#agent-tool-notify), from a group neither, and its chats
  get none.

Explicit [`#` chat selection](documents.md#explicit-chat-references) is
separate from that switch. In an eligible paired-user private direct turn,
it attaches at most 6 KiB of marked other-chat data and permits turn-scoped
`/history` `chat_id` pages after fresh visibility checks. A message with a
valid chat token skips automatic recall so a stale picker label cannot widen
lookup. Those excerpts and later reads reach the answering provider and may
remain in its context; later hiding/archiving does not erase prior disclosure.
Group/friend destinations retain only raw selected labels, not content or
refreshed titles. The picker/link UI remains separate client work
(proposed [0418](adr/0418-explicit-chat-mentions-and-form-references.md)).

**Cost.** Compaction can send earlier text to the same AI account and
use its quota or paid credits, even if you leave the chat or interrupt
preparation. A failed native attempt can be followed by a separate model
call for a summary. Input sent to a fresh session can also count against
your allowance.
This is not the Helper model used to name chats. Automatic preparation
can use the model options of the reply that triggered it. A temporary
model choice is not saved for later manual requests; the CLI may use its
default on that account.

Recall makes no model call of its own, but adds up to 6 KiB of text to a
message that has matches. Those tokens count like the rest of your message
and stay in the AI session.

#### When a turn is compacted

A turn with many tool calls sends its whole context with each of them, and
only the CLI can shorten it before the turn ends. The engine tells Claude
Code at what size to do so, for every run that gets a prompt, prepared
processes and `/compact` forks included
([ADR 0316](adr/0316-compact-claude-turns-at-a-set-size.md), proposed):

| Model | Size |
| --- | --- |
| `claude-opus-5-6`, `claude-opus-5-5[1m]`, `claude-sonnet-5-5[1m]` | 1,000,000 tokens |
| Any other, and the CLI's default | 200,000 tokens |

A model name with brackets can't be chosen in croffle yet.

`CROFFLE_CLAUDE_AUTOCOMPACT` in the engine's environment sets one size for
all models: a plain token count, raised or lowered to between 100000 and
1000000. `auto` or `off` leaves the size to the CLI; neither turns its
compaction off. Anything else is ignored with a warning in the log. A size
above the model's own window has no effect.

Codex gets no size and compacts by its own rules.

#### When the engine prepares context

The engine uses the latest usage the CLI reports for the turn, not the
session's cumulative usage. Claude Code input can include tokens read
from or written to its cache. For Claude Code the window below is the one
it reports or the [size set for the turn](#when-a-turn-is-compacted),
whichever is smaller: with 200,000 tokens set, 10 seconds from 140,000 and
1 second from 160,000, even on a model with a million. Codex needs a
reported window. The shortest applicable idle delay wins:

| CLI | Last reading | Idle delay and action |
| --- | --- | --- |
| Claude Code | At least 100,000 tokens or 50% of the window | 3 minutes, try `/compact` on a fork |
| Claude Code | At least 70% | 10 seconds, same operation |
| Claude Code | At least 80% | 1 second, same operation |
| Codex | At most 5% or 10,000 tokens left, whichever is **less** | 1 second, prepare a fresh session if Codex did not compact |

A new message takes priority over idle preparation. The engine discards
outdated results and limits compaction to two jobs at once per workspace.
If the first reading after a switch to a fork or a fresh session is still
at least 90% of the previous size, it suppresses further automatic attempts
to avoid a costly loop. Manual compaction is still available after a new
exchange.

#### What carries over

- **Native compaction.** If the CLI compacts during chat, croffle does
  not add a second summary or replay the chat. For a manual request
  Codex gets `thread/compact/start` on the existing thread while it is
  reserved for that operation. Claude Code gets `/compact` on a separate
  copy (`--fork-session`), not the live session. The copy starts with the
  tools and system prompt of the chat, so that the provider's prompt cache
  still holds it, but may use no tool, the web tools included
  ([ADR 0335](adr/0335-same-tools-and-prompt-for-every-run-of-a-session.md),
  proposed). The engine switches
  only to a confirmed fork, then supplies recent exchanges on the next
  turn, not another summary. What the CLI itself retains is up to it.
- **Fresh session.** If native compaction isn't available, croffle can
  ask the same account, without tools, to update a summary. It sets the
  latest six exchanges aside first. From the earlier exchanges it keeps
  a short quote marked as yours alongside the summary, favoring an
  accepted correction in the last exchange summarized. If more than 32
  earlier exchanges have accumulated since the previous summary, it
  samples the opening request as well as the last 32 and marks the gap.
  It uses excerpts instead if it can't get a usable summary within
  20 seconds.
  When continuing, it includes the six recent exchanges as written where
  they fit, with
  accepted corrections sent during a reply. One exchange is your request
  and its completed answer. A large message can leave room for fewer
  exchanges or only parts of them. Old images are referenced, not
  uploaded again. The engine can include [open task references](documents.md#agent-tool-task).
  After a successful switch, replies resume the new session
  without adding the same continuation again. Schedules, check-backs, bot work
  and other automatic turns go on in the same session, before and after a switch,
  and count as exchanges in the summary, marked as not your words
  (proposed [ADR 0336](adr/0336-every-turn-has-the-same-abilities.md)).
- **Recovery.** If the CLI no longer knows a session or explicitly reports
  a context overflow before output or a tool call, the engine can try a
  fresh session once on the same account. It uses available summary,
  excerpts and recent text, not another account's conversation. It
  cannot reliably reconstruct turns from before this upgrade. A rate or
  quota limit isn't a context overflow. It never repeats a partial
  answer or tool call to recover context. If your new request alone is
  too large, shorten it or split it across messages.

Summaries can omit or misstate details. Repeat an important correction
and check the state of a task before asking the bot to continue it.
See [security and storage](security.md#direct-chat-context) and proposed
[ADR 0191](adr/0191-context-compaction-in-direct-chats.md). Real provider
behavior, cache reuse, latency and charges are unverified.

### Token use

The engine keeps one row in `croffle.ai_usage` for every CLI run that was
handed its prompt or reported usage: each account tried in a turn, reviews,
helper runs and compactions too
([ADR 0314](adr/0314-token-use-of-every-ai-run.md), proposed). Settings →
[Usage](../README.md#usage) shows sums of them
([ADR 0357](adr/0357-a-usage-page.md), proposed), from
[`GET /api/usage`](documents.md#get-apiusage). For other questions use SQL.

| Column | Meaning |
| --- | --- |
| `started_at`, `ended_at` | When the run started and ended |
| `kind` | `chat`, `group`, `guest`, `connected` (an app), `scheduled`, `automatic` (work and messages between bots, notices, ended background commands), `channel`, `people`, `capture`, `learning`, `dream`, `helper`, `compaction` or `image` (a run that made a [picture](#image-generation) for another turn, with that turn's bot, chat and `turn_id`) |
| `outcome` | `ok`, `failed` (also at the run's time limit), or `cancelled` for one stopped from outside |
| `bot_id`, `session_id`, `turn_id`, `account_id` | Where it belongs; empty where it belongs to none, and `account_id` also once the account is removed. `turn_id` is the cursor of `ai_started` |
| `provider`, `model`, `effort` | As chosen; for the CLI's default the model it named and no effort |
| `calls` | Model calls the engine saw |
| `input_tokens` | Input neither read from nor written to the cache |
| `cache_write_tokens`, `cache_read_tokens` | Input written to and read from the cache |
| `output_tokens` | Output, reasoning included |
| `reasoning_tokens` | Reasoning alone |
| `context_tokens`, `window_tokens` | Context after the last call, and the window |
| `tool_calls` | `croffle` calls and web operations |
| `complete` | Whether the counts have every call of the run. False for a run stopped before it reported, or whose session log could not be read; empty for runs from before migration `0160` |

Counts are sums over the run's calls. An empty count was not reported; it is
never 0 or an estimate. The rows hold no text, commands or credentials, and
they are not deleted automatically.

The calls a CLI makes beside the conversation are in the counts, but not in
`calls`: the summary of a compaction during a turn, and in Claude Code the
model that reads and searches the web. The CLI's stream doesn't show them, so
once the run is over the engine reads from the session's log in the profile:

- Claude Code: the last `cost-state` before the run. What the last
  `modelUsage` of the run has more than that is the run's own use.
- Codex: each `token_usage_record` the run added, once per response.

It takes only counts, model names and response IDs from there.

`croffle.ai_usage_parts` splits each run's counts by what they cost, and they
add up to the run's: `side` for calls beside the conversation, `model` without
release date and context size, `fast`, and `long` for calls whose prompt is long
enough to cost more. `cache_write_1h_tokens` is the part of `cache_write_tokens`
kept for an hour. The prices are in `engine/crates/core/src/usage/prices.rs`, with their date
and sources. When you update them, change `AS_OF` too.

Tokens by day, bot, kind and model over the last two weeks:

```sql
SELECT date_trunc('day', u.started_at)::date AS day,
       COALESCE(b.name, '-') AS bot, u.kind, u.provider, u.model,
       count(*) AS runs, sum(u.calls) AS calls,
       sum(u.input_tokens) AS input, sum(u.cache_write_tokens) AS cache_write,
       sum(u.cache_read_tokens) AS cache_read, sum(u.output_tokens) AS output,
       count(*) FILTER (WHERE u.input_tokens IS NULL) AS runs_without_counts
FROM croffle.ai_usage u
LEFT JOIN croffle.bot_records b ON b.id = u.bot_id
WHERE u.started_at >= now() - interval '14 days'
GROUP BY 1, b.id, b.name, u.kind, u.provider, u.model
ORDER BY 1 DESC, sum(u.cache_read_tokens) DESC NULLS LAST;
```

### Without Docker

Build both engine binaries with `cargo build -p croffle-engine --bins`.
Keep `croffle-channel` beside `croffle-engine`. `cargo run` alone can
start the engine without building the helper, but AI turns that need it
will fail. Installing the standalone `croffle` is not a substitute.

`cargo run -p croffle-engine` finds `codex` and `claude` through absolute
`PATH` entries of the engine's own environment; install them yourself
from the official sources. No CLI is needed to start. Profiles live under
`CROFFLE_AI_HOME` (must be an absolute path), else
`$XDG_DATA_HOME/croffle/ai`, else `$HOME/.local/share/croffle/ai`, else
`.croffle-ai` in the current directory. Nothing is created until an
account is first used. The engine refuses to run an account when that
directory or a profile is a symlink or readable by group or others, or
when its `work` directory is not empty.

### With Compose

[Build locally or supply one verified engine image](../README.md#quick-start).
The `engine` and `cli` services use the same image, selected by
`CROFFLE_ENGINE_IMAGE` (default `croffle-engine:local`). It contains the
installer, not the vendor CLIs. The one-shot `cli` container runs the
installer instead of the engine, with no engine credentials or AI profiles.
Only it can write the CLI volume. On first use it fetches each enabled
release, verifies it and checks compatibility.
It reuses matching installations on the named `cli` volume across
container replacements. A changed pin requires a matching verified
installation. Only enabled, current AI CLIs are exposed on the engine's
`PATH` through `/opt/croffle/cli/bin` on this read-only mount.
[Vault CLIs](security.md#external-vault-providers) install separately
under `/opt/croffle/cli/vault/bin` on the same volume.

`INSTALL_CODEX_CLI` and `INSTALL_CLAUDE_CLI` each default to `1`. Set
either to `0` in `.env` and run `up -d` to disable even a cached copy.
This does not sign out accounts. A failed download or check leaves that
provider unavailable; the other can still work and the engine can start.
A healthy engine or successful installer exit does not prove either CLI
is ready. [Read the installer logs and retry](../README.md#ai-engines-codex-and-claude-code)
without deleting volumes.

The Debian image includes a shell and download tools for installation.
In the production `engine` container, Compose hides them by mounting
empty, read-only, non-executable filesystems over `/usr/bin` and
`/usr/sbin` (also reached through `/bin` and `/sbin`). This restriction
does not apply to the image run directly or to development. `pnpm dev`
builds the `dev` target locally as `croffle-engine:dev` for both services
and keeps a separate CLI cache. Pass the same install flags in its
environment.

## Licensing

The Codex CLI is Apache-2.0 and bundles third-party components; Claude
Code is proprietary. croffle does not redistribute either. The installer
checks official Codex packages against pinned SHA-256 digests and Claude
Code against Anthropic's signed release manifest. Do not distribute the
populated volume or package it into an image. Provider terms remain the
operator's responsibility. The VM ships neither CLI and disables both
downloads at runtime; this alone does not isolate its network.

## Network and storage trade-offs

- **Outbound network is on by default.** The CLIs need the providers'
  APIs, so the engine has an outbound network in `deploy/compose.yaml`.
  That also lets the engine, and any CLI it runs, reach whatever the
  Docker host can reach, including your LAN and the host itself. Docker
  does not filter this; see [Restricting egress](#restricting-egress).
- **No egress.** For an engine without outbound access (then no AI
  account works, only node actions typed in chat, and no channel, push,
  or report endpoint), use the isolation
  override `deploy/compose.isolated.yaml`. It disables all CLI downloads,
  cached commands and automatic Vault readers and changes the egress network,
  so stop the stack first when switching either way (volumes are kept), and
  pass the file on every later command:

  ```sh
  docker compose --env-file .env -f deploy/compose.yaml down
  docker compose --env-file .env -f deploy/compose.yaml \
    -f deploy/compose.isolated.yaml up -d
  ```
- **The AI volume holds credentials.** The named volume `ai-profiles`
  (`croffle_ai-profiles` in Docker), mounted at `/var/lib/croffle/ai`,
  holds every account's login. Treat it like a password store: anyone who
  can read the volume or `docker cp` from the engine container can act as
  your accounts. croffle doesn't encrypt the CLIs' own login files.
  Back it up only where you would keep the accounts' passwords. The
  database holds account metadata, not those logins.
  `docker compose down -v` deletes the volume and with it
  every login. The same volume holds the MCP servers' OAuth sign-ins in
  `mcp-oauth/` ([ADR 0068](adr/0068-oauth-sign-in-for-mcp-servers.md),
  proposed) and the API keys of integrations in `integrations/`
  ([ADR 0070](adr/0070-optional-integration-providers.md)), and the
  secrets of [channel connections](channels.md) in `channels/`
  ([ADR 0076](adr/0076-channel-connections-owned-by-one-bot.md),
  proposed), and [Vault](security.md#vault-and-secure-forms) values,
  item references and provider credentials in `vault/`, all encrypted with
  the engine's secret key
  ([ADR 0078](adr/0078-one-engine-secret-key.md), proposed). Keep a copy
  of that key apart from the volume and its backups: a restored volume and
  database need it, and the engine does not start without it.
- **Isolation between accounts** is by directory and environment, not by
  user: all CLIs run as the engine's user, so a CLI that ignores its
  config directory could read another account's directory on the same
  volume. The engine never passes one account's directory to another
  account's process, and removing an account deletes its directory before
  its database row.

### Restricting egress

croffle does not filter outbound traffic inside the stack (that would need
a privileged proxy or sidecar). On a Linux host with Docker's iptables
integration you can reject the engine's traffic to private and link-local
ranges in Docker's `DOCKER-USER` chain. This is a recipe, not something
croffle sets up or has tested on your host.

First set `BLOCKED_NETS` yourself to the space-separated CIDR ranges the
engine must not reach: typically the three private ranges of RFC 1918,
the IPv4 link-local range of RFC 3927, the shared address space of
RFC 6598, and any other network of yours. The recipe stops if it is
unset:

```sh
: "${BLOCKED_NETS:?set BLOCKED_NETS to the CIDR ranges to block}"
subnet=$(docker network inspect croffle_egress --format '{{(index .IPAM.Config 0).Subnet}}')
for net in $BLOCKED_NETS; do
  sudo iptables -I DOCKER-USER -s "$subnet" -d "$net" -j REJECT
done
# Services on the Docker host itself go through INPUT, not DOCKER-USER.
sudo iptables -I INPUT -s "$subnet" -j REJECT
# Only if your DNS resolver is on the LAN (Docker's embedded DNS forwards
# queries from the container). Run these after the rules above: -I inserts
# at the top, so they then come before the rejects.
sudo iptables -I DOCKER-USER -s "$subnet" -d <DNS_IP> -p udp --dport 53 -j RETURN
sudo iptables -I DOCKER-USER -s "$subnet" -d <DNS_IP> -p tcp --dport 53 -j RETURN
```

Limits: the rules are not persistent, and the subnet can change whenever
the network is recreated (`down` then `up`), so apply them again after
every reboot or network recreation.
If the resolver runs on the Docker host itself, the `INPUT` rule blocks
it too; allow port 53 to that address in `INPUT` the same way. IPv6 is
not enabled on the network.

For the bots' default browser (`deploy/compose.browser.yaml`), run the same
recipe with the network `croffle_browser` instead. The engine reaches it
over a Unix socket, not that network, so no exception is needed.

## Upgrading an existing stack

**From an older installer:** Use `deploy/compose.yaml` and
`deploy/compose.cli.yaml` from the same revision as the new shared
engine image. Earlier images cannot run `install-cli.sh`. Remove any
separate installer image setting from `.env` and follow the
[local build or prebuilt instructions](../README.md#quick-start).
Keep the existing volumes; the CLI cache is separate from your logins.

**From before M6: the upgrade deletes imported AI credentials.** The migration
`0009_ai_profiles.sql` drops the `croffle.accounts` table, so every
account imported with the former `croffle-engine import` is gone and
cannot be restored by croffle; sign each account in again in the app
afterwards. `croffle-engine import`, `CROFFLE_ACCOUNT_KEY`, and
`CROFFLE_AI_RUNTIME_DIR` no longer exist (leftovers in `.env` are ignored;
delete them). `0010_settings.sql` moves the telemetry answer into the new
settings table and keeps it. `0011_channel_event.sql` denies every
still-pending `/say` or `/react` approval typed by a user before the
upgrade (`approval_denied` with `expired`); nothing is sent. Migrations
run when the engine starts and cannot be undone by croffle.

From the repository root, with the stack's `.env`:

```sh
dc() { docker compose --env-file .env -f deploy/compose.yaml "$@"; }
pg() { dc exec -T postgres sh -c 'export PGPASSWORD="$POSTGRES_PASSWORD"; exec "$@"' sh "$@"; }
# 1. Optional backup. It still contains the sealed credentials of the old
#    accounts table: keep it private, and delete it once you no longer need it.
pg pg_dump --username=postgres --dbname=croffle --format=custom > croffle-before-m6.dump
# 2. Update the checkout, then edit .env: delete CROFFLE_ACCOUNT_KEY and
#    compare the rest with .env.example (INSTALL_* now default to 1).
git pull --ff-only
# 3. Recreate the stack with a local build. Volumes stay.
#    The installer needs network on first start for enabled CLIs.
dc down
dc up -d --build
curl http://localhost:8080/healthz
```

The former `deploy/compose.egress.yaml` is gone because egress is now the
default: drop `-f deploy/compose.egress.yaml` from your commands, or the
command fails. On the first start after the upgrade the engine stores
the current `CROFFLE_AI` once as the default provider;
from then on the provider is chosen per bot in the app, and changing
`CROFFLE_AI` has no effect.

**Renamed encryption key.** If `.env` sets `CROFFLE_MCP_OAUTH_KEY`, stop
the stack, copy the database and volumes, and rename the variable to
`CROFFLE_SECRET_KEY` with exactly the same value before the first start of
the new version; [security.md](security.md#upgrade-from-croffle_mcp_oauth_key)
has the steps. An older version cannot read the files afterwards.

**Removal of Echo.** The migration `0013_ai_no_echo.sql` turns every
stored `echo` (the default and each bot's choice) into "not connected"
(`null`), without events and without changing who saved it. Such a bot
keeps no provider until one is chosen; it is never switched to other
accounts on its own. Delete `CROFFLE_AI=echo` from `.env` (or set it to
`codex` or `claude`, which a fresh database only uses once), or the
engine refuses to start.

**Ordered steps.** The migration `0018_ai_steps.sql` rewrites each bot's
saved choice into the steps of
[ADR 0034](adr/0034-ordered-account-and-model-steps.md) in place,
without events and without changing who saved it or when: the same
accounts in the same order, the old model on accounts of the old
provider and "Auto" on the others (the model they already ran with), a
bot that used every account of its provider as one "All … accounts"
step with its model, and "not connected" as an empty list. Accounts
removed earlier are dropped, and a list left empty is not connected.
Nothing is widened or cut: an order with more than 512 accounts (only
possible by writing to the database directly) stops the upgrade with an
error and changes nothing. Scripts that posted
`{provider, model, accounts}` to `POST /api/ai/settings` must send
`{bot_id, steps}` instead.

**Account for one chat.** A web app with the account and model button
([ADR 0040](adr/0040-account-and-model-for-this-chat.md)) talking to an
engine from before that change keeps a message for a picked account in
the message field instead of sending it, because that engine would
ignore the account and answer from the saved steps; "Default" and
messages without a picked account work as before. Update the engine to
send them. Nothing is migrated.

## Accounts and bots in the app

Everything here needs an active paired device. A sign-in prompt (link
and code) is shown only on the device that started it, is never stored,
and expires after 10 minutes. The decisions behind the chat flow are in
[ADR 0025](adr/0025-m7-ai-sign-in-from-chat.md) (proposed); models are
in [ADR 0029](adr/0029-per-conversation-model-choice.md), the
"not connected" state in [ADR 0030](adr/0030-remove-echo-provider.md),
the ordered account and model steps in
[ADR 0034](adr/0034-ordered-account-and-model-steps.md), and the guided
sign-in, the "Choose an account" step, and model lists from the CLIs in
[ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md), and
the account and model for one chat in
[ADR 0040](adr/0040-account-and-model-for-this-chat.md), in the chat
header on wide screens since
[ADR 0300](adr/0300-calm-floating-chat-layout.md), and the
button to Settings and the model for a new bot in
[ADR 0092](adr/0092-default-model-in-settings-and-for-a-new-bot.md), and
"Select model" in a chat in
[ADR 0137](adr/0137-select-a-bots-default-model-in-chat.md) and
[ADR 0147](adr/0147-one-model-list-and-a-guarded-default.md)
(all proposed).

### Signing in and the default model

1. **First run.** Choose "Create a bot" and name it. Signing in to an AI
   doesn't create a bot, and bots can't answer until you sign in. Open
   Settings → AI Accounts. While there is no account, "Sign in with
   ChatGPT (Codex)" and "Sign in with Claude" there create one named
   "ChatGPT 1" or "Claude 1" (the next free number; rename it later) and
   open the sign-in dialog; there is no form to fill.
2. **From a chat.** While no signed-in account can answer the bot, one
   small button stands where the model is shown otherwise: at the top right
   on wide screens, under the message field on phones. It appears once the
   accounts are loaded, and not
   while a fallback answers:
   - "Sign in to AI in Settings", while no account is signed in, opens AI
     Accounts;
   - "Select model", while one is, opens a dialog in the chat. It lists
     every signed-in account, oldest first, each with "Auto" and the models
     its CLI reports. Choose one and press "Set default". croffle never
     picks an account for you.

   "Set default" saves the bot's default for all its chats, not a choice
   for this one: the account and model become the first step of its "Model
   order", and steps already there stay behind it as fallbacks. An "All …
   accounts" step becomes one step per account, so accounts added later are
   not included. If that step had Fast mode on, these signed-out accounts
   keep their model and effort but lose Fast mode.

   If saving fails, or the engine does not answer within 12 seconds, the
   dialog says so and keeps your choice; press "Set default" again. Without
   an answer the choice may still have been saved; croffle never sends it
   again by itself. A bot that was set up or changed on another device
   meanwhile is not overwritten.

   In a group chat the button is for the one bot the message addresses, and
   sets that bot's default in the same way; a group chat has no model choice
   of its own
   ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md) item 10,
   [ADR 0137](adr/0137-select-a-bots-default-model-in-chat.md), both
   proposed).
3. **Sign in.** The dialog ("Sign in with Claude" or "Sign in with
   ChatGPT (Codex)") walks through four stages listed under "Sign-in
   steps": **Prepare** ("Creating the account…" or "Starting
   sign-in…"), **Sign in** ("Waiting for sign-in…"),
   **Verify** ("Verifying the connection…"),
   and **Done**
   ([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md),
   proposed). The current stage is marked, finished ones get a check,
   and a spinner with text shows while croffle waits (it holds still
   when the device asks for reduced motion). Verify stays on screen for
   at least about 600 ms even when the engine reports success at once;
   nothing is slowed down for it, and the link and code disappear as
   soon as the account is connected. Press "Open sign-in page" and sign
   in there. In a web browser this opens a new tab. A rebuilt native app
   opens the official page in your system's default browser
   ([ADR 0232](adr/0232-ai-sign-in-from-the-app-window.md), proposed).
   With an older app or if nothing opens, copy "Sign-in link" into
   your browser and keep the original dialog open. For
   ChatGPT (Codex), enter the "Code to enter" from the dialog on that
   page. For Claude, the page shows a code after you sign in: paste it
   into "Code from the sign-in page" and press "Submit code"; the dialog
   then stays at Verify until the engine reports the result. "Copy link"
   and "Copy code" appear only where the browser offers the clipboard
   (HTTPS or `localhost`); on a plain-HTTP LAN address (iOS Safari, for
   example) tap the link or the code to select it and copy it with your
   device's menu. The dialog asks the
   engine for progress on its own and ends with "Claude is connected" or
   "ChatGPT is connected"; press "Done". That step is the only
   confirmation: the chat
   adds no line of its own after a sign-in, whichever provider signed in
   and also for "Sign in <name> again", and neither the dialog nor the
   chat says that a bot now uses the account; the tooltip of the chat's
   model button names the account that answers, and so does its list
   (step 6).
4. **Cancel, retry, errors.** "Cancel sign-in" stops the CLI
   ("Stopping sign-in…", then "Sign-in cancelled."); a failure shows
   "Sign-in did not finish." with the reason, the stage it reached
   marked as stopped, and "Close" and "Try again". For an
   account that has never been signed in, the engine deletes its profile
   directory before it answers (also when a sign-in fails, expires, or
   its device is revoked; if a reply or check is still using the account
   after 30 s, the directory stays), and "Try again" starts over with the
   same account; closing the dialog before a successful sign-in then
   deletes the account the dialog created, so an abandoned one-tap
   sign-in leaves nothing behind. It deletes the account only when the
   engine confirmed that it never signed in (the sign-in ended as
   failed, for example on a cancel or a refused code, a later check
   found it signed out, or the start was refused). If that cannot be
   confirmed (the engine is unreachable or a check fails), the dialog
   keeps the account, says so ("… The new account was kept in
   Settings."), and closes on the next "Close" (for an existing account
   it shows only the reason); if deleting fails, it says "Could not
   delete the new account. Remove it in Settings." A "Cancel sign-in"
   the engine cannot confirm shows "The engine is unavailable right
   now."; the sign-in ends by itself after at most 10 minutes. If the
   sign-in
   had finished unseen, for example while the page slept, closing shows
   the success state and "Done" instead. An
   existing account signed in again ("Sign in" on its row) is never
   deleted and keeps its files if it was ever signed in (see the re-login note
   under [Settings](#settings--ai-accounts-and-bots)). If
   the sign-in finished just before the cancel reached the engine, it
   stays connected. "Sign-in failed. Try again." means the CLI's sign-in
   ended without success, a wrong Claude code included; "The sign-in tool
   is not available on this engine right now." means the engine cannot
   start that CLI. Check whether it is disabled or installation failed
   (see [With Compose](#with-compose)).
5. **Which AI answers afterwards.** On a fresh engine, the first
   successful sign-in also switches the default provider (`ai.default`)
   from "not connected" to the new account's provider, but only if
   nobody has chosen anything yet: no account on the engine was ever
   signed in before, the default is still the one the engine started
   with (not saved by a device), and the bot you signed in for (the open
   chat's bot, or the lead of the current draft) has no own AI choice (a
   model chosen in "New bot" and a former Echo choice, now not connected,
   count as one). Every
   device then receives a `settings_changed` event, and the chat's model
   button follows the new account. In every other case nothing
   changes on its own and the bot keeps its saved AI: choose the new
   account for the bot in Settings → Bots, or, once an account
   answers, for one chat with its model button. That
   first sign-in is the only
   chance: if it does not switch (because a choice existed, or the
   sign-in came from an API
   client that sent no bot), later sign-ins never do. "Check" and
   replies never switch anything (if they are the first to find an
   account signed in, they use up the chance), and an engine upgraded
   from M6 with an account already signed in never switches
   automatically.
6. **Choose the default.** A bot's default is its own "Model order" in
   Settings → Bots (step 5 [below](#settings--ai-accounts-and-bots));
   while nothing answers the bot, "Select model" in a chat sets its first
   step (step 2). There is no default model for the whole engine. The first signed-in
   account in that order answers, and the account and model button under
   the message field names it. That button changes one chat only (see
   [For this chat](#models-effort-and-fast-mode)); its account list also
   has "Add account" and "Sign in <account> again".
7. **A model for a new bot.** "New bot" shows "AI account" once an account
   is signed in. "Default", chosen at first, stores nothing: the bot
   follows the engine's default provider, or has no account yet while there
   is none. Choosing an account asks its CLI for a fresh list. Under
   "Model", choose "Auto", a listed model, or "Custom…" to enter an ID
   the CLI doesn't list. "Refresh models" asks again. These choices also
   apply when you import a bot. The account and model become the bot's
   only step. If the account signs out or a listed choice disappears,
   choose again before creating the bot. A custom ID is checked for
   [syntax](#models-effort-and-fast-mode), not availability. Set effort,
   Fast mode, and fallbacks in "Model order" afterwards.

### Settings → AI Accounts and Bots

Use AI Accounts to manage sign-ins and choose a bot under Bots to set
its models. Changes also show in the chat. Nothing here has
a "Save" button: a choice is stored as soon as it is made, a text field
when you press Enter or leave it
([ADR 0026](adr/0026-settings-window-and-autosave.md)).

1. **Add an account.** On "AI Accounts", "Add account" opens a "New
   account" form: choose the "Provider" (Codex or Claude Code), enter an
   "Account name" (1 to 48 letters, digits, spaces, `-`, `_`, `.`), and
   press "Add and sign in" ("Cancel" or Escape closes the form). That
   opens the same sign-in dialog as the chat, which creates the account;
   closing it before a successful sign-in deletes that new account
   again, as in the chat (step 4 above). With no account yet, the page
   also offers one-tap "Sign in with ChatGPT (Codex)" and "Sign in with
   Claude", with automatic names. Accounts are
   listed by provider; a signed-out one shows "Sign in <name>" on its
   row, which starts a sign-in for that existing account and never
   deletes it.
2. **Account actions.** "Actions for <name>" opens a short list with
   "Check <name>", "Sign in <name>" (unless it is already on the row),
   "Rename <name>", and "Remove <name>"; Escape closes it. A failed
   action is shown under the account's row with "Try again".
3. **Rename.** "Rename <name>" turns the name into a "New name" field
   (same rules), saved on Enter or when you leave it ("Renamed to
   <name>."); Escape keeps the old name, and an unchanged name sends
   nothing. An invalid name shows
   "Use 1 to 48 letters, digits, spaces, dots, - and _." and keeps the
   field open. Renaming works while the account is in use and changes
   nothing else.
4. **Check.** "Check <name>" asks the CLI again; the row shows "Signed
   in", "Signed out", or "Not checked", plus the account email when the
   CLI reports one (Claude Code on sign-in or check, Codex only after its
   first chat run; cleared on sign-out). A signed-out account is
   skipped.
5. **Choose per bot.** Settings → **Bot settings** lists your bots with the
   first account that answers each; choose one
   ([0400](adr/0400-choose-the-bot-first-and-quieter-settings.md)). Each bot has four tabs: "General"
   ("Model order", "Image generation" ([who makes its
   pictures](#image-generation)), "How often it asks back" (step 7), and "Automatic
   learning" (step 8)),
   "Access" (approvals and "Manage Croffle", step 6), "Channels" (what the
   bot may do on a Discord or Slack connection, step 6), and "Apps"
   (connected accounts, connected apps, and the app inbox). "All bots"
   returns to the list. Searching Settings for "Model order",
   "Image generation", "Approvals", "How often it asks back", or "Automatic learning" opens the
   open chat's bot (else the first) at that section, on its tab. "Model
   order" applies to that bot only and is tried top to bottom
   ([ADR 0034](adr/0034-ordered-account-and-model-steps.md) and
   [ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md),
   both proposed).
   There is no separate provider or default model: each model is a
   small, numbered card, the first "Primary" and the others "Fallback",
   so "Claude with one model, then Codex with Auto, then Claude with
   another model" is three cards. A card's top line holds its number,
   "Primary" or "Fallback", its account (on a phone in its own row
   below), and its actions:
   - the account is a quiet button ("Account 1: Work (Codex)") showing
     the account, its provider, and a small arrow; pressing it opens the
     accounts in a small floating popup just below it, from its left
     edge (above it when it does not fit below and there is more room
     above), one per line with the current one checked; the popup floats
     over the cards, so nothing on the page moves, stays within Settings
     even at 320 pixels, and scrolls a long list. Arrow Down and Arrow
     Up (wrapping), Home, and End move between the accounts without
     choosing one; choosing one closes it, Escape closes only the popup
     and returns to the button, and a press outside or Tab out of it
     closes it too;
   - the line below, starting at the same edge, holds "Model 1", a
     select with "Auto", the models that account's CLI reports, and
     "Custom…" ([models below](#models-effort-and-fast-mode)); the
     effort button, which names itself (for example "Auto effort" or
     "High effort", so it is not confused with a model that is also
     "Auto") and opens "Effort 1", a short floating list of "Auto" and
     the levels the CLI reports for that model, one per line with the
     current one checked; like the account popup it floats over the
     cards, so nothing on the page moves or grows, about 4 px above the
     button (below it when it does not fit above and there is more room
     below), within Settings and scrolled to the current level, with
     the same keys and ways to close; and, only for a model whose CLI
     reports it, the lightning "Fast mode 1" toggle.

   With more than one card, "Move 1 up" and "Move 1 down" and a drag
   handle reorder them (touch screens keep the arrows; small touch
   screens show no handle), and "Remove 1" removes one. **A bot always
   has at least one model:** the only saved card has no "Remove"
   button, also while a new card is being added. Each change is saved
   for that bot at once, and the page header shows "Saving…", then
   "Saved.". "Add model" (hidden while a new card is open) opens a new
   card at "Auto", scrolled into view with its account popup open and
   focus on "Choose an account"; it is saved
   once its account and model differ from every other card, so the same
   account may come back with another model but never twice with the
   same one (an identical card is refused with a message; a different
   effort or Fast mode does not make it different). Removing that
   unsaved card ("Remove N") cancels it. Changing a card's account to
   the other provider resets that card's model and effort to "Auto" and
   turns Fast mode off; another account of the same provider keeps the
   model but resets the effort to "Auto" and turns Fast mode off, since
   its list may differ; moving a card keeps all three. A new model or custom ID keeps the effort and
   Fast mode only when the account's list offers them for that model,
   else they return to "Auto" and off. Up to 512 models ("Up to 512
   models."). A bot
   that still follows every account of one provider shows a single card
   whose account reads "All Codex accounts" (or "All Claude Code
   accounts"), offered only while it is the only card; "Add model"
   first writes it out as one card per account of that provider,
   keeping its model, effort, and Fast mode, and while that provider has
   no account yet the page says so for that provider instead of
   dropping the card.
   **No account chosen yet.** A bot without an account yet (on an
   engine with no default provider before the first sign-in, a bot
   saved as "not connected" before this change, or a bot whose last
   account was removed)
   shows one permanent "Primary" card: "Account 1" reads "Choose an
   account" and offers every account, "Model 1" shows "Auto" and cannot
   be changed yet, and there is no "Effort", Fast mode, "Remove", move,
   or "Add model" (a new card shows the same two choices until its
   account is chosen); the section says "Choose an account to connect this
   bot.". Choosing an account binds the card to it, at "Auto". This
   card never answers on its own: until an account is chosen, the bot
   cannot reply, and croffle never picks another account for it. With
   no account on the engine at all, the page says "No accounts yet."
   and "Add one in AI Accounts." above that card.
   Fallbacks run only before a reply starts. Chat overrides change only
   the primary model, effort, and Fast mode. A
   custom model ID is saved on Enter or when you leave the field (or
   the page, or Settings); text it would refuse is explained under the
   field and never saved. A failed save shows a "Not
   saved: …" line at the top of the page with "Retry", keeping your
   values. If another device changes the model while you type, your
   text stays and is saved only when you press Enter ("Changed on
   another device. Press Enter to keep yours."). Searching Settings for
   "Model order" opens this list, on the open chat's bot (else the
   first bot), with its first account focused.
6. **Access and channels.** On the "Access" tab, "Approvals" sets when
   the bot asks before an action it is allowed to do
   ([ADR 0053](adr/0053-approval-settings-per-bot.md), proposed;
   reference in [security.md](security.md#approval-mode)). "Approval
   mode" sets all ten categories to Auto or Manual. Any mix, including
   the defaults, shows "Custom" ([ADR 0241](adr/0241-approval-mode-for-all-nine-categories.md),
   proposed). Directly below it is one Auto or
   Manual choice each for "Commands and files" (risky `/run`, `/read`,
   `/write`, `/job start`), "MCP tools" (every `/mcp call`, app accounts included, and
   listing the tools of a server entered as a command), "MCP setup" (adding
   MCP servers, choosing their bots, reading integration settings and
   renaming app accounts; see [which requests skip the card](documents.md#mcp-setup-without-a-card),
   [ADR 0140](adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
   proposed), "Croffle settings" (every other change with `/manage`;
   [ADR 0336](adr/0336-every-turn-has-the-same-abilities.md), proposed),
   "Computer use" (every `/computer` and `/browser`, including
   [protected profiles](security.md#protected-browser-profiles) where Auto
   lets the bot use existing sign-ins without asking),
   "Channel messages"
   (risky `/say`, `/react`), "SOUL changes", "Skills" (`/skill
   enable`, and sharing a skill with every bot with `promote` or a shared
   `create`; [ADR 0359](adr/0359-shared-skills.md), proposed; what you do
   [in the app](documents.md#manage-skills) never asks), "Schedules"
   (`/schedule create`, `upgrade`), and "Bot
   handoffs" (`/bots send`, `delegate`, and `/notify send` to another bot's
   chat). Each choice saves the bot's
   whole policy at once with `POST /api/ai/approvals`; a failed save is
   shown on the page with a retry, and other devices update on the
   `settings_changed` event. Approvals are independent of the model
   order. Without saved approval settings, all ten categories use Auto.
   A change applies to
   the bot's next action that could need approval, even later in a reply
   already running, and never decides a request already waiting.
   [Provider web search](#provider-web-search) is set at launch instead.
   "Manage Croffle", on the same tab, lets the bot look up and change
   croffle's own settings; it is on by default, and "Croffle settings" decides
   whether changes ask first
   ([documents.md](documents.md#agent-tool-manage)).
   What the bot is allowed to do on a Discord or Slack connection is
   separate from Auto and Manual. The "Channels" tab sets it for one
   connection at a time, with the same settings as the connection's
   **Bots** tab ([channels.md](channels.md#per-bot-tool-permissions)).
7. **How often it asks back** sets how often the bot asks you questions while
   it works ([ADR 0116](adr/0116-the-ai-asks-the-user-with-ask.md), proposed;
   reference in [documents.md](documents.md#how-often-a-bot-asks)):
   "Rarely", "Normally" (the default), or "Often". A change saves
   at once with `POST /api/ai/asking`, applies from the bot's next reply, and
   does not change its approvals. "Remembered answers" below it lists the
   preferences the bot saved from question cards in private direct chats. Each
   can be forgotten, or all of them, each time on a second press. The summaries
   in chat history stay.
8. **Automatic learning.** Below these, "Automatic learning" sets
   what the bot learns by itself, from its direct chats and from Discord
   ([ADR 0109](adr/0109-automatic-learning-on-by-default-and-set-per-bot.md)
   and [ADR 0144](adr/0144-discord-learning-without-account-linking.md),
   proposed; reference in [documents.md](documents.md#settings)): "Learn
   memories", "Learn skills", and, while that one is on, "Tool steps before
   a skill review" (3 to 100, saved on Enter or when you leave the field)
   and "Turn on new skills". Dream needs "Learn memories" and has its own
   switch, hour (0 to 23) and time zone. Defaults are all on, 03:00 UTC
   and 10 steps. "Use my local time" saves this device's current zone for
   the bot. Under [Ideas](documents.md#ideas), defer or dismiss a
   suggestion, or edit and confirm a recurring prompt or disabled draft.
   With "Turn on new skills" on, learned skills apply at once, even while the
   bot's "Skills" approval is Manual (proposed
   [ADR 0275](adr/0275-learned-and-imported-skills-on-by-default.md)). Turning
   "Learn skills" off hides the two fields and keeps their values. Each
   change saves with
   `POST /api/ai/learning` and applies at once. Reviews use the account and
   models of this bot's "Model order".
9. **Remove.** "Remove <name>" asks in the row "Remove <name>?"
   ("Remove account", or "Keep" and Escape)
   and then deletes the account's directory, then its row. Every step of
   every bot that names it is dropped (the other steps keep their order
   and settings), and a bot whose list becomes empty gets the "Choose an
   account" card above (it cannot answer until you choose one) rather
   than silently using every other account. The account also leaves the
   lists of [accounts for pictures](#image-generation). Removal is refused
   while the account is in use (a
   reply, check, or sign-in); try again once it is idle. If the directory
   cannot be deleted, the row stays so the files are not orphaned.

**Re-login note.** Starting a sign-in marks the account signed out
until the next check or reply, and while it runs "Check" answers that
the account is busy and replies skip it. croffle deletes nothing from an
account that was ever signed in, but the pinned Codex is believed to
clear an existing login as soon as a new device sign-in starts (not
observed in a run), so a cancelled or failed Codex re-login may leave
the account signed out; sign it in again.

### Models, effort, and Fast mode

croffle ships no list of models, effort levels, or Fast mode models
([ADR 0036](adr/0036-guided-sign-in-and-models-from-the-clis.md),
proposed). The app asks the signed-in account's CLI for its choices
through `POST /api/ai/models` (see
[security notes](security.md#implementation-boundaries)).

- **Where the lists come from.** For each signed-in account the engine
  asks its installed CLI through the CLI's own control protocol, with
  no prompt and no turn: Codex through its app-server's model list,
  Claude Code through the answer to its `initialize` request. It keeps
  what each model reports (its ID, name, effort levels, Fast mode, and
  whether it is the CLI's default) in memory per account for 10 minutes
  (15 seconds after a failure; a new sign-in of that account clears it)
  and never shares one account's list with another. A fresh request in
  "New bot" replaces that cached answer, including after a failure.
  A Claude Code model the CLI names only by its family ("Opus") is listed
  with the version of the model it runs ("Opus 5.6"), taken from what the CLI
  reports ([model lists](#protocols)); when the CLI
  reports no version, the name is shown as the CLI gives it. Asking takes at
  most 8 seconds. When the CLI is
  missing, the account is signed out, or the CLI does not answer, there
  is no list, never a made-up one: the pickers then still offer "Auto",
  keep every saved value, and "New bot" and Settings still take custom IDs.
  When an account is checked again, as a reply may do, the app keeps
  showing the list it has until the new answer, or its failure, replaces
  it; an account signed in as someone else starts without a list.
  What a CLI reports can change with its version, the provider, and the
  account's plan.
- **A model is missing.** In "New bot", choose the account and try
  "Refresh models". This asks the installed CLI again; it does not update
  the program or change the account's access. For example,
  [Anthropic requires Claude Code 2.1.354 or later for Sonnet and Opus 5.6](https://code.claude.com/docs/en/model-config#model-aliases).
  With [Compose](#with-compose), update the engine image and start the
  stack with its matching installer. Without Docker, update the CLI on
  the engine's `PATH`. If you know the exact model ID you can also enter
  it under "Custom…". A provider can still reject it when the bot runs.
- **Auto.** An empty model or effort is shown as "Auto": croffle passes
  none and the CLI uses its own default. croffle never sends `auto` and
  picks no model itself.
- **Model of a step (Settings → Bots → a bot → Model order).** "Model 1",
  "Model 2", … each offer "Auto", then the models that step's account
  reports (for an "All … accounts" step, those of the first signed-in
  account of that provider), then "Custom…", which shows "Custom model
  ID 1" (and so on) for any other ID the engine accepts (1 to 96
  characters: a letter or digit, then letters, digits, `.`, `_`, `:`,
  `-`). While the list loads the page shows "Loading models…" beside
  the select, and "Models unavailable." when there is none. A saved
  model the list does not contain stays selected, as custom with its
  ID. Each step's model is used for every device and every chat with
  the bot whenever that step answers. A listed model is what the CLI
  reported at that moment, not a promise that every turn can use it.
- **Effort of a step.** "Effort 1", "Effort 2", … are buttons (for
  example "Auto effort") that open a floating list of "Auto" and the
  levels the CLI reports for the chosen model (for "Auto", the levels of
  the model the CLI marks as its default; none when it marks none).
  "Auto" removes the saved effort. A saved level the list does not offer
  stays selected.
  The engine checks an effort only for its shape (a lowercase letter,
  then up to 31 lowercase letters, digits, `_`, or `-`) and refuses
  credential-shaped text, not against any fixed list. There is no
  custom effort field. A level the model turns down fails like an
  unknown model (below).
- **Fast mode.** The lightning toggle "Fast mode 1" (pressed while on)
  appears only for a named model whose CLI reports Fast mode, never
  for "Auto", and nothing turns it on by itself; choosing a model
  without it turns it off. Turning it on is saved only when the step's
  account (for an "All … accounts" step, the first signed-in account of
  that provider) is signed in and reports Fast mode for that model at
  that moment; otherwise, or when the list is unavailable, the save is
  refused. A Fast mode saved
  earlier stays saved, but before every attempt the engine checks the
  account's current list again: if the CLI does not report Fast mode
  for that model any more, or cannot be asked, that attempt runs at
  standard speed, without an error. **It costs more:** Claude
  Code charges it at higher per-token rates from usage credits, outside
  a subscription's included usage
  ([Claude Code fast mode](https://code.claude.com/docs/en/fast-mode)),
  and Codex Fast uses more of the plan's allowance or credits
  ([Codex speed](https://developers.openai.com/codex/speed)). croffle
  does not check whether the account's plan or organization allows it,
  and a saved Fast mode also applies when that step answers as a
  fallback.
- **For this chat (direct chats only).** A group chat has none of these
  controls and its bots answer with their saved model orders
  ([ADR 0085](adr/0085-lead-answers-and-may-bring-in-others.md),
  proposed). A direct chat has one
  quiet line of controls that never wraps, in a pill at the top right on
  wide screens ([ADR 0300](adr/0300-calm-floating-chat-layout.md), proposed)
  and directly under the message field on phones, once a signed-in account in the
  bot's order answers (the first one, possibly of a fallback step or an
  "All … accounts" step; never for the "Choose an account" step): the
  account and model button,
  "Effort for this chat", and, only while the CLI reports Fast mode for
  the model in use, "Fast mode for this chat" (a lightning toggle; never
  for "Auto", a model not in the list, or while the list first loads)
  ([ADR 0040](adr/0040-account-and-model-for-this-chat.md), proposed).
  The account and model button shows the model (for example "Auto") and a
  small chevron; screen readers hear "Account and
  model for this chat: <account> · <model>", and its tooltip names the
  account, its provider, and whether the choice is for this chat only.
  Pressing it opens "Accounts for this chat", headed "Account":
  "Default", which ends this chat's whole choice (effort and Fast mode
  included) and follows Settings again; each signed-in account as
  "<account> · <provider>" (for example "Work · Codex" or "Home · Claude
  Code"), the current one checked (by default the account that answers
  now: the first signed-in account in the bot's order); where relevant "Sign in <account>
  again" for a signed-out account; and "Add account" with "Add Claude
  account" and "Add ChatGPT (Codex) account", which open the usual
  sign-in dialog. Pressing an account changes nothing yet: the same
  popup shows "Models for <account>" with "Back to accounts", "Auto",
  the models that account's CLI reports, and a saved custom model where
  one applies, the current one checked ("Loading models…" while that
  account's list loads, and a note when it is unavailable, with "Auto"
  still available). Choosing a model applies it to this chat, closes
  the popup, and returns to the button; "Back to accounts" returns to
  the list, and Escape, a click elsewhere, or moving the focus away
  closes it without changing anything. Nothing here saves a setting or
  changes an account; custom IDs are set only in Settings. "Effort for
  this chat" is a button showing the current level; it opens a short
  list titled "Effort", below the pill on wide screens and directly above
  that button on phones (it may cover the
  message field while open, but never moves it), with "Default", which
  follows the saved effort of the step that answers, "Auto", and the
  levels the CLI reports for the model in use (for "Auto", those of the
  CLI's default model), the current one checked. Choosing a level, or
  Escape, closes it and returns to the button; a click elsewhere, or
  moving the focus away, closes it without taking the focus. Opening,
  closing, or changing any of these, a long model name, or Fast mode
  appearing never moves or resizes the message field, also on a narrow
  phone; the account and model popup, like the effort list, floats
  directly above its button. Changing only the effort or Fast mode keeps
  the saved model and account (when a later step answers because the
  first cannot, that change is sent for that account alone, as with a
  picked model, so it never lands on the unusable first step). A model
  picked on the account that
  answers by default keeps the saved effort where the model lists it
  (else "Auto"), an effort already picked for this chat where the model
  lists it, and the saved Fast mode only for the saved model where it is
  reported; a model picked on another account starts at "Auto" effort
  and without Fast mode, and nothing carries across accounts. Picking a
  model turns off a Fast mode picked for this chat. An account, model, or
  effort other than Default fills its control; the Fast mode lightning has
  no fill and is gray while off and amber while on, whether that is saved
  or picked for this chat. Any choice other than Default is announced
  to screen readers as "This chat only" (not shown as text, so the
  composer does not move), and is sent with each of your messages in
  that chat: it stays across sends, reconnects, and switching to another chat and
  back, and ends on a reload, on choosing Default again, when the
  account that answers by default or its provider changes, or when the
  picked account is removed or no longer of its provider (switching
  back does not restore it). A picked account that signs out keeps the
  choice: messages to it fail until you choose Default, sign it in
  again, or it is removed. A model without Fast mode clears a Fast
  choice, and nothing turns it back on. It
  lives only in this page's memory on this device: it is never saved as
  a setting, stored in the browser, written to an event, or logged, and
  other devices keep the saved steps. The bot's saved order, for everyone,
  changes only in Settings or, while nothing answers the bot, with "Select
  model".
- **A picked model runs on that account alone.** Any model chosen in
  the account and model popup, "Auto" included (and an effort or Fast
  mode changed while a fallback step answers), is sent with that
  account (`ChatModel.account_id`), its provider, and exactly its
  effort ("Auto" unless one is picked or kept) and Fast mode (off
  unless on). The engine then runs the message only on that account,
  never on the bot's saved steps, and never falls back: if the account
  was removed, belongs to another provider, is signing in or signed
  out, or the bot has no account chosen yet ("Choose an account"), the
  message fails without any other account answering, and a CLI error
  fails it too. An engine without this change would ignore the account
  and answer from the saved steps, so the app sends such a message only
  when the engine announces support (`Ready.chat_account_override`) and
  otherwise keeps it in the message field.
- **What the engine does with it.** Without a picked account (from this
  app, an effort or Fast mode alone; an older app may also send a
  model), a chat's choice replaces only step
  1's model, effort, or Fast mode, for that message's turn (for every
  account of an "All … accounts" step); every later step keeps its own,
  even one of the same provider, and a later step the choice makes
  identical to an earlier one (same account and model) is skipped. If
  the first step's provider changed meanwhile, or the bot is not
  connected, the choice is ignored and the saved steps are used. A
  Fast mode whose model does not offer it (for example after the saved
  model changed) runs at standard speed. A model or effort the account
  cannot use fails like any other CLI error before a reply starts: the
  engine moves to the next step ("Switched to …"), and the turn fails
  when none is left. How the real CLIs answer an unknown model, an
  effort a model does not take, or Fast mode on a plan without it, and
  whether a resumed session really changes model, effort, or speed, is
  unverified.

## Expected events

Every turn writes events to `croffle.events`, which every device receives:

| Kind | Text | When |
| --- | --- | --- |
| `user` | your message; empty for images or files without text (`image_count` and `file_count` are their numbers) | you send |
| `ai_started` | empty, the cursor of its `user` event for a follow-up, a group batch, or a group member brought in or asked by a reply, or of the event that started an automatic turn (`scheduled`, `check_back`, `bot_message`, `assignment`, `report`, `friend_result`, `notice`, or `job_done`) | the turn starts; its cursor identifies the turn |
| `job_done` | `Background command <id> succeeded`, `… failed`, `… was stopped`, or `… was lost` | a background command ended, its bot had not read that yet, and the user had not stopped it in the app; an automatic turn follows |
| `job_state` | JSON `{"id","state","started","ended"?,"name"?}`, times in Unix milliseconds; `state` is `running`, `stopping`, `succeeded`, `failed`, `stopped`, or `lost` | a background command runs, is being stopped, or ended (below) |
| `ai_fallback` | `codex:<id>` or `claude:<id>` | the engine starts the next step's account (a step skipped as signed out writes none) |
| `ai_delta` | a piece of the reply (≤ 16 KiB) | while the CLI writes |
| `ai_steered` | `<user cursor>:<offset>`: the steering message's `user` cursor and the reply's UTF-16 length at that point, counted like `ai_boundary` below | the CLI took a steering message into the running turn |
| `assistant_part` | a 16 KiB slice of the final reply | only for replies over 16 KiB |
| `assistant` | the last slice of the reply | the turn finished |
| `assistant_images` | the caption, or empty; `image_count` is the number of images, 1 to 6 | the bot showed images, during its reply; never the end of the turn, `assistant` still follows, empty when the answer was images alone ([0113](adr/0113-images-in-chat-in-both-directions.md), proposed) |
| `ai_cancelled` | empty | a device stopped the reply |
| `ai_failed` | empty or a code such as `limited`, `unauthorized`, `unavailable`, `interrupted`, `runaway` | the turn failed |

`assistant_part` events followed by the `assistant` event together are
exactly the full reply, committed at once. A turn ends with exactly one
of `assistant`, `ai_cancelled`, or `ai_failed`. `ai_failed` codes:
`unavailable` (the CLI crashed, broke the protocol, was idle for 2
minutes, or ran for 1 hour), `interrupted` (the engine process stopped,
crashed, or was killed during the turn; written when the next engine
starts, without running any tool call again,
[0048](adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md),
proposed; only [eligible work](adr/0419-engine-updates.md) starts again),
`unauthorized` (the bot is not connected, no signed-in account in the
order, or the device was
revoked), `limited` (every account rate limited or out of quota, or the
4 MiB reply budget was reached), `runaway` (it made
[too many tool calls](#limits) or repeated one failing call and did
not stop when told so, or repeated one failing command with nobody
waiting); `invalid`, `forbidden`, and `conflict`
are rare.

A chat message sent while an earlier one of the same conversation is
still unanswered is a follow-up: its `user` event is written at once,
and its turn,
after the earlier ones, starts with `ai_started` whose text is that
`user` event's cursor in decimal, with no second `user`. A follow-up
that a restart dropped, or whose device was revoked before its turn,
keeps its `user` event without a turn
([0037](adr/0037-send-during-a-reply-and-paged-history.md), proposed).

A follow-up may instead steer the running turn
([0065](adr/0065-steering-a-running-reply.md), proposed): a plain chat
message (no node action) sent over the WebSocket, directly behind a
running turn that answers a WebSocket message from the same still
active device, for exactly that one bot (in a group, one member alone,
never `@all` or several; without a mention, the lead), with the same
account and model choice (a group message has none), and before Stop.
Its `user` event is written at once as usual; one such
offer is open at a time. When the CLI takes it, the turn writes
`ai_steered` and goes on, with no second `ai_started`. When the CLI
refuses it or it never reaches the CLI, it is answered later as an
ordinary follow-up. When it was sent to the CLI but no clear answer
came back, it is not sent or answered again, the running turn goes
on, and the sending device gets `error` `unavailable`. Scheduled and
other automatic turns are never steered, and neither is a turn that
answers a connected app
([0098](adr/0098-connected-apps-chat-with-the-bot.md), proposed).

A schedule writes, without a `user` event, `reminder` (its text; no
turn) or, for a scheduled prompt, `scheduled` (its text) followed by
that turn's `ai_started`, with the approving device as actor
([0044](adr/0044-scheduled-reminders-and-prompts.md), proposed). Since
[0045](adr/0045-check-back-reminders-and-work-between-bots.md)
(proposed) a waking reminder writes `check_back` (its note) and work
between bots writes `bot_message` or `assignment` (the brief, in the
target's chat) and `report` (in the source chat), each followed by its
turn's `ai_started`, with the handoff's approving device as actor. The
text of bot work that starts once more after a restart begins with the line
`Resumed after a restart.`
([0304](adr/0304-resumed-and-nested-delegation.md), proposed). A
`reminder` comes only from a reminder created before migration `0025`.
The end of a background command that the bot has not read writes
`job_done`, then its turn's `ai_started`, with the device the command ran
for as actor ([0303](adr/0303-background-commands.md), proposed). One that the
user stopped in the app writes neither.

`job_state` ([0366](adr/0366-background-commands-in-the-app.md), proposed) lets
the app follow a background command without asking. The engine writes it in the
transaction that changes the command's row, once for each change: when the node
runs it, when it is being stopped, and when it ended, also when the bot has read
that. A start that failed for the bot writes none, and nothing is written in a
deleted chat. `ended` is there only for the last four states.
`name` is what the bot said the command is for. It is left out when the bot gave
none. The command, its node and its output are never in the event; the app
reads them with [`GET /api/jobs/{id}`](documents.md#get-apijobsid). The actor is
the device the command runs for, or the one that stopped it in the app; once the
first is revoked, the device of the turn that started the command.
A question to a friend's bot with
[`/friends`](documents.md#agent-tool-friends) writes `friend_question` in the
chat that asked, JSON `{"room","name","bot","shared"}` with the friend's and the
bot's name and whether others read along; the question itself is a post in the
chat with that bot. Once a private one is answered or its chat closes, `friend_result`
(who answered and the answer, quoted, after `> `) starts a turn in the chat that asked, with
the device that approved the question as actor. That text comes from another
person or their bot: the turn, and work it hands on, may read but not write
memory and documents.

A `job_state` is no message: it doesn't move the chat up, count as unread or
notify, and `/history`, compaction and learning leave it out.

A notice between chats
([0278](adr/0278-notices-between-chats.md), proposed) writes one event in
each chat, never a `user` event, in English:

| Kind | Chat | Text |
| --- | --- | --- |
| `notice` | target | `Notice from bot <name> (#<bot id>), chat "<title>" (#<chat id>):`, an empty line, and the text |
| `notice_sent` | source | `Notice to bot <name> (#<bot id>), chat "<title>" (#<chat id>):`, an empty line, and the text |

Each names the bot and chat at the other end. For a notice from a group the bot
is the member that sent it. `"<title>"` is a JSON string.
A chat without a title is `chat (#<chat id>)`. `notice_sent` is stored in one
transaction with the notice and stands for the whole call: without an
approval there is no `ai_tool` or `result`. A `notice` starts no turn, except
for a wake notice: its event is stored together with the `ai_started` that
names it.

croffle tool calls interleave with these:

| Kind | Text | When |
| --- | --- | --- |
| `ai_boundary` | the decimal UTF-16 length of the reply before the call | right before a call runs, after the text released so far is stored, when the reply has grown since the turn's last boundary |
| `ai_tool` | the exact command; for `/run` only `/shell <op>`, with `tests`, `build`, `lint`, `status`, `diff`, `search`, `list`, or `command` ([0088](adr/0088-shell-commands-kept-out-of-the-shared-log.md), proposed), and where known its [purpose and programs](#purpose-of-a-command) ([0285](adr/0285-purpose-and-programs-of-shell-commands.md), proposed); for JSON tools such as `/mcp`, `/memory`, and `/browser` only the operation, for these three and `/doc context` with a few [safe details](#details-in-a-tool-label) | any command in the default auto mode, or in manual mode one the classifier does not mark risky |
| `ai_tool` | `/images generate` | a [picture](#image-generation) is being made, by `/images` or by Codex itself; the app shows it as running until its outcome |
| `approval_requested` | the exact command | a risky command in manual mode; waits for a device |
| `approval_approved`, `approval_denied` | | the decision; `approval_denied` with `expired` when the turn ended first |
| `ask_requested` | the request's ID, 32 lowercase hex characters | the bot asks the user with `/ask` and waits ([0116](adr/0116-the-ai-asks-the-user-with-ask.md), proposed); the question itself is read with `GET /api/asking` |
| `ask_requested` with bot 0 | the same | the engine asks whether to pass a question on to a friend; it moves to another chat with another such event. What it asks and what became of it is in `cards` of `GET /api/asking` |
| `ask_resolved` | JSON `{"request_id","status","title","summary"}`; `status` is `answered`, `cancelled`, `expired`, or `interrupted`, `summary` is empty unless answered and never holds a file's content | the question closed, once for each `ask_requested`; `/ask` writes no `ai_tool`, `result`, or `error` |
| `result` | the node's output; for a `/run` logged as `/shell <op>` only `Command succeeded`, `Command failed`, or `Command finished` (no recognized exit status); for a `/computer` input to a window only `Window input done` or `error: action failed` ([0086](adr/0086-continue-work-in-the-same-window-and-tab.md), proposed); for JSON tools a fixed text such as `ok`, or `MCP tool failed` when an MCP tool reports a failure of its own | the command ran |
| `ai_screen` | `<ai_started cursor>:<node id>`, both decimal; for the default browser `<ai_started cursor>:browser`, for one on a node `<ai_started cursor>:<node id>:browser` | right after the task of a `/computer` input or screen observation, or of a `/browser` action, was written to that node's link or to the browser service, before its `result` or `error` ([0071](adr/0071-nodes-in-settings-and-a-floating-screen.md) and, for the browser, [0082](adr/0082-one-screen-for-computer-and-browser.md), both proposed) |
| `error` | a fault code; for `/images` also JSON, [below](#outcome-of-a-picture) | the command failed |

Calls of one turn may run at the same time, so their outcomes can come in
any order, and a `result` or `error` need not follow its own `ai_tool`
([0302](adr/0302-parallel-tool-calls.md), proposed). That of a call without
an approval names the event in `call_id`, that of an approved call has
`approval_id`. With both 0, as in older logs, it belongs to the call before
it. The app shows each step as running until its own outcome, and an outcome
whose step is not loaded shows nothing until that step is.

`/job` calls are logged as `/job start`, `/job list`, `/job read` or
`/job stop`, then `ok` or a fault code.

<a id="outcome-of-a-picture"></a>The outcome of `/images generate` is JSON
([0358](adr/0358-images-from-nodes-and-every-bot.md), proposed), with accounts by
their ID:

- `result` `{"account":3,"reduced":true,"passed":[{"account":1,"why":"limited"}]}`,
  stored together with the `assistant_images` event of the picture, which only an answer
  outside the app does not have. `reduced` is there only when the picture was made
  smaller, `passed` only when accounts were passed over.
- `error` `{"why":"refused","account":3}`, also with `passed`. `why` is one of the
  [reasons](#image-generation), and `account` is missing when none was tried.

`/images send` with a file from a node that cannot be shown ends with `error`
`{"why":"…"}`: `format` (no PNG or JPEG), `too_large`, `broken`, `no_file` or
`node_offline`. Any other failure of either is a plain fault code, for example when a
reference of a picture cannot be used. The prompt, the path, an address and what the
provider said are in none of them. If a reference needed an approval, its `result` `ok`
comes first, and `/images generate` follows as a step of its own.

`ai_screen` names the node the call went to, also when the command named
none, except for the default browser, which has no node; its `bot_id` is
the bot that acts, whose browser it is. Its actor
is the turn's device, or the device that approved the call, and its
`approval_id` is always 0. A call that is denied, expired, refused, or
has no available node writes none, nor does one whose turn was cancelled
or ended meanwhile, any other command, `/computer` typed in chat, or what
a user does in the live view. It is best effort: if it cannot be stored,
the call goes on and is not sent again. It holds nothing of the action
and does not say that it succeeded. The app does not show it; it opens
the floating screen on that computer or browser, only when it arrives
live.

The CLI gets the node's output, or only the fault code: `forbidden`
(denied, a named node that lacks the scope or that the bot may not use, or
`/say` and `/react`, which the AI cannot use), `unavailable`
(no node or node offline), `invalid` (malformed, or credential-shaped
command or output), `conflict` (the turn was cancelled or replaced), or
`unauthorized` (device revoked). A `/computer` or `/browser` action refused
because the turn must look first is logged as `ai_tool` and `error`
`conflict`, or, when its look grew too old while a Manual approval waited,
as `approval_approved` and `error` `conflict`. There the CLI gets text that
starts with `error: conflict. Nothing was sent.` and says what to look at
([0086](adr/0086-continue-work-in-the-same-window-and-tab.md), proposed).

`ai_boundary` counts everything the CLI wrote before the call,
including any end the secret guard still holds back. Before the call
the guard releases a held last word that is ordinary text and cannot
still be the start of a credential, so usually nothing is held; an
end that is credential-shaped or ambiguous stays held and is stored as
`ai_delta` only after the tool's events, but belongs before the call.
A call before any text, or right after another call, writes
no boundary, and offsets only grow. A call refused before anything is
logged (malformed or credential-shaped) can leave a boundary with no
tool event after it, so a boundary counts only where `ai_tool`, a bot's
`approval_requested`, `assistant_images`, or the `result` or `error` of a
call refused before it was logged follows it before the next boundary or the
turn's ending. An outcome with a `call_id` or `approval_id` never counts.
It holds no command, arguments, or
reply text, and the joined `assistant_part` and `assistant` texts are
unchanged. The app splits the final reply at these offsets to show the
text after a tool as a new message, each tool call as one line in plain
words in between, without the logged command
([0081](adr/0081-tool-steps-in-plain-words.md), proposed) but with the
service, tool, page, kind of memory, or site its label names and, when
opened, the time it took
([0100](adr/0100-safe-details-and-elapsed-time-of-tool-steps.md),
proposed), for a shell command its purpose or programs
([0285](adr/0285-purpose-and-programs-of-shell-commands.md),
proposed), and above every run of them, also of one, a line with their
number; the list of the calls,
memory steps included, stays closed until the user opens it
([0073](adr/0073-grouped-tool-steps.md),
[0096](adr/0096-tool-calls-always-counted-and-listed.md), and
[0108](adr/0108-tool-call-lists-closed-until-opened.md), proposed), and
the line looks failed only if the last of them failed
([0356](adr/0356-titles-first-table-copy-and-last-failure.md), proposed);
turns from before
the change are split at the visible `ai_delta` text instead
([0048](adr/0048-replies-split-at-tool-calls-and-compact-tool-steps.md),
proposed).

### Details in a tool label

An `ai_tool` text can end with one space and a compact JSON object
([0100](adr/0100-safe-details-and-elapsed-time-of-tool-steps.md),
proposed):

| Label | Fields |
| --- | --- |
| `/shell <op>` | `purpose`, `programs`, `more`, in this order; see [below](#purpose-of-a-command) ([0285](adr/0285-purpose-and-programs-of-shell-commands.md), proposed) |
| `/mcp tools` | `service`, `page` (from 1), or `continued` (`true`) instead of a page the engine cannot tell; with a `query` only `service` ([0111](adr/0111-find-service-tools-by-query-before-the-browser.md), proposed) |
| `/mcp call` | `service`, `tool` |
| `/mcp query` | `service`: whose held result is read; never the handle or the query ([0315](adr/0315-bounded-mcp-results-with-queries.md), proposed) |
| `/memory read`, `edit`, `link` | `scope`: `soul`, `user`, `memory`, or `thread` |
| `/doc context` | `scope`: always `context`; it marks a call whose success is logged as `ok`, which older ones without it are not |
| `/browser open`, `new_tab`, also `/browser@<node>` | `host`: a public name such as `example.com` or `www.example.com`; one with another subdomain is left out |
| `/web search`, `/web read` | `query`: checked search text, at most 200 UTF-8 bytes; `sources`: up to five distinct public host names from reported results or the read target |

A `/manage` request has no such object: its approval request, or its `ai_tool`
when [MCP setup](documents.md#mcp-setup-without-a-card) runs on Auto, is only
`/manage <op>`, with nothing about the request itself
([0104](adr/0104-the-ai-manages-croffle-itself.md), proposed).

For example `/mcp tools {"service":"Gmail","page":2}` or
`/web search {"query":"solar eclipse dates","sources":["example.com"]}`.
Every field is optional: one that is unknown or refused by its check is
left out. With none, only the label remains. Apart from the checked web
query, and from what the bot itself writes in a purpose, the object excludes
arguments. It omits answers, IDs and account names, and never includes a whole
address; what the checks do and do not catch is in
[security.md](security.md#tool-details-in-the-shared-log).

The app takes the time of a call from the `created_at_ms` of its `ai_tool`
and of its `result` or `error`. That is the time between the two entries,
waiting included, not a measurement of the service. It shows none for
events without a time, for calls that waited for an approval, and where it
cannot tell which outcome belongs to the call. `/web` steps show no elapsed
time: the engine records both events together on the CLI's completion
report, not when the search or read began.

#### Purpose of a command

The agent can put a comment line above a `/run` to say what it is for
([0285](adr/0285-purpose-and-programs-of-shell-commands.md), proposed; not
tried with a real AI model):

```text
/run@3 # Install the web dependencies
cd web && pnpm install
```

The line counts only in the agent's own `/run` or `/run@<id>`, if the command
text starts with `# `, has a line break, and something that is not blank
follows. Otherwise nothing is removed, as with `#!/bin/sh`. The secret guard
checks the whole action; then the engine removes the line before it classifies
the command, asks for an approval, or sends it to the node. Without an
approval this is logged as:

```text
/shell command {"purpose":"Install the web dependencies","programs":["pnpm install"]}
```

| Field | Value |
| --- | --- |
| `purpose` | the comment, trimmed, 1 to 240 UTF-8 bytes on one line; a longer one is cut and ends in `…`. Left out whole if it holds a control, format, or hidden character, `://`, something like an email address, 64 hex digits in a row, or an opaque run of 24 or more characters mixing upper case, lower case, and digits |
| `programs` | 1 to 4 different names in order of first appearance, such as `git commit` or `docker compose up`, each at most 40 bytes and from a fixed table in the engine, never copied from the command |
| `more` | only `true`, and only with `programs`: a part of the command is not named, because its program is unknown or there are more than four |

A command that waits for an approval gets none of these; its card shows the
command without the comment line. The purpose is what the bot claims, not
proof of what ran ([security.md](security.md#shell-commands-of-the-agent)).

## Real sign-in start check (script)

`scripts/check-ai-login.mjs` checks that the real sign-in *starts* with
the pinned CLIs, without signing anything in. It is not part of
`pnpm quality`: it needs Linux, rootful Docker with BuildKit, Node 24,
the PostgreSQL server binaries (found like the quality runner's, or
set `PG_BINDIR`), and network access (the installer downloads and
verifies the pinned CLIs, and the Codex sign-in asks OpenAI for a
device code). Run it from the repository root as your normal user; it
takes a few minutes with a warm build cache and longer from a cold one:

```sh
node scripts/check-ai-login.mjs   # build the engine image from this checkout
# Or use an existing local engine image:
node scripts/check-ai-login.mjs --image croffle-engine:local
```

With `--image` the script checks the specified image, not necessarily
the current source. Otherwise it builds `deploy/engine.Dockerfile` and
removes the temporary local tag at the end unless you pass `--keep-image`.
It uses the same image for the installer and engine containers, installing
and checking both CLIs on a fresh Docker volume before login.
That volume is disposable even with `--keep-image`. The script does not
read `.env` or reuse the Compose stack. It uses a throwaway PostgreSQL
cluster on a Unix socket only, a temporary AI home and a read-only engine
container without capabilities, published on `127.0.0.1` only.

It pairs two devices, creates a test bot and the accounts "Claude 1"
(Claude Code) and "ChatGPT 1" (Codex), and for each starts the sign-in
through `POST /api/ai/login` (with the test bot), waits up to 60 s for the
prompt, and checks the link (an `https` page on one of the allowlisted
hosts and paths, without user information, port, or fragment) and, for
Codex, the device code's shape (Claude shows none); that the AI home and
the new profile directory are `0700` directories owned by the engine
user, the profile with a 32-character hexadecimal name; that the second
device can neither read nor take over the prompt; that `cancel` answers
without link or code and the directory is already gone (or empty) when
it answers, while the account stays listed and not signed in; and that
a second start and cancel work the same way. Then it
checks that the test bot, created with an empty `CROFFLE_AI`, still
has exactly the unbound Auto step and nothing else, with no
`settings_changed`
event, and scans the database dump, the engine's output, the PostgreSQL
log, and the AI home's file names for every link, link query, and code
that was shown, the pairing token, the device keys, and
credential-shaped text (vendor key and token formats, JWTs, OAuth
parameter names, `Bearer` values, sign-in links). The engine container
runs as your user rather than the image's UID 65532, so the bind-mounted
directories need no ownership change. Links,
codes, tokens, and CLI output stay in memory and are never printed;
findings are reported as counts and labels. Exit status `0` means every
check passed, `1` a failed check, `2` a usage error.

**Result (2026-12-20, reported by the maintainer's run on the M7 image
built at the time):** passed for both CLIs, first start and retry:
Claude Code showed its `claude.ai` link with one opaque value and Codex
its device page and code; the profile directories were `0700`; the
second device was refused; `cancel` had removed the directory when it
answered; the database (events included), engine output, PostgreSQL
log, and profile file names held none of the shown values or
credential-shaped text; and the default bot stayed on Echo. No sign-in
was completed and no model was asked. Run it again after any change to
the pinned versions or the login code. That run predates the removal
of Echo and first-run downloads. It does not verify the current script
or first-run installation.

What it does not show: that a sign-in completes, that Claude's pasted
code is accepted, what the signed-in status reports, or anything about
replies. Those need the manual check below.

## Manual real-CLI check

Run this once per provider with a real account to replace "unverified"
with an observation. It uses only your own machine and accounts; do not
share the output of `docker compose config`, the volume, or the
sign-in link.

1. Build and start the stack (see the [README](../README.md#quick-start)):

   ```sh
   dc() { docker compose --env-file .env -f deploy/compose.yaml "$@"; }
   dc up -d --build
   dc logs cli
   dc exec engine croffle-engine pair device
   ```

   Confirm both CLIs are available in the installer log. Open the printed
   link in a browser on the same machine. On a fresh
   engine, choose a username and display name to finish owner setup and
   pair the browser within five minutes.
2. On a fresh database, choose "Create a bot" and name it. In the
   draft that opens, expect "Sign in to AI in
   Settings" at the top right (on a phone under the message field);
   sending `hello` should end in a failed reply, not an
   echo. Press that button, then "Sign in with ChatGPT (Codex)" on "AI
   Accounts", and sign in (the link should be
   `https://auth.openai.com/codex/device`
   with a one-time code). Expect "ChatGPT is connected" and "Done", no
   new line in the chat afterwards, and, with Settings closed, the model
   button "Auto" in its place, with "ChatGPT 1" in its tooltip. Then open
   that button, press "Add
   account" and "Add Claude account", and sign in (a `claude.ai` link,
   then paste the code the page shows into "Code from the sign-in
   page"). Expect "Claude is
   connected", again no line in the chat, and "ChatGPT 1" still the account
   checked in that button's list, because the first sign-in already
   happened. In **Settings → AI Accounts** rename the
   accounts to `codex-1` and `claude-1`, expect both rows to show "Signed
   in", and check that the link and code appear only on this device.
   Also start a third sign-in, press "Cancel sign-in", then close the
   dialog, and expect that account to disappear.
3. In **Settings → Bots**, choose the bot and under "Model order" make
   `codex-1` with "Auto" the only step (saved at once). Send `Reply with
   the word ready.` in chat.
   Expect "Replying" and
   live text, then one final message.
4. Send a long request, for example `Count from 1 to 300, one number per
   line.`, and press "Stop" while it streams. Expect "Reply stopped by
   you".
5. Send `What word did you reply with first?` to check that the session
   is resumed. Then write down which models, levels, and Fast
   mode "Model 1" and "Effort 1" offer in Settings and whether "Loading
   models…" ends in a list or "Models unavailable." (the CLI's own
   answer; nothing in croffle's list is fixed). Then open the chat's
   model button, choose the account, then a
   listed model (expect the button to show that model, and its tooltip the
   account), send another message, and write down whether it
   is answered or fails (a picked model never falls back); Settings must
   still show the saved "Model 1". Choose "Default" again. Then pick
   a level under "Effort for this chat", send a message, and write down
   the outcome the same way. Only if you accept the extra cost (see
   [Fast mode](#models-effort-and-fast-mode)), pick a model for which
   the CLI reports Fast mode, turn on "Fast mode for this chat", send one short message,
   and write down whether it is answered, falls back, or fails.
6. Repeat 3 to 5 with `claude-1` as the only step. In "New bot", choose
   that account and compare the list before and after "Refresh models".
   Check that any model shown only as the CLI's resolved default can be
   chosen by name. Try "Custom…" with a full model ID your account can
   use, then check that the new bot's "Model 1" shows that ID.
7. Fallback: add a Codex account `codex-2`, press "Cancel sign-in" so it
   stays signed out, and save the steps `codex-2` (Auto), `claude-1`
   (one listed model), `claude-1` (another). Send a message and expect a
   "Switched to …" line for Claude (`ai_fallback` with `claude:<id>`) and a
   reply from Claude Code; write down which model answered if the reply says.
   A real rate limit or exhausted quota cannot be forced, so the step
   from one model to the next on the same account stays unverified unless one
   happens.
8. With a paired node that has the `shell` scope (see the
   [README](../README.md#self-hosted-nodes)), ask `Use the croffle tool to
   run "ls" on the node.` and expect an `ai_tool` that starts with
   `/shell list` (a purpose and `"programs":["ls"]` can follow) and `result`
   `Command succeeded`, with the file names only in the reply, then ask for
   a risky one, for example `Use the croffle tool to run "rm -rf
   /tmp/croffle-check" on the node.`: in the default auto mode expect
   `ai_tool` and `result` with no approval; then set the bot's
   "Commands and files" approval to Manual in **Settings → Bots → the bot →
   Access** (no restart), ask again, and expect an approval request
   instead of a run; deny it and expect `approval_denied`.
9. Optional, with a linked channel (see the
   [README](../README.md#channels-and-telemetry-optional-mock-tested-only)):
   send a message in the room, then ask the bot `What was the last
   message in the Slack room?` and `Post "croffle check" to the Slack
   room.` Expect `ai_tool` and `result` events, the post in the room,
   and no event repeating the `/recent` output. Also type `/say slack
   hello` in the app yourself and expect it to reach the bot as plain
   text, not to be posted.
10. Inspect the events and confirm that the database holds no
    credential:

    ```sh
    pg() { dc exec -T postgres sh -c 'export PGPASSWORD="$POSTGRES_PASSWORD"; exec "$@"' sh "$@"; }
    pg psql --username=postgres --dbname=croffle --command="SELECT cursor, kind, bot_id, session_id, octet_length(text) AS bytes FROM croffle.events ORDER BY cursor DESC LIMIT 40"
    pg psql --username=postgres --dbname=croffle --command="SELECT id, provider, label, status, account_label, last_check FROM croffle.ai_accounts"
    pg psql --username=postgres --dbname=croffle --command="SELECT key, value FROM croffle.settings"
    pg pg_dump --username=postgres --dbname=croffle | grep -cE 'sk-ant-|eyJ[A-Za-z0-9_-]{20,}\.|refresh_token|access_token|id_token'
    ```

    Expect the event kinds from the tables above, `codex-1` and
    `claude-1` `signed_in` and `codex-2` `signed_out`, the bot's steps
    under `bot.<id>.ai`, and a count of `0`.
11. List the directories on the AI volume without extracting anything
    (production Compose hides the shell in `engine`). Expect one `0700` directory with a
    32-character hexadecimal name per account, owned by `65532`, plus
    `work`. The tar stream contains the credentials: only list it, never
    save or extract it.

    ```sh
    dc cp engine:/var/lib/croffle/ai - | tar -tvf - | grep -E '^d'
    ```

12. Save the bot with only `codex-1` again, remove `codex-2` in the
    app, and repeat step 11: its directory is gone.
13. Optional, **uses quota**: in a private chat on each account, finish
    seven short exchanges, including a correction in the last one.
    Open `/context`, request `/compact` and check the reported result.
    Record the method and any missing readings, not a guessed percentage.
    Ask about the correction twice. Check that the original history
    remains, neither command appears as a message, and only the two
    new questions get replies. A correct answer alone does not prove
    that the provider used its cache or compacted natively.

Write down what you saw, including anything that differs from this
page; failures of the real CLIs are findings to report, not to hide.
