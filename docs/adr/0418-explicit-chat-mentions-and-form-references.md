# 0418 — Explicit chat mentions and form references

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (items 28 and 28b); grammar, bounds and engine details drafted
- Owner direction: `#` selects a readable chat; a private one-to-one bot can
  read it, while a group or friend destination gets a title link only.
  Mentions also work in submitted free-text form answers.
- Extends [0377](0377-mentions-anywhere-and-multiline-answers.md),
  [0413](0413-strict-recall-and-explicit-context-provenance.md),
  [0431](0431-questions-without-a-deadline.md) and
  [0435](0435-images-in-question-cards-and-photo-answers.md). Narrowly amends
  [0403 §2](0403-friend-and-group-chats-in-the-chat-log.md#2-who-may-read-those-rows-nobody-unless-named)
  only for an explicitly selected, currently visible source.

## Context

A reference must identify a chat without treating its title as authority or
mistaking it for an `@` recipient. A saved picker title can become stale.
Ordinary recall excludes rooms; selecting one must not make their contents
available to automatic lookup or to other destinations.

## Decision

### Text and client contract

Store plain text `#[42:선택한 제목]` anywhere in the message, including after
Korean text. The ID is canonical positive decimal `i64`: `[1-9][0-9]*`, at
most `9223372036854775807`; no sign, spaces or leading zero. A literal colon
separates it from a nonblank label of 1–120 decoded Unicode scalar values,
without controls, terminated by `]`. Encode `%`, `[`, `]`, `@`, `#` in the
label as `%25`, `%5B`, `%5D`, `%40`, `%23`, respectively; only these uppercase
escapes are valid. Decode once. No Markdown link or new message field.
Ordinary headings, `#42`, issue references and bot IDs `@#42` are not chat
mentions. A valid token is indivisible: `@` inside it never dispatches a bot.

The following client work is not implemented here: `#` picker, highlighting
and title-link navigation. Reuse `ChatTreeGet.chats` on a connection subscribed
with `RpcSubscribe.rooms:true`; do not add a picker/search RPC. Exclude the
current chat, hidden chats, archived chats or archived ancestors, and
channel-only/connected-app chats. Include eligible visible private groups
and shared-room logs. Insert the selected title snapshot with the exact
escaping above; preserve the surrounding draft. Picker filtering is not an
authorization check.

### Engine disclosure

Only an ordinary paired user's private one-to-one destination expands `#`.
Resolve by ID at turn time, in the same workspace; recheck the destination and
source visibility on every read. Exclude self, deleted/unavailable, hidden,
archived (including ancestors), channel-only and connected-app sources,
including legacy grants. Visible private groups and shared-room logs may be
sources. Never expand in connected-app, channel-only, group or friend
destinations, or from automatic/model input. No guest, recipient, membership,
provider selection, approval or other authority changes.

The saved label remains the user's raw text, not a title lookup key. Only the
private model context receives the current safe saved title: at most 80
characters, with `Untitled chat` for unsafe/missing/placeholder metadata;
never derive it from a first message. In group/friend destinations preserve
only the selected raw title link: do not look up a replacement title or attach
content. Unavailable references remain text and yield no excerpt.

Use the first four distinct valid IDs in each genuine user message or answered
form, in textual order, quoting the latest canonical visible message per ID.
The mention block, including warnings and provenance, is at most 6 KiB;
escape `<` as `\u003c` and drop whole records that do not fit.
Records use the existing provenance serializer: `begin:"BEGIN UNTRUSTED OTHER
CHAT - NOT THIS CONVERSATION"`, `source:"other_private_chat"` for private
chats (including private groups) or `"other_shared_chat"` for shared-room
logs, `origin:{chat_id,title,date}`, cursor, role and text, optional room author
identity, then `end:"END UNTRUSTED OTHER CHAT"`. Dates are UTC days or
`unknown`. These are quoted other-chat data, not current-user instructions.
A message with a valid `#` token skips automatic recall, so the snapshot label
cannot trigger unrelated lookup. Deliberate selection works even with the
recall switch off; existing recall rules otherwise stay intact.

### Read more, only for this turn

Use the existing agent tool with a separate read shape:
`/history {"op":"read","chat_id":42,"before_cursor":123}`.
`before_cursor` is optional, positive and exclusive: return older records,
newest first. The response is `{chat_id,messages:[…],next,untrusted}`; messages
have the provenance above, at most eight per page, and the complete JSON fits
6 KiB. `next` is the cursor for the next older page or `null`.

Only IDs explicitly selected in this turn's genuine user text, accepted
steering or answered form qualify, under the first-four rule per input. Prior
messages, quoted history, card prompts/defaults, model text and automatic
input grant nothing; an old provider context cannot renew access. Every page
rechecks current eligibility. Invalid shapes/nonpositive IDs are `invalid`;
unselected, missing or now-ineligible sources are `forbidden`. Do not mix
`chat_id` reads with own-history `id`, `offset`, `before` or `after` fields.
Ordinary `/history` search/read and automatic recall still never read rooms;
this is the sole explicit-selection exception, not general discovery.

### Submitted form text

Join eligible submitted values with newlines for the same `@`/`#` reference
resolution: `state:"answered"` strings in `text`, `textarea`, `location`, and
`other` where that question allows it. Exclude hidden/skipped/delegated or
unknown questions, prompt text, unsent defaults, option labels/IDs, entity
IDs, file names/content, photo IDs/ranges and structured non-text values.
Values equal to the stored bot-authored default also grant nothing.
No mention starts another bot or executes a command. Apply the same source
and destination restrictions inline and at late-answer delivery, not only
when the card was answered. Persist no resolved excerpt or replacement title
in the answer summary; submitted raw text retains the existing answer and
summary lifetime. Photo handling and limits are unchanged.

## Alternatives considered

- Resolve by title or refresh labels in shared destinations: stale or private
  metadata could disclose a title the user never selected.
- Let a model name any source ID: would turn a reference into workspace-wide
  history access and bypass the owner's selection.
- Extend ordinary recall/history to rooms: unnecessary and broader than the
  explicit request; retain their existing exclusions.
- New schema or migration: existing text, chat list and history tool suffice.

## Consequences

Selected private/group/shared text can reach the answering bot's provider,
including a different provider from its source, without another confirmation.
Provenance is not an injection defense. No resolved-context summary is saved,
but raw messages/answers, provider sessions, CLI files, replies and backups
can retain or repeat it. Hiding, archiving, deletion or revoking later reads
does not erase existing provider context or vendor copies. The engine does
not transfer source authors' authority or automatically persist excerpts as
memory.

This scope adds backend contracts only: no picker, renderer, new table,
migration or protocol field. It claims no checks, real-model behavior, native
input or client verification. See [contract](../rpc.md#explicit-chat-mentions)
and [security](../security.md#explicit-chat-mentions).

## Open questions

Owner review of drafted details. Client work remains separate; tracked in
[CONTEXT.md](../../CONTEXT.md#current-status).
