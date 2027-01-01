# 0413 — Strict recall and explicit context provenance

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner
- Owner direction (35): stricter automatic matches, unmistakable other-chat
  title/date and NOT-this-conversation begin/end boundaries; investigate real
  session/cache leakage. Korean matching matters.
- Owner direction (37): question cards may hide preceding prose/tables;
  everything needed to answer belongs inside the card.
- Drafted: matching thresholds, source fields, framing and regression scope.
- Supersedes [0263](0263-recall-notes-and-other-chats.md) in part; extends
  [0039](0039-agent-history-task-skill-and-node-tools.md),
  [0045](0045-check-back-reminders-and-work-between-bots.md),
  [0278](0278-notices-between-chats.md) and
  [0116](0116-the-ai-asks-the-user-with-ask.md). Permissions, source exclusions,
  recall switch and delivery policies remain.

## Context

A shared word or title/embedding-only note match could attach unrelated
material. A warning around a whole block did not identify each excerpt.
Notices, handoffs and learning/helper prompts also carry cross-chat text.

## Decision

### Matching

Automatic chats/active learned notes need two distinct boundary-aware exact
content terms covering at least half the retained query, or a whole
structured identifier such as `KR-77-3105` or `v2.3.1`. Retain at most eight
terms after general request-root/ending filtering and grammatical-variant
deduplication: English s/es and recognized Korean suffix variants count as
one subject, not two. With fewer than two distinct forms and no structured
identifier, skip both automatic lookups. Credential-check the complete
input once before either lookup. Case folding and recognized Korean
particles/copulas/noun-plus-하다 endings are supported, not general morphology,
compound splitting, fuzzy spellings or arbitrary substrings. Identifier
punctuation normalizes to spaces; punctuation variants can coincide, but
different numeric suffixes cannot.

Chats match message content. Notes match title plus one body line, with at
least one body match; unrelated lines do not combine. No automatic embedding,
title-only or alias-only recall. Dream and explicit `/doc` search are unchanged.
Explicit `/history` recall remains broader one-term/substring discovery with
the same source exclusions. Missing paraphrases, typos and standalone topic
names is intentional: prefer no excerpt over a weak match.

### Provenance and limits

Keep `<croffle-recall>` warning/escaped JSON lines within 6 KiB, notes within
3 KiB, at most four notes/four chat excerpts, inside the existing 48 KiB
input budget. Provenance consumes that space; drop whole excerpts that do
not fit and escape `<` in data.

| Source | Fields |
|---|---|
| Other private chat | `source:"other_private_chat"`, safe `title`, UTC message `date` or `unknown`, `role`, `snippet`, optional `reply` |
| Learned note | `source:"learned_note"`, `note`, `date:"unknown"`, `text` |

Each object has `begin:"BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"`
and `end:"END UNTRUSTED OTHER CHAT"`; notes substitute `LEARNED NOTE` for
`OTHER CHAT`. Missing/unsafe chat titles use `Unknown chat title`. Notes
are saved information, not exact quotations from an identified chat; never
invent their source date from a document update. Explicit recall has the
same provenance. See [examples](../documents.md#recall-notes-and-other-chats).

Other model ingress—including notices/wakes, handoffs, learning, managed
history and external channel reads—gets source labels, not current-user
framing. Own-history/handoff rereads and saved documents remain distinct
saved data. External sources retain real platform/room identity and
timestamp units, never invented local IDs. Non-recall titles come only
from saved metadata, capped at 80 characters; unsafe/missing/placeholder
titles become `Untitled chat`.

Keep metadata with partial pages and inside existing caps: notices
1 KiB/16 unread, live channel history 16 KiB, stored recent 32 KiB and
learning prompts 64 KiB. Preserve IDs/dates/cursors when trimming channel
text. Missing handoff provenance fails closed; only engine-detected
truncation creates report pointers. Manual Organize has no current chat
and drops optional quotations/provenance together ([0412](0412-persona-aware-organize-and-automatic-filing.md)).
Consolidation has no model call. Permissions/events are unchanged; labels
grant no access and cannot prevent injection. Exact fields and saved-data
distinctions are in [the tool reference](../documents.md#model-side-source-labels).

### Isolation and upgrade

The audit found no concrete routing defect; no production session/cache
change, purge or schema change was made. Resume/store and continuation stay
scoped to workspace/chat/AI account; warm checkout additionally matches bot,
profile, remote session and options. Member runtime homes/caches are separate;
helper/review runs do not resume and MCP transport sessions are per operation.

Added regression cases cover independent same-bot chats for both providers,
runtime recreation, lost-session recovery without altering the other chat,
and warm checkout across chats/workspaces. Existing provider sessions can
retain old wrongly attached recall. Disabling recall stops future lookup;
a fresh private chat starts a separate provider session, not erasure of
history or vendor copies. Fork/compaction behavior is unchanged.

### Self-contained ask guide (37)

The guide requires answering context, tables, choices and comparisons inside
the card's descriptions/options/details, never dependent on "the table above".
Keep request/answer limits, the 16 KiB escaped guide page and the existing
12 KiB always-on guidance/description test budget. No new renderer,
UI or guide allowance; guidance cannot guarantee model compliance.

## Alternatives considered

- Disable recall: the owner requested stricter selection, not removal.
- Keep weak matches behind a warning: does not fix unrelated attachments.
- Purge all sessions or redesign cards: not implemented; neither is required
  for these backend changes and neither erases vendor copies.

## Consequences

Fewer weak matches and more prompt space spent on provenance can reduce useful
recall. Old private text can still reach providers while recall is on;
archiving/forgetting is not erasure. Models may still misunderstand or follow
injected text. No new UI/table/migration for this ADR. Historical 0263 quality
measurements describe the old matcher; no checks, real-provider behavior,
vendor cache internals or new precision measurements are claimed here.

## Open questions

Owner review of drafted thresholds/framing; real-model precision and missed
matches may warrant a separately reviewed adjustment.
