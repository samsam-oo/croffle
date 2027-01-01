# 0414 — Private chat reactions

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner (direction); implementation details below are drafted
- Extends [0403](0403-friend-and-group-chats-in-the-chat-log.md) and
  [0415](0415-room-reactions.md)

## Context

The owner directed one-to-one reactions, natural bot use and any emoji (items
23–25). A user's reaction must reach paired devices and the bot's next turn,
without starting a turn itself. The owner confirmed the drafts of the app on
2027-01-01: the same six quick reactions always, and all emoji behind them.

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

### In the app

The owner confirmed: a long press shows 👍 ❤️ 😂 😮 😢 🎉 and a plus over the
message, a right click has them as its first line, and the bar below a message
starts with **React**. The plus opens every emoji: a sheet on a phone, a panel
beside the message on a computer, with a search, those last used, and the
groups. Reactions stand right below the bubble, one's own with a border; a
press takes one's own back. A one-to-one chat shows no number.

Drafted:

- A reaction shows from the press on. It stays until the log has it, and goes
  with a reason where the engine refuses it, without a connection, or past
  eight. Of several presses of one emoji the last counts, one request at a time.
- An archived chat and a group of the user's own bots show reactions and take
  none, as the engine does.
- The emoji, with their English and Korean names and search words, are made
  from `emojibase-data` 18.0.0 (MIT) and Unicode's CLDR (Unicode License v3) at
  build time. They are a file of their own (about 300 kB, 100 kB compressed)
  that loads with the first panel from the same server; nothing else is asked
  for. The pictures are the device's own. Emoji of versions that the device
  does not draw are left out.
- The sheet drew a heart as the third group and no flags. Unicode has the hearts
  among the smileys, so the third tab is animals and nature, and the flags
  follow the symbols under the last one.
- A hand beside the search sets one skin tone for all. Two people with different
  tones cannot be picked.
- The last eight emoji and the tone stay in the browser. An app whose webview
  forgets its storage starts without them.

## Alternatives considered

A new table was allowed but unnecessary. Reusing platform `/react` collides
with its syntax; waking a turn for every reaction adds unwanted work.

## Consequences

Update engine, served web assets and installed clients together; reload tabs.
Old strict decoders can close on new fields/events. Back up before migration;
no downgrade against a newer database. This ADR is not verification evidence.

## Open questions

Owner acceptance of the drafted details; see [context](../../CONTEXT.md#current-status).
