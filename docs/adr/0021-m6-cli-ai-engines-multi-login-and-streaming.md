# 0021 — M6 AI engines: CLI login, multiple accounts, streaming, and default egress

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note (2026-12-27): [0227](0227-first-run-ai-clis.md) (proposed)
  supersedes item 1's build-time default and resolves the timing
  question below. The owner chose first-run downloads without
  redistribution. The verification requirements stand.
- Amended in part by [0199](0199-provider-web-search.md) (proposed):
  item 10's disabled web tools have an exception for provider search
  and source reading in eligible app chats.
- Extended by [0302](0302-parallel-tool-calls.md) (proposed): the tool
  calls of item 11 may overlap within one reply.
- Note: on 2026-12-20 the project owner tested the M2 AI design in the
  running Compose stack, rejected it, and directed the following
  (summarized; owner-directed, not drafted defaults):
  - the Codex CLI and the Claude Code CLI are present by default, either
    installed at image build or downloaded at first run; licensing stays
    clean because croffle does not redistribute them (item 1);
  - the engine has outbound network access by default, not as an opt-in
    (item 2);
  - credentials are not imported: login and every exchange with a vendor
    go through the vendor's CLI, which keeps its own login (items 3, 5,
    and 10);
  - replies stream, with sessions resumed across turns, instead of one
    bounded one-shot run (items 8 and 9);
  - the provider is stored in the database and changeable at runtime,
    per bot, with account fallback (items 4 and 6);
  - hard rule: no token, OAuth credential, `auth.json` content, API key,
    or other secret value is ever stored in PostgreSQL, in any column,
    event, or log; the database holds metadata only, and the sealed
    `croffle.accounts` table and `CROFFLE_ACCOUNT_KEY` are removed
    (items 3 and 4);
  - any number of accounts per provider, each an independent CLI
    profile directory, an ordered per-bot fallback list across accounts
    and providers, a recorded event on each fallback, and removal that
    leaves no credential files behind (items 3, 6, and 7);
  - single-value and small settings live in one key/value settings
    table, not a table each (item 4).
- Note (2026-12-20, later the same day): the owner directed that channel
  actions are commands for the AI agent, not the user. The proposed
  [0023](0023-agent-channel-tools.md) supersedes item 11's "channel
  commands ... are not reachable": `/say`, `/react`, and `/recent` are
  reachable through the same `croffle` tool and a `croffle channel`
  helper command, under the same turn checks and approvals; node
  actions, the classifier, and approvals are unchanged.
- Correction (2026-12-20): items 10 and 11 first said that Codex runs
  with its optional features, including code mode and sub-agents,
  disabled by flag. That was wrong for the pinned Codex 0.179.0: it
  offers dynamic tools only inside its code-mode `exec` tool, so the
  `--disable code_mode_host` flag the first M6 code passed made
  `croffle` unreachable, and `--disable multi_agent` does not remove
  its sub-agent tools (the thread config `agents.enabled=false` does).
  Items 10 and 11 and the Consequences are corrected below; this is a
  fix of implementation details, not a new decision (question 35).
- Note (2026-12-20, M7): the proposed
  [0025](0025-m7-ai-sign-in-from-chat.md) amends items 4, 5, and 7. The
  owner directed that the first successful sign-in switches `ai.default`
  from Echo when nothing was chosen, so the engine itself may write
  `ai.default` once; `start` takes an optional `bot_id`; an unsuccessful
  new sign-in erases its profile directory; and the Claude Code link
  allowlist adds the `claude.ai/oauth/authorize` form the pinned version
  prints, which this ADR's list missed, so the M6 Claude login could not
  show a link with the real CLI.
- Note (2026-12-24): the proposed
  [0156](0156-stop-replies-that-run-away-with-tool-calls.md) adds limits on
  the tool calls of one turn to those on its time, silence, and size.
- Note (2026-12-20, later): the proposed
  [0029](0029-per-conversation-model-choice.md) amends item 6: the saved
  model is the bot's default ("Auto" when empty), and a message may carry
  a model for its own turn only. The proposed
  [0030](0030-remove-echo-provider.md), following the owner's request to
  remove Echo, amends items 4, 6, and 7: the providers are `codex` and
  `claude`, a bot without one is stored as `null` ("not connected"),
  `CROFFLE_AI` may be unset, and an emptied explicit order leaves the
  bot not connected instead of on `echo`. The text below is unchanged.
- Note (2026-12-20, later): the proposed
  [0034](0034-ordered-account-and-model-steps.md), after the owner asked
  to register models in order, amends items 4, 6, and 7: `bot.<id>.ai`
  is `{"steps":[…]}`, an ordered list of one account and one model per
  step, with no bot-wide provider or model, and an account removal drops
  that account's steps. The text below is unchanged.
- Note (2026-12-20): the proposed
  [0037](0037-send-during-a-reply-and-paged-history.md) amends item 9's
  one turn per session for messages sent over the WebSocket: a send
  while a reply runs is queued in memory and answered later, in order,
  instead of refused with `conflict`; and item 8's empty `ai_started`
  text, which for such a queued message is the cursor of its earlier
  `user` event. The text below is unchanged.
- Note (2026-12-20, later): the proposed
  [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md)
  amends item 8: before a tool call's events, and after the text
  released so far is stored, a turn may append `ai_boundary`, whose text
  is the decimal UTF-16 length of the reply before that call, so the app
  can show the text after a tool as a new message. `assistant_part` and
  `assistant` are unchanged. It also amends item 9: at startup a turn
  left open by an earlier engine process fails with `interrupted`
  instead of `unavailable`. The text below is unchanged.
- Note (2026-12-20, later): item 12's CLI text release up to whitespace
  now also releases, right before a tool call, a held last word that is
  ordinary text and cannot still begin a credential (see the note in
  [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md));
  a credential-shaped or ambiguous end stays held. The text below is
  unchanged.
- These directions do not accept this ADR as a whole. Everything not
  marked owner-directed above is an implementation default drafted for
  M6, and every statement about a real Codex or Claude Code CLI is
  unverified (see Consequences).
- Amended in part by:
  [0065](0065-steering-a-running-reply.md) (proposed; the user asked on
  2026-12-20 that a message sent during a reply steer it), only item 8:
  a turn's events may also hold `ai_steered`, marking where the CLI took
  a further user message into the running turn. The turn still ends
  with exactly one ending, and the rest of item 8 stands.

## Context

M2 ([0016](0016-m2-core-pairing-events-chat-approvals.md) item 8) ran a
vendor CLI once per prompt: credentials imported with `croffle-engine
import`, sealed in PostgreSQL under `CROFFLE_ACCOUNT_KEY`, unsealed into a
RAM-backed directory for one run, at most 16 KiB of output within 180
seconds, tools off, replies streamed only to the sending socket as
unstored `Delta` frames, the CLIs only in a private opt-in build, and no
network for the engine without `deploy/compose.egress.yaml`. One
`CROFFLE_AI` value chose the adapter for the whole engine.

The owner rejected that design (see the note above). OpenMausBot is the
methodology reference only, not a code source: its Claude path keeps a
streaming CLI session with partial messages and resumes it; its Codex
path speaks `codex app-server` (JSON-RPC over stdio); login runs through
each CLI with the browser launch suppressed and the sign-in URL or code
shown in the app; each account is its own CLI configuration directory;
provider, model, and account order are stored per bot. croffle does not
use the proprietary Claude Agent SDK from the Rust engine; it speaks the
CLIs' documented stdio formats directly.

This ADR supersedes, for AI accounts, CLI runs, and egress:

- the 2026-12-19 refinement of [0002](0002-engine-runtime.md) (sealed
  credentials in PostgreSQL, opt-in CLI build); M6 returns to the
  original 0002 points: CLIs inside the engine image, their auth state
  on a volume, not bundled in anything croffle publishes, multiple
  accounts with fallback, and per-bot accounts;
- [0016](0016-m2-core-pairing-events-chat-approvals.md) item 8
  entirely, item 3's `croffle-engine import`, item 4's "token deltas are
  not stored", and item 5's `Delta` frames;
- [0018](0018-m4-app-client-shell-and-device-credentials.md) item 3's
  reply accumulated from `Delta` frames;
- [0019](0019-m5-channels-hosted-push-and-telemetry.md) item 1's
  "network access in Compose needs `deploy/compose.egress.yaml`", item
  7's telemetry table, and the storage (not the environment variables)
  of item 5's plain channel options;
- the M3 rejection of CLIs in the VM image
  ([0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md))
  stays: the VM bundle still disables both CLIs.

## Decision

Defaults for M6 until the owner accepts or replaces them, except where
marked owner-directed.

1. **CLIs installed at build by default (owner-directed: present by
   default, not redistributed).** `INSTALL_CODEX_CLI` and
   `INSTALL_CLAUDE_CLI` default to `1` in the Dockerfile and Compose. The
   build downloads pinned official releases on the operator's own
   machine and verifies them as in M2: Codex against a SHA-256 pinned per
   architecture, Claude Code against its release manifest, whose
   signature is checked against Anthropic's pinned key fingerprint, and
   the SHA-256 listed there. The resulting image holds third-party
   software (Codex: Apache-2.0 with bundled third-party components;
   Claude Code: proprietary) and is never pushed, published, or shared;
   the Compose file, the README, and this ADR say so. The VM image build
   passes `0` for both explicitly, so its bundle carries neither CLI.
   Build-time install was chosen over first-run download as the default
   because the result is verified once, before the engine runs, and the
   engine needs no write access to install software; first-run download
   remains an alternative for the owner to choose (recorded as a
   question, not decided here). The engine starts without either CLI;
   only a run or login with that provider needs it, found on the
   engine's fixed `PATH` and run by absolute path.
2. **Default egress (owner-directed).** The engine joins an outbound
   `egress` network in `deploy/compose.yaml`; the separate
   `deploy/compose.egress.yaml` is deleted. The optional override
   `deploy/compose.isolated.yaml` makes that network internal for
   operators who want no egress; then only `echo` works and enabled
   integrations keep failing to connect. Nothing in the stack filters
   egress: the engine and the CLIs can reach the host's LAN and any
   internet host. Blocking private, link-local, and shared address
   ranges is documented as an operator-applied host firewall rule
   ([security.md](../security.md#m6-engine-egress)), not built in,
   because an in-stack filter needs a privileged container.
3. **CLI-owned credentials in profile directories (owner-directed: no
   import, no tokens in the database).** `croffle-engine import`,
   `CROFFLE_ACCOUNT_KEY`, `CROFFLE_AI_RUNTIME_DIR`, the sealing code,
   and the RAM-backed run directory are removed, and migration `0009`
   drops `croffle.accounts` with every sealed credential (an upgraded
   engine needs a fresh login per account). Each AI account is one
   profile directory under the AI home (`CROFFLE_AI_HOME`; in Compose
   `/var/lib/croffle/ai` on the named volume `ai-profiles`, owned by the
   engine user, mode `0700`). Its name is 32 random lowercase hex characters,
   generated by the engine and never derived from input; the directory
   is `0700`, and symbolic links and foreign or wider-permission entries
   are refused. The CLI writes its own login there (Codex `CODEX_HOME`,
   Claude Code `CLAUDE_CONFIG_DIR`); the engine never reads, copies,
   logs, or stores those files. Every spawned CLI gets a cleared
   environment: a minimal `PATH`, `HOME` and the provider variable
   pointing into that account's profile only, `TMPDIR` inside it,
   `BROWSER=true` (no browser is opened), and `NO_COLOR=1`; an empty
   read-only working directory outside every profile; stdin and stdout
   piped and stderr discarded. Each CLI starts as a process-group leader,
   and the whole group is killed when its run, check, or login ends or
   is dropped. Without `CROFFLE_AI_HOME` the engine uses a per-user data
   directory, and with `echo` it creates no directory at all until an
   account is used.
4. **Metadata-only accounts and one settings table (owner-directed).**
   Table `croffle.ai_accounts` (migration `0009`) holds per account only
   the provider (`codex` or `claude`), a label (1 to 48 letters, digits,
   spaces, `-`, `_`, `.`), the profile directory name, a status
   (`unknown`, `signed_in`, `signed_out`), the time of the last check,
   and an optional account label (the e-mail or user name the CLI
   reports, kept only while signed in and when it is plain text that
   passes the secret guard). `croffle.ai_sessions` maps each chat
   session and account to the CLI's remote session ID (a UUID, one per
   session and account, never crossing accounts). Sessions and approvals
   gain the turn columns of item 9. Everything else is a key in one
   `croffle.settings` key/value table (`key` text, `value` JSON,
   `updated_by` device or `NULL`, `updated_at`), checked against a fixed
   registry of keys, value schemas, and sizes; unknown keys, invalid
   values, and credential-shaped text are refused, and there is no
   generic writable settings route. Keys: `telemetry` (moved from
   `croffle.telemetry`, which is dropped with its answer preserved),
   `ai.default` (the provider for bots without their own choice, seeded
   once from `CROFFLE_AI` on a fresh database; seeding is not a change
   and has no actor), `bot.<id>.ai` (`{provider, model, accounts}`), and
   `channels` (sponsor device and linked room IDs only; tokens stay in
   the environment). Every change by a device is written in the same
   transaction as a `settings_changed` event whose text is the key.
   Operator secrets, URLs that may carry secrets, network trust, and
   paths stay in the environment.
5. **Login through the CLI.** `POST /api/ai/accounts` creates an account
   row and profile; `POST /api/ai/login` with `start`, `poll`, `check`,
   `submit`, or `cancel` drives the vendor's own login (Codex `codex
   login --device-auth`, status `codex login status`; Claude Code
   `claude auth login`, status `claude auth status`; exact argv in
   [security.md](../security.md#m6-ai-clis-and-accounts)). The engine
   reads the CLI's output incrementally with a bound, strips terminal
   escapes, and passes on only a sign-in URL on an allowlisted official
   origin and a device or user code, never any other output. The flow
   has the phases `waiting`, `done`, and `failed` and lives in engine
   memory for at most 10 minutes; only the device that started it sees
   its URL and code, which are never stored, logged, or put into an
   event. `submit` passes a manually pasted Claude code to the CLI's
   stdin. Device revocation ends the flow. `check` asks the CLI for the
   account's status again; the result updates only the status, the check
   time, and the account label.
6. **Per-bot provider, model, and account order (owner-directed: stored
   in the database, per bot, with fallback).** `POST /api/ai/settings`
   sets `{bot_id, provider, model, accounts}` for one bot. Provider
   `echo` takes no model and no accounts. For `codex` or `claude`, the
   model is empty (the CLI's default) or 1 to 96 ASCII characters
   starting with a letter or digit, and applies to the bot's primary
   provider only. The account list is an ordered fallback: the first ID
   must belong to the chosen provider, later IDs may belong to either
   provider, IDs are unique, and the list is bounded only by the 1 KiB
   body limit. An empty list means every account of that provider, in
   ID order. Before each account the engine asks the CLI for its
   status and skips a signed-out one. An account that fails before any
   output or tool call (authentication, quota or rate limit, or a
   protocol failure) hands over to the next one; before running any
   account other than the first, the engine appends an `ai_fallback`
   event whose text is exactly `<provider>:<account id>` of that
   account. After any output or tool call, and after an idle or total
   timeout, there is no retry or fallback; the turn fails. New bots
   inherit `ai.default`.
7. **Account removal.** `POST /api/ai/remove {account_id}` takes the
   account's in-process lock exclusively (refused while a run, check, or
   login holds it), deletes the profile directory recursively without
   following links, and only then deletes the row, its session
   mappings, and the ID from every bot's order, in one transaction. A
   bot whose explicit list becomes empty switches to `echo` rather than
   silently widening to all accounts; a bot whose first account was
   removed takes the provider of its new first account (its model is
   reset when the provider changes). A directory that cannot be erased
   keeps its row, so nothing is forgotten while credential files may
   remain; directory names are random and never reused. The lock
   assumes one engine process per AI home.
8. **Streaming replies in the event log.** Chat to the AI appends, in
   order: the `user` event; `ai_started` (empty text; its cursor
   identifies the turn and is stored on the session); `ai_tool` events
   for tool calls the CLI makes (item 11); `ai_delta` events
   coalesced to at most 16 KiB each, seen live by every device and
   restored by cursor replay; on success, `assistant_part` events for
   any overflow and exactly one `assistant` event whose texts together
   equal the full reply, with no truncation; otherwise `ai_cancelled` or
   `ai_failed` (empty or a fault code). Session state, not the sending
   socket, holds the turn: a disconnect does not end it. The sender-only
   `Delta` frame is removed from the wire schema and its tag and name
   reserved; no other wire shape changes. Settings changes and fallbacks
   reach clients as ordinary events.
9. **Limits and cancellation.** A CLI that neither answers nor accepts
   input for 2 minutes is stopped (the clock pauses while a tool call
   waits for approval), an account attempt ends after 1 hour, and a
   whole turn after 61 minutes. Replies run in the background,
   concurrently across bots (at most 8 at once per connection) and one
   at a time per session, under a 65-minute database lease; there is no
   engine-wide limit. Output beyond 4 MiB ends the turn with `ai_failed`
   `limited`, without truncation. Any active device may stop a running
   turn with `POST /api/ai/cancel {session_id, turn}`, where `turn` must
   match the running turn so a stale request cannot stop a newer one
   (`conflict`). The turn checks for cancellation and for revocation of
   the sending device every 250 ms; either kills the CLI process group
   and ends the turn with `ai_cancelled` or `ai_failed` `unauthorized`.
   At startup the engine fails every open turn with `ai_failed`
   `unavailable`, expires its pending CLI approvals, and frees its lease.
10. **CLI protocols.** Codex runs as one `codex app-server` process per
    turn (JSON-RPC over stdio, with its experimental API for dynamic
    tools): `account/read` (no account means unauthorized),
    `thread/resume` with the stored thread ID or else `thread/start`,
    `turn/start`, and `item/agentMessage/delta` text, with a read-only
    sandbox, approval policy `never`, no execution environment on any
    turn (new or resumed), web search off, its shell tool, unified exec,
    and other optional features disabled by flag but its code-mode host
    left on,
    and every server request for command or file approval, user input,
    elicitation, or anything else refused. Code mode is Codex's isolated
    JavaScript dispatcher: in the pinned version the model reaches
    dynamic tools only through it (`tools.croffle({action})`), and the
    setting is fixed when a thread is created, so a thread started with
    code mode off can never call `croffle`. Sub-agents and model listing
    are turned off by the thread config `agents.enabled=false` on start
    and resume (the `multi_agent` flag alone does not do it). The model
    keeps code mode itself (a V8 isolate without process, network, or
    file system access), a clock, and a few message and wait tools.
    This narrows Codex to `croffle`'s effects on nodes and channels; it
    is not a hard sandbox. Claude Code runs
    as one `claude -p` process per turn with stream-json input and
    output, `--include-partial-messages`, `--verbose`, `--resume` with
    the stored session ID, built-in tools off, `--strict-mcp-config`, and
    only `mcp__croffle__croffle` allowed; text comes from partial-message
    text deltas. When the CLI no longer knows a stored thread or session,
    the engine retries that account once with a new one. Raw tool
    payloads, diagnostics, and duplicate result text are not shown.
    Exact argv and the refused requests are in
    [security.md](../security.md#m6-ai-clis-and-accounts).
11. **Tool calls through the existing gate (owner policy: open by
    default, only risky actions need approval).** Each CLI gets exactly
    one engine-provided tool, `croffle`, taking `{action}`: one `/run`,
    `/read`, `/write`, or `/computer` command. Codex receives it as an
    app-server dynamic tool, called from its code-mode dispatcher
    (item 10); Claude Code as an SDK-type MCP server
    answered by the engine over the stream-json control channel. The
    engine classifies the action with the M2 risk module, routes it
    through the node hub with the M3 scope checks, and holds a risky one
    as a normal `approval_requested` event bound to the turn, waiting
    for any active device; the result text goes back to the CLI.
    Channel commands, chat, and other tools are not reachable. The engine
    never executes action text itself.
12. **Secret guard.** One engine module rejects credential-shaped text
    (recognized token formats, bearer and authorization values, private
    key blocks, `auth.json`-like content, sign-in links and codes) before
    it reaches the database, an event, or a log: every appended event,
    chat, labels, settings, CLI text (released only up to whitespace and
    checked with preceding context, so no fragment of a secret is
    stored), tool actions and results, approvals, node output, and
    channel text. A device's or the AI's own text is refused; untrusted
    text from a channel or node is stored as a fixed "withheld" marker.
    Ordinary prose, hashes, and UUIDs pass. The M2 risk classifier stays
    as it is.
13. **Tests offline.** Fake `codex` and `claude` executables speaking the
    app-server and stream-json formats of the pinned versions (Codex
    0.179.0, Claude Code 2.1.352), in temporary directories, cover
    streaming, resume, fallback across two accounts with different fake
    tokens, idle timeout, cancellation, tool calls and their approval,
    login phases, and removal; a leak test fails if a fake token, sign-in
    URL, or code appears in any table, event, or captured log line. No
    test calls a real CLI, logs in, or uses network.

## Alternatives considered

- Keeping the sealed PostgreSQL credentials (the 2026-12-19 refinement):
  rejected by the owner; tokens are never stored in the database, and
  importing credentials is replaced by the CLI's own login.
- Keeping `croffle-engine import` as a fallback that writes into a
  profile directory: not chosen; it would make the engine handle
  credential bytes again, and the CLI login covers the need.
- Opt-in CLI build and opt-in egress (M2): replaced by the owner.
- First-run download of the CLIs into the AI volume: an alternative the
  brief allowed; not chosen as the default (item 1), open for the owner.
- `codex exec --json` per turn: acceptable to the owner as a fallback,
  not chosen because `codex app-server` offers resumable threads,
  dynamic tools, and server-side approval requests that the engine can
  refuse.
- The Claude Agent SDK: not used; it is proprietary and not a Rust
  library. The engine implements the CLI's stream-json wire itself.
- Disabling CLI tools entirely (M2): replaced by the owner's policy; tool
  calls go through the risk classifier and approvals.
- A table per setting (`croffle.telemetry`, per-bot AI rows): rejected
  by the owner.
- Storing every delta uncoalesced, or keeping sender-only deltas:
  not chosen; the first inflates the log
  ([0003](0003-transport-and-wire-format.md)), the second leaves other
  devices and replay without the live reply.

## Consequences

- CLI login files sit in clear on the AI volume, protected only by
  directory permissions, the container user, and host access to Docker
  volumes. This departs from [0012](0012-security-principles.md)'s
  "account tokens are encrypted at rest with an external key", which the
  owner's direction to keep credentials only in the CLIs' own
  directories overrides for AI accounts; whether 0012 is amended, or the
  volume must be encrypted, is open. Anyone with root on the host, the
  Docker socket, or a copy of the volume holds every logged-in account.
- The engine and the CLIs have unfiltered outbound access by default,
  including the host's LAN and cloud metadata addresses, unless the
  operator uses the isolation override or a host firewall
  ([security.md](../security.md#m6-engine-egress)).
- The operator's image contains third-party software and must stay
  local; nothing enforces that beyond documentation. Vendor terms,
  subscription-login risk, and vendor telemetry from the CLIs remain the
  operator's.
- AI tool calls let model output, and therefore prompt injection from
  any text the CLI reads, request node actions. Only classified risks
  wait for approval; the classifier is a heuristic, not a sandbox.
- Codex threads created by the first M6 code, with its code-mode host
  disabled, keep that setting when resumed and cannot call `croffle`;
  a bot or session that used Codex before the fix should start anew
  (a new bot is the simplest way). Codex's code mode, a clock, and a
  few message and wait tools stay available to the model.
- The event log grows with every coalesced delta; there is still no
  retention. A turn can store up to 4 MiB plus its deltas.
- A failure after partial output is not retried on another account; the
  user sees the partial deltas followed by `ai_failed`.
- Login state, the per-profile locks, and running turns live in one
  engine process; several engines sharing one AI home or database are
  not supported.
- The account label may hold an e-mail address: personal data in the
  database, though not a credential.
- The secret guard is pattern-based; secrets in unknown formats, split
  across separate messages, or encoded pass it.
- Not verified: any real Codex or Claude Code CLI (protocol details,
  flags, login output, status output, error texts used for fallback,
  tool exposure), a build with the CLIs, the Compose stack with
  egress, and real accounts. The tests prove the engine against fakes
  built from the pinned versions' documentation and help text only. A
  reported smoke test ran the pinned Codex against a local fake model
  server (no account, no other network): text streaming, resume, and
  `croffle` calls worked once the code-mode host was left on.

## Open questions

- Whether this ADR is accepted.
- First-run download instead of build-time install of the CLIs.
- Whether [0012](0012-security-principles.md)'s encryption at rest
  applies to CLI profile directories, and how.
- Filtering the engine's egress (LAN, metadata endpoints) beyond the
  documented host firewall rules.
- Retention or compaction of `ai_delta` events.
- Whether a failed turn after partial output should be resumable on
  another account.
- Real-CLI verification by the owner with
  [docs/ai-engines.md](../ai-engines.md).
