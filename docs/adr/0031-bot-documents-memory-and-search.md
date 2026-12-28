# 0031 — Bot documents: SOUL, MEMORY, linked knowledge, search, and idle review

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the project owner directed (summarized from the
  chat; owner-directed, not drafted defaults):
  - bots get a memory in the manner of OpenMausBot (methodology
    reference only, as in [0001](0001-product-scope-and-architecture.md));
  - what would otherwise be a file system of notes lives in the
    database, not in files, because files index badly and embeddings
    need the database anyway;
  - there is no path hierarchy: documents are related to each other by
    links, in the manner of an "LLM wiki";
  - there is no separate memory table: knowledge is kept like ADRs,
    journals go into the same table, and every bot links two documents
    of its own, **SOUL** (who it is; changed only when its identity
    changes) and **MEMORY** (a heavily condensed summary of recent
    events; anything more detailed is looked up in other documents);
  - front matter is stored separately in the database, not inside the
    Markdown body;
  - the search tool must be very flexible;
  - scope: engine, HTTP API, and agent tools only, no app UI; semantic
    search uses a local, Korean-capable embedding model and pgvector;
    the automatic memory review runs in a model session separate from
    the user's chat.
- Note (2026-12-22): the proposed
  [0093](0093-connected-apps-read-the-bots-live-knowledge.md) amends item
  4, only for reading: an app connected over `/mcp` with `knowledge:read`
  reads the MEMORY and current knowledge documents of its one bot. It
  writes none itself; an app allowed to chat with the bot
  ([0098](0098-connected-apps-chat-with-the-bot.md), proposed) can have
  the bot write them, as the user can. The text below is unchanged.
- The owner agreed to proceed with two points the assistant proposed in
  the same conversation: a separate `bot_contexts` table that links a bot
  to its SOUL and MEMORY documents, and the edit policy of item 4 (a
  device edits anything; the agent edits SOUL only with the user's
  approval; the automatic review never edits SOUL).
- Everything else below (field names and limits, the wire shape, search
  fields and ranking, the embedding model and sidecar, chunking, the
  idle trigger and its bounds, migrations, and events) is an
  implementation default drafted for this change; it is not accepted.
- Note: migration numbers in this record are those of the drafted
  implementation (`0014` to `0017`); `0013` belongs to
  [0030](0030-remove-echo-provider.md).
- Amended in part by: [0046](0046-automatic-approval-by-default.md)
  (proposed), only where item 4 makes the agent's SOUL edit or relink
  wait for an approval: that holds with `CROFFLE_APPROVAL_MODE=manual`;
  in the default `auto` mode it is validated and written like any other
  `/doc` write of the turn's bot. The idle review still never writes
  SOUL. The rest of this ADR stands.
- Amended in part by: [0047](0047-chat-explorer-and-group-chats.md)
  (proposed), only for group chats: a group turn gets the answering
  bot's SOUL as its identity but never its MEMORY (item 10) or other
  documents, and the idle review (item 11) neither reviews nor waits
  for group chats. Direct chats are unchanged. The rest of this ADR
  stands.
- Amended in part by:
  [0060](0060-one-user-profile-shared-by-every-bot.md) (proposed; the
  owner directed on 2026-12-20 one USER profile per engine shared by
  every bot in direct chats): one content-only USER document belongs
  to no bot (items 1 and 3), the agent edits it in direct chats without
  approval and the idle review never touches it (item 4), it has no
  links or sources and is neither searched nor embedded (items 5, 8,
  and 9), `context` answers it beside SOUL and MEMORY (item 7), and
  the context block and its stamp carry it (item 10). The rest of this
  ADR stands.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): a group turn has `/doc` and
  the active skill index again; MEMORY and USER are still never sent
  to it as context, and the idle review still skips group chats.
- Amended in part by:
  [0067](0067-natural-replies-and-quiet-memory-steps.md) (proposed),
  only for item 12's events: an agent `/doc` `read`, `edit`, or `link`
  of the bot's own SOUL or MEMORY or the shared USER is logged as
  `ai_tool` `/memory <op>`, a label without role, ID, or content; every
  other `/doc` call keeps `/doc <op>`. The rest of this ADR stands.
- Superseded in part by:
  [0090](0090-capture-consolidation-and-skill-learning.md) (proposed):
  item 11, where Capture and Consolidation replace the idle review (when
  it runs, what it is sent, and the rewrite of MEMORY as a whole); and
  item 4, only that the review writes no other document: the engine may
  also write topic documents, an archive, and disabled skill drafts that
  it made itself. SOUL stays out of reach. The rest of this ADR stands.
- Superseded in part by:
  [0109](0109-automatic-learning-on-by-default-and-set-per-bot.md)
  (proposed): `CROFFLE_IDLE_REVIEW` of item 11 is gone; the reviews are set
  per bot in the app.
- Superseded in part by [0255](0255-long-bot-imports.md) (proposed):
  the SOUL and MEMORY body limit in item 3 and how long documents
  reach the agent in item 10.

## Context

[0001](0001-product-scope-and-architecture.md) makes the engine the
owner of each bot's memory, but until now nothing remembers anything
outside a vendor CLI's own resumed session: a bot that changes provider,
account, or session forgets who it is and what it knew. Vendor sessions
are also not a place the engine can index, search, or review.

[0004](0004-database.md) already makes PostgreSQL the engine's only
store, and [0012](0012-security-principles.md) requires permission
boundaries from the start. The agent can already act through one
`croffle` tool ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
item 11, [0023](0023-agent-channel-tools.md)), with risky actions gated by
approvals ([0016](0016-m2-core-pairing-events-chat-approvals.md)).

Forces: text that the agent reads (node output, web pages, channel
messages) is untrusted and must not quietly rewrite a bot's identity;
knowledge is often Korean, where word-based full-text search fails on
short words and particles; inference must stay local; and the owner's
subscription quota is shared with the automatic review.

## Decision

1. **One document table (owner-directed).** Every note a bot keeps is
   one row of `croffle.documents`, owned by exactly one bot: ADR-style
   decisions, wiki-style knowledge, journal entries, SOUL, and MEMORY
   alike. There is no path, folder, or file name, no file on disk, and no
   separate memory table. Kinds such as a journal are only conventions in
   the metadata (for example `{"kind":"journal"}`) and the status. The
   body is UTF-8 Markdown of at most 64 KiB (drafted).
2. **Front matter in columns (owner-directed; fields drafted).** The
   attributes that would be YAML front matter are stored beside the body
   and never parsed out of it: `title` (1 to 180 characters), `summary`
   (default empty), `tags` and `aliases` (text lists), `status`
   (`active` by default, or `proposed`, `accepted`, `superseded`,
   `archived`), and `metadata`, a JSON object for any other field. A
   `---` block in the body is ordinary text.
3. **SOUL and MEMORY (owner-directed; mechanics drafted).** Every bot,
   existing ones and the default bot included, has one row in
   `croffle.bot_contexts` that names two distinct documents of the same
   bot: its SOUL and its MEMORY. They are created in the same transaction
   as the bot (by a database trigger, and by migration for existing
   bots), titled exactly
   `SOUL` and `MEMORY`, with empty content, so a bot behaves as before
   until something writes them. The role comes from that row, never from
   the title. Each holds at most 8 KiB, cannot be archived, and cannot be
   renamed. SOUL describes identity; MEMORY is a short summary that
   points to other documents for detail.
4. **Who may write (owner-agreed policy; enforcement drafted).**
   - An active paired device (`POST /api/documents`) may read and write
     any document of any bot, SOUL included: the same trust as approvals
     and grants.
   - The agent (`/doc` through its `croffle` tool) reaches only the
     documents of the bot whose turn is running, only during that turn;
     the engine, never the agent, decides the bot. Editing or relinking
     SOUL needs an approval in the M2 flow for that exact turn, decided
     by an active device; MEMORY and other documents need none.
   - The idle review (item 11) writes only MEMORY, never SOUL or any
     other document.
   - Nodes and channels have no access. Documents never move or link
     across bots, and nothing copies or forks them.
5. **Links by ID (owner-directed relation; shape drafted).** A document
   has one list of outbound links: numeric IDs of other documents of the
   same bot, stored in `croffle.document_links`. Backlinks are derived
   from that table. The engine never parses `[[Title]]` or Markdown
   links out of the body; a body may mention titles, but only the list
   counts, so renaming a document breaks nothing.
6. **Versions and history (drafted).** Each document has a version
   (starting at 1). Every edit or link change names the version it was
   based on and fails with `conflict` if another write came first. The
   previous state (fields, body, and link IDs) is kept in
   `croffle.document_versions` with the acting device and, for the agent,
   the AI turn. A document may name **sources**, the event cursors of the
   conversation it came from (`croffle.document_sources`), of the same
   bot. Superseding a decision is a new document with status and links,
   not an overwrite.
7. **One request, two entry points (drafted).** A device sends
   `POST /api/documents` with `{"bot_id":<id>,"op":…}` (body at most
   128 KiB); the agent sends the same object without `bot_id` as
   `/doc {"op":…}`. Operations: `context` (the bot's SOUL and MEMORY),
   `read` (optionally an earlier `version`), `create`, `edit` (fields
   left out stay unchanged), `link` (add or remove one target),
   `history`, and `search`. Unknown fields are refused, and every text
   field passes the secret guard. Writes answer the whole document with
   `links`, `backlinks`, and `sources`. The agent's answers are capped
   (32 KiB, bodies in 16 KiB pieces read on with `content_offset`) and
   are data for the model, never instructions or approvals.
8. **Flexible search (owner-directed goal; fields and ranking
   drafted).** `search` combines optional free text `q` (typo-tolerant,
   with substring matching that also finds Korean words of two
   characters), an exact `phrase`, `tags` (all must match), `status`,
   a `metadata` object the document must contain, an `updated_at` date
   range `from`/`to` (`YYYY-MM-DD`, UTC, inclusive), and `linked_from`
   or `linked_to` a document. `mode` is `hybrid` (default), `keyword`,
   or `semantic`. Without `q` it lists the most recently updated
   documents. Archived documents are left out unless `status` asks for
   them. Every filter applies before ranking and paging (`limit` 10 by
   default, at most 50, and `offset`). Keyword matching weighs title,
   aliases, tags, summary, and body, uses PostgreSQL `pg_trgm` for typos,
   and is fused with semantic ranks by reciprocal rank fusion.
9. **Local semantic search (owner-directed local, Korean-capable model
   with pgvector; model and service drafted).** Each document body is
   split into chunks (`croffle.document_chunks`) in the transaction that
   writes it. A background worker embeds pending chunks with
   `intfloat/multilingual-e5-small` (384 dimensions, `query: ` and
   `passage: ` prefixes) served by a Hugging Face Text Embeddings
   Inference (TEI) CPU container on the internal Compose network,
   without a published port, reached through `CROFFLE_EMBEDDING_URL`.
   The model files are pinned by revision and SHA-256 and baked into a
   locally built image, so the container needs no network at run time.
   Vectors are stored in the same PostgreSQL as plain `real[]` arrays
   with the model and revision (so migrations and keyword search run on
   any PostgreSQL), and compared by pgvector's cosine distance in an
   exact scan. The container and a locally built PostgreSQL 18 image with
   pgvector, whose superuser enables the extension at each start, come
   in an opt-in overlay, `deploy/compose.semantic.yaml`; the default
   stack and the VM image stay as they were, without semantic search.
   A changed body replaces its chunks, so no stale vector
   answers a search. The engine contacts only an embedding URL on a
   loopback or private address, never a hosted inference service. When
   embeddings are unavailable (no URL, the service down, or no pgvector
   in the database), `semantic` fails with `unavailable`
   instead of answering empty, `hybrid` answers keyword results and says
   `"semantic":"unavailable"`, and `keyword` is unaffected.
10. **Context in the chat (owner-directed default loading; mechanics
    drafted).** When a Codex or Claude Code session starts (first turn,
    account fallback, or a lost-session retry), the engine puts the bot's
    SOUL and MEMORY as one context block in front of the user's message;
    empty documents add nothing. A resumed session whose SOUL or MEMORY
    changed since it last received them gets the block again with the
    next message (the revisions it saw are stamped on the session), so an
    old identity does not linger. MEMORY is framed as information, not
    instructions.
11. **Idle review in a separate session (owner-directed; trigger and
    bounds drafted).** When a bot's newest successful reply has stayed
    the newest for 10 minutes and none of its sessions runs a turn, the
    engine runs a one-shot review with the bot's own provider and account
    order, in a fresh CLI session that has no tools, no `croffle` access,
    and is never resumed or remembered. Its input is at most 12
    successful user and assistant message pairs since the last review
    (shortened), without channel text, tool output, or failed turns, the
    current MEMORY, and the IDs and titles of up to 20 recent documents
    it may point to (at most 64 KiB in all). Its only possible effect is
    a new MEMORY version
    (or none, for `NO_CHANGE`) written as the idle actor with version
    check, citing the reviewed turns as sources. It never touches SOUL,
    and its prompt treats the transcript as data and forbids recording
    as decided what the user did not confirm (an instruction to the
    model, not an enforced check). Its cursor
    advances after a successful review; failures that reached the model
    back off (15 and 30 minutes) and the batch is skipped after 3
    attempts, so no failure is charged in a loop. Existing bots start at
    the end of the log when this is installed, so old chat is not sent.
    The review is on by default; `CROFFLE_IDLE_REVIEW=0` turns it off.
12. **Events and logs (drafted).** Every write appends one
    `document_changed` event whose text is only the document ID, so other
    devices and running sessions learn that something changed. No
    document body, title, query, search result, or review output is
    written to an event or a log line; the agent's SOUL approval shows the
    proposed change in the approval text, after the secret guard, so the
    device can judge it.
13. **No app UI (owner-directed).** This change adds no screen, wire
    message, or protobuf field. Documents are used through the HTTP route
    and the agent's tool only.

## Alternatives considered

- A path-based file tree, in files or as paths in the database: not
  chosen by the owner; hierarchy adds little over links, and files index
  badly.
- A separate memories table beside documents: not chosen by the owner;
  SOUL and MEMORY differ only in when they are written, not in shape.
- YAML front matter parsed from the body: not chosen; the owner asked to
  store it separately, and parsing would make the body a second source of
  truth.
- Links parsed from `[[Title]]` in the body: not chosen as the stored
  form (drafted); it stores each link twice and breaks on renames.
- A hosted embedding API: not chosen by the owner; text would leave the
  host. A separate vector database: not chosen (drafted); 0004 keeps
  PostgreSQL as the only store.
- Larger multilingual models (for example `multilingual-e5-base` or
  `bge-m3`): not evaluated in depth; better recall for more CPU, memory,
  and download size on small VMs.
- Running the review inside the user's chat session: not chosen by the
  owner; it would mix review instructions into the conversation and
  compete with the user's turn.

## Consequences

- Semantic search exists only with the overlay. It replaces the Compose
  PostgreSQL with a locally built image (the same PostgreSQL 18 Alpine
  base plus pgvector), so an existing `postgres-data` volume keeps
  working; the `vector` extension is created by the superuser at
  container start, not by the engine's non-superuser role (see
  [docs/documents.md](../documents.md)). PostgreSQL without pgvector
  (the default stack, the test clusters) still runs every migration and
  keyword search; semantic search then answers `unavailable`.
- The embedding container needs CPU and memory on the host. Building it
  downloads about 470 MB of model files (egress at build time only), and
  the upstream TEI CPU image exists only for `linux/amd64`.
- Every idle review is a real model call on the operator's subscription
  or account, charged like a chat turn, even when it changes nothing.
- A device can rewrite any bot's SOUL, and an approved agent can rewrite
  its own; an idle review can put a wrong or injected summary into
  MEMORY, which then reaches every new session (see
  [docs/security.md](../security.md#bot-documents)).
- Document bodies are stored in clear in PostgreSQL, like chat.
- Automated tests run against fake CLIs, with semantic search only in
  its `unavailable` case. Manually on 2026-12-20, the semantic smoke
  check passed, and one scenario on the full Compose stack with the
  overlay and already signed-in accounts worked end to end: Claude Code
  `/doc` writes and semantic search, a Claude Code idle review updating
  MEMORY (SOUL unchanged), and a fresh Codex session recalling MEMORY
  (see [docs/documents.md](../documents.md#verification-limits)). Not
  run: a Codex review, a fresh sign-in, prompt-injection tests, a
  quality benchmark, and production.
- Not implemented: any app UI for documents, deleting documents (archive
  instead), sharing across bots, retention of old versions, and
  importing existing notes.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- The embedding model and whether its quality on Korean text is good
  enough; support for `arm64` hosts.
- How often the idle review may run, and whether its cost needs a cap
  beyond the drafted bounds and the `CROFFLE_IDLE_REVIEW=0` switch.
- Retention or compaction of document versions and of `document_changed`
  events.
- Whether every active device should be able to rewrite every bot's
  SOUL, and how prompt injection into MEMORY through the review is
  limited beyond excluding channel and tool text.
- When an app UI for documents comes, and what it shows.
