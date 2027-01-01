# 0412 — Persona-aware Organize and automatic filing

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner
- Owner direction (3–4): use bot personality/information; allow two loosely
  related chats to group, automatic new folders and moves of earlier machine
  placements; keep undo and protect manual placements/pins.
- Drafted: bounds, eligibility, prompt fields, concurrency and undo discovery.
- Amends [0155](0155-organize-with-bounded-chat-context.md),
  [0176](0176-organize-by-chat-and-folder-topics.md),
  [0211](0211-organize-folders-first.md),
  [0225](0225-organize-into-existing-subfolders.md) and
  [0383](0383-first-message-title-and-filing.md); supersedes
  [0391](0391-strict-filing-and-a-folder-with-the-title.md) in part.
  Existing-folder matching remains specific, not a broad shared field.

## Context

Organize lacked bot identity and could not reconsider machine placements.
Automatic filing could not create folders; undo assumed every source was root.

## Decision

### Helper inputs and manual Organize

Reuse the workspace's existing helper/account: one-shot, no tools or stored
provider session. It may differ from the bot's provider and uses its quota.
Bot profiles are quoted descriptive data, never helper instructions:

| Profile source | UTF-8 bound before JSON escaping |
|---|---|
| Roster name | 256 bytes |
| Actual linked SOUL summary | 384 bytes |
| Actual linked SOUL identity/personality/instructions | Remaining profile space |
| Combined profile, including labels | 1536 bytes |

Credential-check complete fields before truncation, normalize controls and
keep safe fields independently. Never include MEMORY, USER, settings, logs
or unrelated documents. The guard is not a privacy or injection boundary.

Manual Organize offers at most 150 eligible chats, loose or machine-filed,
with up to three bot profiles and three user excerpts of 200 characters
per chat, plus existing title/topic inputs. Only loose connected-app chats
remain eligible, by safe saved title: no bodies or message-derived topics.
Exclude shared rooms, pinned/hidden/archived/channel-only chats, archived
ancestry and every manual placement, including creation inside a folder.
A saved reorder alone is not manual placement. The prompt stays within
64 KiB, including 8 KiB of folder data; profiles/excerpts shrink to fit.
The multi-chat batch explicitly has no current conversation/message. Quoted
lines add `begin_other_chat:"BEGIN OTHER CHAT (NOT this conversation)"`,
`source_title` (guarded saved title or `Unknown saved title`),
`dates_utc` (first and each retained recent excerpt's UTC day, else `unknown`)
and `end_other_chat:"END OTHER CHAT"`, retaining `first`/`recent` fields.
At extreme prompt pressure, omit a titled chat's quotations/provenance
together; untitled chats retain at least one marked first character.
Never send unmarked fragments or exceed the existing caps.

One chat can join a numbered existing destination up to eight levels deep,
only for the same project/product/specific topic. Two loosely related chats
can make a new root folder. Title collisions never silently fill an existing
folder; the local title-word fallback creates new folders from loose chats
only. Moving an already-filed chat requires a helper choice.
A current-parent choice is a no-op. An optional prompt-local `folder` hint
identifies the offered current parent when space allows.

At filing, recheck chat snapshots and source/destination path IDs, titles,
parents and visibility under the tree lock. Concurrent manual choices win.
Keep the existing second press and stable folders-first sibling ordering,
preserving shared rooms without disclosing or filing them.

### Automatic first-message filing

Keep `AutoOrganizeGet`/`AutoOrganizeSet`, `{"enabled":bool}`, default on.
Off disables naming/filing, not manual Organize. A changed setting invalidates
pending work; turning on does not replay missed first messages.

The same title request receives an opening message (4000 bytes, no node
action), up to 100 folder paths (4 KiB), 64 newest eligible other-chat titles
(8 KiB, no bodies), and profiles of the lead plus up to two members. The
whole prompt stays below 64 KiB. Numbers are prompt-local, not database IDs.

Accept title plus `folder:n` and optional `chats:[…]`, or `new_folder:"…"`
and at least one other chat: two total. A new root name is at most 40
characters. Automatic filing excludes primary and connected-app chats as
well as the manual exclusions above. It may move earlier machine placements
but never sorts or adds a helper request. Chat membership is immutable;
recheck active chats, source ancestry, destination, device and first
message under lock. Unusable, stale or full
filing preserves a valid title; manual renames/placements win.

### Undo and upgrade

Migration `0217` adds `previous bigint[]` (default empty) and `automatic
boolean` (default false) to existing `chat_organized` rows; no table or
workspace-boundary change. Prior-parent entries align with moved chats;
null means root, and legacy empty arrays mean all sources were root.

Retain the latest manual undo independently of each automatic filing for
one hour. `ChatTreeGet.auto_organize_undo_ids` lists **all** unexpired
automatic IDs newest first, omitted when empty. Some may conflict; a stale
newer record never masks an older usable one. Use existing
`ChatTreeChange` `{"op":"undo_organize","id":<UNDO_ID>}`.

Undo atomically restores prior parent IDs and recorded order, or conflicts
after expiry, consumption, conflicting placement, pin/hide/archive or an
unavailable required folder. It checks current/previous folder visibility
and expected IDs, not a saved previous-ancestry snapshot or preexisting
ancestor titles; a rename alone is not a conflict. Filing-time path
snapshot checks remain stricter. Created-folder removal checks underlying
chat/room references, including hidden/retired/closed ones, to avoid orphaning
items.
No automatic-undo UI is added; see the [RPC contract](../rpc.md#organize-and-automatic-filing).

Use the [normal engine upgrade path](../../README.md#upgrade-and-operation)
and back up first. Automatic filing remains on unless disabled; it can now
move machine placements/create folders and disclose other titles and bot
identity. Undo retracts neither provider disclosure/spend nor topic caches.

## Alternatives considered

- Full Organize for each new chat: unnecessary broader sampling/sorting.
- Override manual placement or silently undo later choices: causes flapping.
- New undo table or screen: reuse existing records/RPC; no new UI authorized.

## Consequences

More private metadata reaches the helper; bounded recent titles can still
miss useful groups and model matching can be wrong. Backend-only changes;
no verification result, real-model quality or migration rehearsal is claimed.

## Open questions

Owner review of drafted details; any automatic-undo presentation needs design
approval.
