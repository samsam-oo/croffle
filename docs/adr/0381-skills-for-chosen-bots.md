# 0381 — Skills for chosen bots

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner direction in chat, 2026-12-31 (summarized from Korean): a skill must
  be shareable with certain bots, not just with all bots or none.
- Drafted details, not individually owner-approved: the API fields, limit,
  storage, compatibility and mutation rules below.
- Amends [0359](0359-shared-skills.md) in part: the audience, bot access,
  learning visibility and safe compatibility. Activation, title conflicts,
  local overrides and approval policy otherwise stay unchanged.

## Context

A procedure for two bots need not reach every other bot, especially bots made
later. The existing document already has an owner bot, versions and one
activation. Local accounts have separate databases. Rolling engines must not
interpret a chosen audience as all bots ([0004](0004-database.md)).

## Decision

1. A skill has visibility `owner`, `selected`, or `all`. The owner always has
   access. `selected` grants up to 256 distinct existing bots of the same
   workspace; an empty set grants nobody else. `all` includes future bots.
   Grants can include the owner, redundantly. Unknown, retired, nonpositive,
   duplicate and foreign-workspace recipients are invalid.
2. Migration `0175` adds nullable `documents.skill_bot_ids`, without a new
   table or a new owner identity. Existing `shared=false` plus NULL means
   owner-only; existing `shared=true` plus NULL means all. Selected uses
   `shared=false` plus a non-NULL array. The database checks the active roster
   and holds SHARE locks on recipients until commit, conflicting even with
   a non-key retirement update. A CHECK forbids true plus a chosen set.
   Shared-name uniqueness covers both selected and all skills.
3. `POST /api/skills`, backed by the existing domain `execute` method, accepts
   `visibility` and, for selected only, required `bot_ids` on `create`. Legacy
   `shared` is still accepted on create, but cannot accompany `visibility`.
   Omitting both is invalid, preserving the explicit legacy choice. `bot_id`
   must explicitly name the owner for
   owner-only and selected; only all-bot creation may default to the default
   or first bot. The new `visibility` operation takes `id`,
   current `version`, `visibility` and selected-only `bot_ids`. It preserves
   text, versions, activation and owner. Expanding an audience requires an
   enableable procedure, as promotion does; revocation does not. Changing
   to owner-only uses the existing local-name conflict rule.
4. Answers identify `visibility` and `bot_ids` (NULL except for selected).
   The existing API `shared` means selected or all, not necessarily all.
   Device-only `list` accepts `include_private:true` to page all manageable
   skills, excluding deleted owner-only skills; default false keeps the
   shared-only listing and the response stays `{total,items:[Skill]}`.
   Optional `q` searches literal case-insensitive substrings in title,
   summary, content and eligible live bot names before counting/paging,
   enabled or disabled. It is trimmed, 1–256 characters, without controls.
   Legacy app edits and enable/disable leave grants untouched. Legacy
   `promote` on an already selected skill is a no-op; explicit `visibility`
   is necessary to expand it to all. Legacy demote still gives it to one bot,
   including its existing explicit owner-transfer option.
5. Agents retain the existing operations and approvals, without a new bot
   scope-setting operation. Every read, history, update, enable, disable,
   promote and demote, through `/skill` or `/doc`, checks current access.
   Profiles, prompt indexes and Skill Learning use the same predicate.
   Search still excludes shared skills. Learning sees only reachable shared
   titles/summaries, never their bodies, and never changes them. A bot's
   active owner-only skill still overrides a reachable shared one by name.
6. The one activation applies to the current audience. Text changes still
   disable it. Manual enable approval states the owner and selected IDs, or
   all including future bots, and checks both text version and exact audience
   again under the document lock. Revoking the requesting bot while it waits
   prevents the approved operation. Widening by a paired device is itself
   that user's approval; receiving bots' approval settings do not add a card.
7. Retirement removes a chosen recipient with migration `0176`, never
   converts an empty set to all, and never transfers ownership. Selected
   skills, like all-bot skills, survive owner deletion. An orphaned skill can
   be edited by the user or eligible bots, regranted, demoted to a named live
   bot, or archived. Changes announce the document ID with bot 0 as before.
8. Older engines fail closed: selected skills look owner-only and chosen
   recipients temporarily cannot use them. An old engine's promote is
   rejected by the CHECK instead of widening. Activating selected rows also
   requires the new engine's transaction-local scope-aware marker, so an old
   owner-only enable approval cannot activate a chosen audience. Older apps on the new engine
   cannot select recipients and may label a selected skill as shared, but
   their existing save/toggle operations do not expand it. No new UI or
   protocol changes are included.

## Alternatives considered

- A grant table: unnecessary duplication when a bounded closed set belongs
  to one existing owner-bearing document.
- `shared=true` for selected storage: rejected because old engines would
  immediately expose a restricted skill to every bot.
- Copies for each recipient: rejected because versions, activation and text
  would drift and revocation would not revoke the copies.
- New activation per recipient: rejected to preserve the existing one-switch
  and local-override semantics.

## Consequences

The engine/API implement chosen audiences without changing the current visual
workflow. The approved skill-management design is implemented separately. Added DB,
HTTP and agent tests cover grants, revocation, invalid data, migration,
retirement, isolation, learning/index visibility and pending approvals; their
execution is reported separately. Real AI behavior is unverified.

A grant permits shared mutation as well as use, as all-bot sharing did before.
A recipient can edit or disable the procedure for its whole audience. Skills
remain guidance, not permissions. Revocation blocks subsequent access, but
cannot erase text a model already received or prevent an authorized bot from
repeating it in another place. The all-bot sharing risk from 0359 remains.

## Open questions

- Whether these drafted details are accepted.
- Client integration with the separately approved skill-management design.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
