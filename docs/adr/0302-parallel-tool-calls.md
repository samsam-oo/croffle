# 0302 — Several tool calls of one reply at the same time

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29 (summarized from Korean):
  run tools that only read in parallel, and let one reply make several
  `croffle` calls at once. OpenMausBot is a methodology reference only; no
  code is taken. The lanes, numbers, wire field and wording below are
  drafted, not decided.
- Extends (all proposed):
  - [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 11: the
    calls of a turn, which the engine ran one at a time, may overlap;
  - [0116](0116-the-ai-asks-the-user-with-ask.md), where only a question card
    waited beside other calls;
  - [0158](0158-tool-call-bursts-and-chat-rendering.md) item 2: ending a reply
    drops every running call, not just one.
- Extended by [0315](0315-bounded-mcp-results-with-queries.md) (proposed),
  only in item 2: `/mcp query` only reads, as `/mcp list` does.
- Unchanged: which event counts after an `ai_boundary`
  ([0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md) item 2,
  proposed). An outcome that names its call or approval never did.

## Context

The engine ran the `croffle` calls of a reply one at a time. Reading five
files took five round trips to a node, and one slow command held up a lookup
that had nothing to do with it. Both CLIs can send several calls at once:

- Codex runs dynamic tools in parallel
  (`codex-rs/core/src/tools/handlers/dynamic.rs`, read in the source of
  0.180.0) and sends one `item/tool/call` request for each. Our adapter read
  the next message only after it had answered the one before.
- Claude Code runs the calls of one message together only if every tool is
  annotated with `readOnlyHint`
  ([custom tools](https://code.claude.com/docs/en/agent-sdk/custom-tools),
  [agent loop](https://code.claude.com/docs/en/agent-sdk/agent-loop)).
  `croffle` is a single tool for reads and changes alike.

The event log paired an outcome with its call by order alone.

## Decision

1. **The engine orders the calls, not the CLI.** A turn starts its calls
   strictly in the order they came. The next one starts once no running call
   conflicts with it. Nothing overtakes it, so the first events of the calls
   and the marks in the reply keep their order; outcomes come as calls finish.
   At most 8 calls run at once, the burst that
   [0158](0158-tool-call-bursts-and-chat-rendering.md) allows.
2. **Lanes.** The `access` module (`engine/src/ai/tools/access.rs`) says what
   a call uses, each lane either shared or alone. Two calls conflict when they
   share a lane and either wants it alone.

   | Lane | Shared | Alone |
   | --- | --- | --- |
   | Each node | `/read`; `/run` that is only a status, diff, search or list; `/nodes capabilities`; `/job` `list` and `read`; files an upload takes from the node | any other `/run`, `/write`, `/job` `start` and `stop` |
   | Each node's screen | | `/computer`, looks included |
   | Each browser | | `/browser`, looks included |
   | Each channel platform | `/recent` and the reading operations of `/discord`, `/slack` and `/webhook` | `/say`, `/react` and every other operation |
   | Notes | reading `/doc` and `/thread` | changing them |
   | `/task`, `/schedule`, `/skill`, `/bots`, `/friends`, each for itself | their reading operations | the others |
   | Each MCP service | `/mcp tools`; a call of a tool that the server marks as read-only, if the reply searched that server before | any other `/mcp call` |

   `/history`, `/nodes list` and `/mcp list` only read and wait for nothing
   but a call that needs the whole turn. `/manage`, `/images`, `/secrets`,
   `/room` and anything unknown or malformed need it. An action without a
   node ID may mean any node. `/job` is described in
   [0303](0303-background-commands.md) and only classified here.
3. **It is an order, never a permission.** The module allows nothing and
   refuses nothing. Every check of the turn and device, every grant, approval
   and guard stays with each call, whatever runs beside it. A wrong guess can
   only make a call wait or run beside another one. A server's own word that a
   tool only reads, which is untrusted, is therefore enough here, and nowhere
   else.
4. **At most 3 calls of one reply on one node, or at MCP servers.** A node
   takes 4 tasks at a time and refuses more with `limited`. Without this, a
   batch of reads would fail and could end the reply as `runaway`. The fourth
   stays free for others. The node of an MCP server is not known when calls
   are ordered, so all MCP services count together.
5. **An outcome names its call.** `croffle.v1.Event` gets `call_id` (field
   10, migration 0132): on the `result` or `error` of a call that needed no
   approval, the cursor of its `ai_tool` event. The outcome of an approved
   call keeps `approval_id` and has 0, as has every older event. The history
   API carries it too. Readers use it when it is not 0 and keep the order
   otherwise.
6. **Unchanged around it.** A question card waits beside everything, and the
   provider's own web and image steps keep their place in the order. Stop, the
   time limit, a revoked device and the limits of 0158 end every running call
   with the turn; none of them logs an outcome afterwards. Failures count in
   the order they come. What the turn last saw of a screen or browser stays in
   order, because those lanes are always used alone. If two screens are
   captured at once, the later picture is the "last" one, and naming the other
   gives `conflict`, as before.
7. **Codex.** Calls are answered while the output is still read, as question
   cards already were. A call still open when the turn completes is dropped.
8. **Claude Code.** The `croffle` tool of an app chat turn carries
   `readOnlyHint: true` as a hint for scheduling, although actions do change
   things. The tools of the CLI's own that do are off. By the documentation
   (read on 2026-12-29) the hint does this and no more:
   - calls run in parallel with other read-only calls;
   - a call that was pending when a connection closed may be repeated once,
     for HTTP servers and claude.ai connectors
     ([MCP](https://code.claude.com/docs/en/mcp)). `croffle` is an SDK server
     on the CLI's own pipes, whose loss ends the turn;
   - in `plan` mode the auto mode classifier may allow a call to an
     `always_ask` tool
     ([TypeScript reference](https://code.claude.com/docs/en/agent-sdk/typescript)).
     Turns run in `dontAsk` mode with `croffle` on the allow list and no such
     policy.

   "Annotations are metadata, not enforcement", the documentation says.
   Discord and Slack replies, whose engine side still runs one call at a time,
   and one-shot runs do not carry it.
9. **What the model is told.** Calls that do not depend on each other may be
   sent together, at most 8; one that relies on another's result or effect
   must wait for it. For Codex's code mode it names `Promise.all`.

## Alternatives considered

- Trust the CLI's order and run whatever comes together: a write could
  overtake the read before it, and neither CLI knows what an action touches.
- Two tools, one for reads and one for changes: exact for Claude Code, but
  every guide and saved habit names one tool, and changes on different nodes
  would still wait for each other.
- Let later calls overtake a waiting one: faster, but the log and the split of
  the reply would no longer follow what the model did.
- Raise the limit of 4 tasks per node: an older node keeps its own limit.
- Pair outcomes by order in the clients as before: impossible once they
  interleave.

## Consequences

- Several approvals of one reply can be open at the same time.
- A read sent with a slow command on the same node waits for it. Conflicts are
  judged by node, not by path.
- A command that `/run` labels as a look can still do something else through
  the node's own configuration, such as an external diff program. It then runs
  beside other reads.
- A web client from before this change pairs overlapping outcomes by order and
  can show one at the wrong step.
- Tested with fake CLIs of both providers and mock nodes. Not verified with a
  real Codex or Claude Code, nor how often they send calls together.

## Open questions

- Whether to accept the numbers and lanes above.
- Whether Discord and Slack replies should run calls at once too.
- Whether models use this well, or need more guidance
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
