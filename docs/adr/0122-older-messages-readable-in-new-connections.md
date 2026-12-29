# 0122 — Older messages readable from the start in new Discord and Slack connections

- Status: proposed
- Date: 2026-12-23
- Deciders: project owner
- Owner direction, 2026-12-23 (summarized from Korean): told that "Read
  platform history" and "Read history" both start off, the owner asked for
  them to be on by default.
- Drafted for this change and not approved by the owner: that this covers
  new connections only, that "Read history" goes to the answering bot alone,
  and that the engine's own defaults stay closed.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Supersedes, in part, for new Discord and Slack connections only:
  - [0115](0115-read-older-discord-and-slack-messages.md) item 2, only that
    both permissions start off;
  - [0097](0097-open-defaults-and-live-context-in-channels.md) item 1, only
    that the grants of bots start empty.
- The texts of these ADRs are not rewritten beyond a note.
- Superseded in part by [0128](0128-answering-bot-reads-stored-channel-messages.md)
  (proposed): only the answering-bot `read` grant described here; managed
  `recent` access now follows the current answering bot without a grant.
  Platform-history `history` stays as described.
- Amended in part by: [0318](0318-channel-send-and-limit-defaults.md) (proposed), only that the answering bot of a new connection gets no **send** or **react** (item 1), and that `grants` missing in the request that creates one mean none (item 3). The text below is unchanged.

## Context

0115 lets the AI read messages from before a connection existed, with two
permissions: the rule `platform_history` for answers to people on Discord
and Slack, and the grant `history` for a bot asked in the app or by a
schedule. Both started off, apart from the other context settings of 0097,
which start on. A new bot therefore could not say what was decided last
week until the user had found two switches on two tabs.

## Decision

1. **Both are on for a new Discord or Slack connection.**

   | Permission | New connection |
   |---|---|
   | `platform_history` ("Read platform history") | On in the rules for all channels |
   | `history` ("Read history") | Granted to the answering bot chosen when the connection is made, and to no other bot |

   The answering bot gets no **send**, **react**, or **read** with it. It
   can still not write first.

2. **The user can turn off each one alone.** "Read history" is a box under
   "On its own" in "Add channel", checked at first, and later on the "Bots"
   tab. "Read platform history" is a switch on the "Answers" tab. What was
   turned off stays off.

3. **The defaults are sent, not assumed.** The app sends both when it
   creates a connection, and the guide for `/manage` has them in its
   settings for a new one. In the engine a missing field still means off:
   for `POST /api/channels`, a `save` or `patch` of `/manage`, a stored
   configuration, and a channel's own rules.

4. **Nothing existing changes.** Saved connections keep what they have, and
   one stored without these fields counts as off. There is no migration.
   Webhooks have neither permission.

5. **Changing the answering bot works as in 0115.** `platform_history` is
   turned off in all rules, and grants stay: the earlier bot keeps "Read
   history" until it is taken away, and the new one does not get it.

What each permission reaches, the limits, and the checks of 0115 stay.

## Alternatives considered

- **Turning both on for existing connections.** Not chosen: they were off
  there, and an existing consent would silently grow.
- **Changing the engine's own defaults.** Not chosen: a stored configuration
  without the fields would be opened by an update.
- **"Read history" for every bot.** Not chosen: the other bots have nothing
  to do with the connection until the user says so.
- **"Read recent" as well.** Not chosen: it was not asked for.

## Consequences

- A new bot can answer from before it was added without further setup.
- **More text reaches the AI vendor without a separate choice,** written
  by people who may not know of the bot. Whoever adds a connection should
  tell them, or turn the permissions off.
- With the open defaults of 0097, everyone who may talk to the bot in a
  channel can ask about that channel's past, also where the platform hides
  older messages from them.
- In the app the answering bot can read every channel the connection allows,
  without an approval, while it has its other tools. Hidden instructions in
  old messages matter more there.
- After a change of the answering bot, the new one reads no older messages
  until the user turns that on again.
- Not verified: no real Slack or Discord was used.

## Open questions

- Whether this ADR is accepted.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
