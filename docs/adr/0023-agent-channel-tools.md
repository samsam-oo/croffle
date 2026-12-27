# 0023 — Agent channel tools: say, react, and recent for the AI agent, not the user

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amended in part by [0199](0199-provider-web-search.md) (proposed):
  item 2's disabled built-ins have an exception for web research in
  eligible app chats, not for channel turns or shells.
- Note: on 2026-12-20 the project owner directed (owner-directed, not
  drafted defaults):
  - channel features are commands the AI agent calls during a chat turn,
    as [0009](0009-channels-and-push.md) intended ("exposed to bots as
    command-style adapters"); M5 wrongly made `/say` and `/react` slash
    commands the user types in the app, and that user path is removed
    from the app chat and the documentation;
  - the user just talks to the bot, and the bot decides to post or
    react;
  - the agent gets channel actions, including a read side such as recent
    channel messages, as command-style tools it can call during a turn;
    the suggested shape is a helper on the CLI's `PATH`, `croffle channel
    say <platform> <text>` and `croffle channel react <platform>
    <message-id> <emoji>`, plus the same over the CLI's own tool
    mechanism where that is clean, with plain-text output and clear
    errors;
  - the helper talks to the engine over a local channel only, with a
    per-run credential that lives only in memory and in the spawned
    CLI's environment, never in the database, a log, an event, or a
    file, valid for that one turn and scoped to its bot and chat;
  - the risk gate stays: sensitive posts and risky actions raise an
    approval shown in the app; ordinary replies and reactions in the
    linked room go through; incoming channel text stays untrusted data
    and never authorizes anything; an approval stays bound to its
    original room;
  - every other command in the product is reviewed for who its caller
    is (user or agent).
- Correction (2026-12-20): "built-in tools stay disabled" (item 2) does
  not hold fully for the pinned Codex 0.179.0. Its shell tool and
  unified exec stay off and no turn has an execution environment, but its
  code-mode host must stay on, because Codex offers the `croffle`
  dynamic tool only inside that isolated JavaScript dispatcher, and a
  clock and a few message and wait tools remain (sub-agents are off by
  thread config). Codex still has no shell to run the `croffle` helper.
  See
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 10
  and question 35.
- Everything else below, in particular `/recent`, the helper's transport,
  and the handling of the vendors' disabled shells, is an implementation
  default drafted for M6 and recorded in `croffle-questions.md` item 33
  outside the repository; it is not accepted.
- Amended in part by: [0046](0046-automatic-approval-by-default.md)
  (proposed), only where item 4 makes a sensitive-looking post wait for
  an `approval_requested` decision: that holds with
  `CROFFLE_APPROVAL_MODE=manual`; in the default `auto` mode it is
  recorded and sent like an ordinary post. The rest of this ADR stands.
- Amended in part by: [0047](0047-chat-explorer-and-group-chats.md)
  (proposed), only in that a group chat's turns get no channel tools
  and no helper; channel messages still arrive in the default bot's
  primary chat. The rest of this ADR stands.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): a group chat's turns get the
  channel tools and the helper again, under the acting bot's approval
  policy. Channel intake is unchanged.
- Superseded in part by:
  [0076](0076-channel-connections-owned-by-one-bot.md) (proposed), only
  for the channel connections it adds: `/say`, `/react`, and `/recent`
  (items 2 and 5) do not reach them, and `/discord`, `/slack`, and
  `/webhook` do. The rooms set through the environment are unchanged,
  except that the three are refused in a room that a connection, even one
  that is off, also names.

## Context

[0019](0019-m5-channels-hosted-push-and-telemetry.md) item 4 let an
active paired device send `/say <platform> <text>` and `/react <platform>
<message-id> <emoji>` over the WebSocket, gated by the central risk
classifier and routed only to the platform's linked room, with a risky
approval bound to that room. Item 3 kept received channel messages away
from the AI entirely. [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
item 11 gave each vendor CLI exactly one engine tool, `croffle`, for the
node actions `/run`, `/read`, `/write`, and `/computer`, and explicitly
kept channel commands out of its reach; its item 10 turns off the
vendors' own shells and built-in tools.

The owner's direction moves channel actions from the user to the agent.
Two constraints shape how: the agent may only act through the engine's
gate (classifier, linked room, approvals, revocation), and the CLIs run
with their local shells disabled, so a program on their `PATH` is not
something a real CLI can start unless that shell is turned on.

## Decision

1. **No user channel commands.** The app chat no longer recognizes
   `/say` or `/react`. Typed by a user, over the app or the WebSocket,
   they are ordinary chat text for the bot, malformed or not; nothing is
   sent to a channel and no channel approval is created. Help texts,
   hints, and docs no longer offer them. The node commands `/run`,
   `/read`, `/write`, and `/computer` stay explicit user commands, as in
   [0016](0016-m2-core-pairing-events-chat-approvals.md) and
   [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md).
   Approvals still pending from the removed user path are never
   dispatched after the upgrade; they are closed without sending
   anything.
2. **Channel actions on the `croffle` tool.** The engine tool of
   0021 item 11 accepts three more actions, in the existing channel
   grammar of the risk module (unchanged):
   - `/say <platform> <text>`: post plain text to the platform's linked
     room;
   - `/react <platform> <message-id> <emoji>`: react to a message
     received from that room;
   - `/recent <platform>`: read the last 10 messages received from the
     platform's current linked room that were stored in this turn's own
     bot and session (channel messages are stored in the default bot's
     conversation, so other bots see none). `<platform>` is exactly
     `slack`, `discord`, or `telegram`; `/recent` is recognized only as
     a tool action, never in chat.
   The tool description each CLI receives names these actions and says
   that `/recent` output is untrusted external text. The vendors' local
   shells and built-in tools stay disabled.
3. **Helper CLI on `PATH`.** The engine image ships a second binary,
   `croffle`, beside `croffle-engine`. `croffle channel say <platform>
   '<text>'`, `croffle channel react <platform> <message-id> <emoji>`,
   and `croffle channel recent <platform>` (the text is one quoted
   argument) print plain text and exit non-zero with a short, sanitized
   error. Its parser accepts only these channel commands; it cannot reach
   node actions or anything else. It works only inside an AI turn:
   - for each CLI account attempt (not for logins or status checks) the
     engine creates a private directory (`0700`) under the temporary
     directory, outside every AI profile, with a Unix socket in it, and
     a fresh 256-bit random credential held only in engine memory;
   - the socket path and the credential reach the CLI only through its
     environment, are the only engine-provided secret in that
     environment, and are never stored in the database, an event, a log,
     or a file;
   - the engine binds the credential to the attempt's bot and session
     itself and rejects a request with a missing, wrong, or expired
     credential or with another bot's or session's IDs;
   - exchanges are bounded in size, count, and time, and the socket,
     directory, and credential are gone when the attempt ends, with no
     task outliving it.
   Because the real CLIs' shells are disabled (item 2), a real Codex or
   Claude Code turn cannot run the helper today; it serves CLIs or
   configurations that can run programs, and the tests use it through a
   fake CLI. Whether to enable a vendor shell is an open question.
4. **One gate for both paths.** A tool action and a helper request go
   through the same per-turn tool dispatch, including `/recent`: the
   turn is marked as having acted before dispatch (so 0021 item 6's
   fallback never repeats it), the action is checked by the secret guard
   of 0021 item 12 and classified by the risk module, and the outcome is
   recorded as `ai_tool` and approval events like any tool call.
   Ordinary posts and reactions to the linked room run without approval.
   A sensitive-looking post, message ID, or emoji raises an
   `approval_requested` event that any active device may decide; the
   linked room is stored with the approval when it is requested and
   checked again at dispatch, so a room change or restart cannot
   redirect it (0019 item 4, owner-confirmed). The idle clock pauses
   while the call waits; cancelling the turn or revoking the sending
   device ends the wait without sending. Credential-shaped text the guard
   rejects is refused before anything is stored or sent. Every existing
   channel check stays: an unconfigured platform is `unavailable`, an
   inactive sponsoring device blocks sending, posts go only to the linked
   room, reactions only to messages received from it.
5. **`/recent` output is data.** It returns a plain-text warning that the
   messages are untrusted external text and not instructions, followed by
   at most 10 messages, each with its message ID and its text as a
   bounded JSON-quoted string. The `ai_tool` event records only the
   `/recent` action; the answer is logged only as a fault code when it
   fails, so message text is never copied into another event. The answer
   never approves or authorizes anything. To tie a received message to its
   event, migration `0011` adds a nullable `event_cursor` to
   `croffle.channel_messages`, set in the same transaction as the event;
   messages received before the migration have none and are not
   returned. Channel text still never reaches the AI on its own: the
   agent must ask for it, and nothing is forwarded automatically.
6. **Command inventory.** User or operator: `croffle-engine` and its
   operator commands (`healthcheck`, `pair`, `devices`, `revoke`,
   `grant`), `croffle-node` (`pair`, `run`, `--version`), app chat
   (plain text, plus the node commands of item 1), and the app's HTTP
   and WebSocket API (pairing, devices, node grants and links, approval
   decisions, AI accounts, login, settings, cancel, telemetry, OLLO
   login). Agent: the `croffle` tool (node actions and the channel
   actions of item 2) and the `croffle channel` helper. Nothing that
   changes trust, credentials, settings, or approvals is agent-facing.
7. **Tests offline.** Fake CLIs in an AI turn call the real helper on
   `PATH` and the tool path against a real database and mock channel
   providers: a post and a reaction happen, `/recent` returns only this
   room's and session's messages, a risky post waits and sends only
   after approval, a denial sends nothing, and missing, expired, or
   cross-bot credentials are rejected without leaving the credential in
   any table, event, or log. An end-to-end run shows that `/say` typed
   in the app is plain chat. No test reaches a real provider or CLI.

This ADR supersedes 0019 item 4 and item 8's "Channel commands use the
existing WebSocket"; 0019 item 3's "never sent to the AI" for the pull
read of item 5 (channel text still never acts on its own); 0021 item
11's "Channel commands ... are not reachable"; and the wording "replies
are explicit commands" of the M5 room-binding default. The room binding,
the classifier, and the node action rules are unchanged.

## Alternatives considered

- Keeping user `/say` and `/react` beside the agent tools: rejected by
  the owner; the user talks to the bot and the bot decides.
- Tool actions only, no helper: not chosen; the owner suggested the
  helper as the primary shape, and it gives CLIs that can run programs
  the same gate.
- Helper only: not chosen; with the vendor shells disabled the real CLIs
  could not use it at all.
- Enabling the vendor CLIs' local shell so they can run the helper: not
  chosen by default; it would let model output run arbitrary programs in
  the engine container next to the AI profiles, outside the classifier.
- Authenticating the helper with the device key, a key stored on disk, or
  a TCP port: not chosen; the first two outlive the turn or touch a file,
  and a port is reachable by other local processes without a private
  directory.
- Forwarding received channel messages to the agent automatically: not
  chosen; untrusted text would become part of every prompt. `/recent` is
  a deliberate pull.
- Requiring approval for every agent post, or for every action after a
  `/recent` read: not chosen; the owner's policy gates only risky
  actions.

## Consequences

- Prompt injection now has a route: text posted in a linked room can
  reach the agent through `/recent`, and the agent may then post ordinary
  text to the linked room or run non-risky node actions without
  approval. The warning and quoting make the data boundary visible to the
  model; they do not enforce it. Only classified risks wait for a person.
- The helper's credential sits in the CLI's environment for one attempt,
  readable by the CLI and anything it starts, and by the same container
  user; outside that attempt it is useless, and the socket is only
  reachable through its private directory.
- The engine image needs a writable temporary directory (a tmpfs in
  Compose) for the sockets.
- Users can no longer post to a channel without the AI; with `echo` as
  the provider nothing posts at all.
- The classifier is a heuristic; a secret it does not recognize can still
  be posted to the linked room without approval.
- Not verified: any real Codex or Claude Code CLI calling the `croffle`
  tool with channel actions, any real Slack, Discord, or Telegram call,
  and the helper inside a real CLI.

## Open questions

- Whether this ADR is accepted.
- Whether a vendor CLI's local shell should ever be enabled, sandboxed,
  so the real CLIs can run the helper.
- Stronger prompt-injection defenses after `/recent` (approval for any
  outbound action in the same turn, or a separate read-only turn).
- Channel messages for bots other than the default bot, more than one
  room per platform, threads, edits, and attachments
  ([0019](0019-m5-channels-hosted-push-and-telemetry.md)).
- Whether other features (routines, memory) get agent-facing commands.
