# 0414 — Private chat reactions

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner (direction); implementation details below are drafted
- Extends [0403](0403-friend-and-group-chats-in-the-chat-log.md) and
  [0415](0415-room-reactions.md)

## Context

The owner directed one-to-one reactions, natural bot use and any emoji (items
23–25). A user's reaction must reach paired devices and the bot's next turn,
without starting a turn itself. New UI still needs owner confirmation.

## Decision

**Drafted implementation:** append private `chat_react` deltas to the existing
workspace event log; migration `0207` adds an index, not a table. `ChatReact`
acts as the paired user in their own private one-bot chat. The bot acts only as
itself through `/reaction`. Private multiple-bot groups and channel-only chats
are excluded. Private Ask uses the room protocol in [0415](0415-room-reactions.md),
not `ChatReact`; the human bot owner remains excluded.

Use the existing quote reader's visible messages. Archived chats refuse writes;
hidden chats stay hidden. Reply aliases share the displayed part's canonical
cursor, limits and removals, not the whole-turn root. Only that target carries
`chat_reactions`; replay applies newer deltas only. Fork remaps targets;
rewind/undo follow target visibility. The precise fields, cursor rules and
method numbers are in [the RPC contract](../rpc.md#private-chat-reactions).
Shared emoji and active limits follow [0415](0415-room-reactions.md); private
reactions have no room-style lifetime-change limit. Satisfied adds/removes do
not append an event.

`/reaction add|remove <emoji> [<cursor-or-post-id>]` is scoped to the current
chat. The runtime defaults to the current question, including steering updates.
Existing platform `/react` stays separate. No new approval category/card;
active-turn, device, visibility and membership checks remain. Success is quiet,
without `ai_tool`/`result`. Reactions never replace needed answers or conceal
failures. Private Ask keeps its existing answer protocol.

The next own-chat turn gets up to 32 latest user deltas since the prior
`ai_started`, in order and bounded by the current turn. Only visible target
IDs, emoji and `on`, not quoted text or other chats, become untrusted context;
no new turn, approval or automatic memory write. On-demand guidance encourages
sparing, natural use and preserves the always-loaded `memory.md` 12 KiB cap.

## Alternatives considered

A new table was allowed but unnecessary. Reusing platform `/react` collides
with its syntax; waking a turn for every reaction adds unwanted work.

## Consequences

Update engine, served web assets and installed clients together; reload tabs.
Old strict decoders can close on new fields/events. Back up before migration;
no downgrade against a newer database. Backend/tool and minimal decoding only,
no new picker, menu or screen. This ADR is not verification evidence.

## Open questions

Owner acceptance of drafted details and UI designs; see [context](../../CONTEXT.md#current-status).
