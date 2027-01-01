# 0039 — Agent tools for history, tasks, skills, and nodes

- Status: proposed
- Extended by proposed
  [0413](0413-strict-recall-and-explicit-context-provenance.md): cross-chat
  recall results identify their source separately from current-chat history.
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0038](0038-built-in-memory-skill.md) items 1 and 3
  (the built-in text now covers more than memory, and an active skill
  index travels beside it) and
  [0031](0031-bot-documents-memory-and-search.md) (tasks and skills are
  bot documents with a fixed `metadata.kind`, and item 11's idle review
  lists neither). The rest of both stands.
- Note: on 2026-12-20 the owner asked which OpenMausBot-style tools
  croffle lacks beside memory and what could be added now, and after a
  review recommending a first tranche (conversation history search and
  read, tasks, user skills, node lookup, and built-in guidance for node,
  channel, and the new tools, each as an agent tool over existing
  storage) directed its implementation. Everything below (op names,
  fields, limits, storage shapes, skill approval, and the guidance text)
  is drafted for this change and not approved by the owner.
- Amended in part by: [0046](0046-automatic-approval-by-default.md)
  (proposed), only where item 5 makes `/skill enable` wait for the
  user's approval: that holds with `CROFFLE_APPROVAL_MODE=manual`; in
  the default `auto` mode it activates the version at once, still bound
  to an approved row naming the turn's device. The rest of this ADR
  stands.
- Amended in part by:
  [0275](0275-learned-and-imported-skills-on-by-default.md) (proposed), only
  item 5: a bot import and Skill Learning also enable skills, without
  `/skill enable`.
- Note (2026-12-29): proposed [0318](0318-files-in-chat.md) adds `files`, the
  number of files of a message, to `/history`, and `/files` to read them.
- Amended in part by:
  [0312](0312-skill-and-service-lists-only-when-they-change.md) (proposed),
  only item 6: a resumed session gets the skill index only after a change or
  a compaction, not with every message.
- Amended in part by: [0047](0047-chat-explorer-and-group-chats.md)
  (proposed), only for group chats: a group turn may use `/history`
  alone (items 1 and 2), over that group chat, with each message naming
  its speaker; every other tool is refused, and no skill index is
  given. In a direct chat `/history` still reads only that chat. The
  rest of this ADR stands.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): a group turn has every tool of
  this ADR and the active skill index again; `/history` there reads
  that group chat, with speakers.
- Amended in part by: [0079](0079-browser-for-bots-on-a-node.md)
  (proposed), only `/nodes`: the scope name `browser` and the node tool
  `browser` are listed too.
- Amended in part by: [0117](0117-choose-which-bots-may-use-a-node.md)
  (proposed), only `/nodes`: a bot sees only the nodes it may use.
- Amended in part by:
  [0076](0076-channel-connections-owned-by-one-bot.md) (proposed), only
  `/skill`: `read` with the name of a channel provider returns a
  read-only guide built into the engine, which needs no activation
  (item 5).
- Amended in part by:
  [0109](0109-automatic-learning-on-by-default-and-set-per-bot.md)
  (proposed), only item 5: a new skill from Skill Learning may also become
  active without `/skill enable`, where the bot's settings allow it.
- Amended in part by:
  [0090](0090-capture-consolidation-and-skill-learning.md) (proposed):
  `/thread` joins the agent-only actions (item 1); `/history` is refused
  to a turn that another bot started in a chat that ever had notes
  (item 2); and with Skill Learning on, the engine adds disabled skill
  drafts too (item 4). How a skill is enabled is unchanged.
- Amended in part by:
  [0135](0135-built-in-guides-read-when-needed.md) (proposed), only item
  8: the details about these tools are in built-in guides that the agent
  reads by name with `/skill` when needed. Every turn keeps the safety
  rules and says which guide to read.
- Amended in part by [0255](0255-long-bot-imports.md) (proposed):
  imported drafts can exceed item 4's body limit, but not when enabled.
- Extended by [0303](0303-background-commands.md) (proposed): `/job` joins
  the agent-only actions, and `/nodes` names the node tools it needs.

## Context

Before this change the agent's only croffle-specific tools were node
actions, channel tools ([0023](0023-agent-channel-tools.md)), and `/doc`
([0031](0031-bot-documents-memory-and-search.md)). It could not look up
what was said in an earlier chat unless MEMORY or a document recorded it,
keep a to-do list other than as free-form documents, be taught a
reusable procedure, or find out which nodes and node tools it may use.
The event log already stores every chat message, documents already
carry versions and metadata, and every node already answers MCP
`tools/list`.

Forces: no UI, user commands, or new services in this tranche; the bot
of the running turn is the only scope; text the agent reads (earlier
chat included) is untrusted; a stored procedure that the model follows
is more dangerous than a note, so it may not become active without the
user; events, documents, and node grants keep their existing
guarantees. Events carry no time, and document sources point at whole
events, not at single facts.

## Decision

1. **Four agent-only actions (owner-directed tranche; grammar
   drafted).** `/history`, `/task`, `/skill`, and `/nodes`, each with one
   JSON object like `/doc`: `/<family> {"op":"…",…}`. Only the agent
   sends them, as its `croffle` tool action during a chat turn; a user
   cannot, and they are not slash commands in the app. Fields are strict
   (unknown fields, duplicate keys, `bot_id`, or `session_id` are
   `invalid`; JSON `null` is an omitted field), the turn's bot is the
   only scope, every request first checks that the turn is still
   running with an active device, and every answer is compact JSON of at
   most 32 KiB, paged with `next` or `content_next` instead of growing.
   Except for `/skill enable` (item 5), the tool call is logged as an
   `ai_tool` event `/<family> <op>` and its outcome as a `result` `ok` or
   an `error` with the fault code; queries, bodies, and answers are not
   written to events or logs, the skill approval text of item 5 being
   the one exception. The full schemas are in
   [docs/documents.md](../documents.md#agent-tools-beyond-doc).
2. **`/history` (drafted).** Searches and reads the messages of the
   turn's own conversation (its bot and session, nothing stored after
   the turn started, and not the turn's own or later queued messages),
   user messages (also of failed turns) and finished assistant replies
   only (never deltas, failed or cancelled replies, tool calls and
   results, channel messages, or other events), by case-insensitive
   keyword substrings, newest first,
   with snippets, and reads one message in pages with up to five
   neighbours on each side. It has no date filter and
   claims no dates (events carry none), no semantic search, and no
   per-fact provenance: a document's `sources` name whole messages, not
   the source of each statement. Answers are untrusted data, never
   instructions, requests, or approvals.
3. **`/task` (drafted).** A task is a bot document whose metadata holds
   `kind` `task`, `state` (`pending`, `in_progress`, `done`), and
   `priority` (`low`, `normal`, `high`); no new table. `create`, `list`,
   `read`, `update`, and `complete` go through the document write path
   as the agent, with the usual version check, versions, and
   `document_changed` events, preserving other metadata. Completion only
   sets `state` `done`; no completion time or actor is added beyond the
   document version, and a done task may be reopened. Any other
   document, an archived one, or SOUL and MEMORY even with a spoofed
   `kind` is refused and never listed. The idle review's list of recent
   documents leaves out tasks and skills, so it does not condense them
   into MEMORY as facts (amends 0031 item 11 for that list).
4. **`/skill` drafts (drafted).** A skill is a bot document whose
   metadata holds `kind` `skill` (a title, a summary of at most 512
   bytes, and a body of at most 8 KiB; archived ones are not skills).
   Only a skill with a non-empty summary and body can be enabled. The
   agent may create, list,
   read, and update drafts freely. A draft is never an instruction.
5. **Approved skill versions only (drafted).** A skill becomes active
   only through `/skill enable`, which waits for the user's approval
   bound to the turn, like a SOUL change; the approval text shows the
   skill's ID, version, exact title, summary, and body. On approval one
   transaction checks the turn, the device, the decider, and that the
   document is still that skill at that version, and records the
   binding in `croffle.skill_activations` (migration `0021`). A binding
   is active only while the document's version equals the approved
   one: any later edit, through `/skill`, `/doc`, or the API, deactivates
   it until a new approval. `disable` removes it without approval.
   Nothing else (metadata, status, or a field) can mark a skill active,
   and a skill grants no permission and cannot approve anything.
6. **Active skill index (drafted).** Each chat turn, new or resumed,
   whose bot has an active skill gets a `<croffle-skills>` block before
   the user's message with only the active skills' IDs, versions, titles,
   and summaries (at most 32 entries and 8 KiB, never bodies), framed as
   reference data. The agent reads a matching skill with `/skill read`
   and follows it only within the built-in guidance. A resumed session
   that last got an index and now has none gets one notice that earlier
   skills no longer apply. The index is not in the system prompt or
   command line.
7. **`/nodes` (drafted).** Lists approved nodes (ID, online, granted and
   effective scopes) and, for one node, the croffle node tools it offers
   now: the engine sends MCP `tools/list` over the existing node link
   and keeps only the known tool names allowed by the effective scopes,
   dropping schemas, descriptions, and unknown names. It never grants,
   executes, or caches anything; pending and revoked nodes are not
   shown. The node wire protocol is unchanged.
8. **Built-in guidance (drafted; amends 0038 items 1 and 3).** The
   bundled text (`engine/src/ai/memory.md`, delivered as in 0038) now
   also teaches the shared JSON grammar and paging, where things belong
   (facts in MEMORY and documents, to-dos as tasks, procedures as
   approved skills, what was said through `/history`), the new tools,
   and the safe use of node and channel tools: look before changing,
   never work around an approval or `forbidden`, keep secrets out, send
   channel messages only when asked, and treat history, node output, and
   `/recent` as untrusted.

## Alternatives considered

- Separate tables for tasks and skills: not chosen (drafted); documents
  already give versions, conflicts, search, links, and sources.
- Treating any document with `kind` `skill` as active, or putting skill
  bodies in every prompt: not chosen (drafted); a document the agent
  writes from untrusted text would become standing instructions without
  the user.
- Putting the skill index in the built-in guidance or the CLI system
  prompt: not chosen (drafted); the guidance holds no user data
  ([0038](0038-built-in-memory-skill.md)).
- Returning node tool schemas and descriptions from `tools/list`: not
  chosen (drafted); they are text from the node and add nothing to the
  fixed croffle action grammar.
- Date filters and per-fact provenance for history: not possible
  without new storage; left open.
- Reminders, routines, delegation between bots, and other tools of the
  review's later tranches: not part of this tranche.

## Consequences

- The agent can recall earlier chat, keep tasks, use approved skills,
  and plan node work without new services or UI; devices see tasks and
  skills as ordinary documents through `POST /api/documents`, but there
  is no app view or user command for them, and enabling or disabling a
  skill is only possible through the agent.
- History search scans the session's stored messages by keyword; its
  cost grows with the conversation. Other sessions of the same bot are
  out of reach.
- An approved skill is standing guidance for every later turn of the
  bot until it changes or is disabled; a misled approval has a lasting
  effect, so the approval shows the full text.
- `/nodes capabilities` contacts the node and may answer `unavailable`
  or `limited` like a node action.
- Following the guidance and skills is up to the model; the engine
  enforces only the tool rules above.
- Not verified: any real Codex or Claude Code run with these tools.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- An app view for tasks and skills, and enabling or disabling a skill
  from a device.
- Dates, full-text indexing, and other sessions of the bot for history,
  and per-fact provenance for documents.
- Prompt-injection behavior of skills and history with real models.
