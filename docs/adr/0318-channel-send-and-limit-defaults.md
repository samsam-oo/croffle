# 0318 — Send and React on, and no limits, in new channel connections

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending)
- Owner direction, 2026-12-30 (summarized from Korean): Send, React, and the
  like are on by default; limits start at "No limit" and are set as n messages
  in n minutes instead of only per minute.
- Drafted, not approved individually: the bounds of 1000 messages and 1440
  minutes, that only the answering bot gets the grants, that stored
  connections stay as they are, that incoming webhooks share the default, and
  that the guard of 5 answers a minute for other bots stays.
- Amends in part [0076](0076-channel-connections-owned-by-one-bot.md)
  (proposed), item 6: the limit per minute; and
  [0097](0097-open-defaults-and-live-context-in-channels.md) (proposed),
  items 1 to 3: that grants start empty, and the limits per person and in all.
- Amends in part [0122](0122-older-messages-readable-in-new-connections.md)
  (proposed), items 1 and 3: that the answering bot of a new connection cannot
  send or react, and that the engine reads a missing `grants` as none when a
  connection is created.

## Context

A new Discord or Slack connection was open to everyone, but its bot could not
post or react on its own until the user turned that on, and it answered at most
5 messages a minute per person and 20 in all. The app offered only fixed
numbers per minute, so "100 an hour" could not be set.

## Decision

1. **The answering bot of a new Discord or Slack connection may send, react,
   and read platform history.** The app offers these as on. Where a request
   that creates a connection leaves out `grants`, the engine fills them in for
   the owner bot, with `/manage` before the user reviews the request. `grants`
   that are given count as given, also an empty list. Other bots get nothing.

2. **A limit is a count and a time.** Per connection:

   | Field | Values | Default |
   |---|---|---|
   | `rate` | 0 to 1000 answers in all, 0 for no limit | 0 |
   | `rate_minutes` | 1 to 1440 | 1 |
   | `user_rate` | 0 to 1000 answers to one person, 0 for no limit | 0 |
   | `user_rate_minutes` | 1 to 1440 | 1 |

   At most that many answers are given in any span of that many minutes,
   counted back from now, each limit over its own time. The minutes are kept
   and checked also while there is no limit. A stored connection without them
   counts over one minute.

3. **Incoming webhooks** use `rate` and `rate_minutes` for the events they
   accept and also start without a limit. They still have no limit per person.

4. **Other platform bots stay limited.** Where no limit per person is set, each
   other bot or platform webhook gets at most 5 answers in a minute, whatever
   the other settings are, so that two bots cannot keep each other going. Where
   a limit in all is set, they still get at most half of it. Answering other
   bots stays off at first.

5. **Nothing stored changes.** There is no migration. Saved connections keep
   their limits and grants, and a change of one is saved as sent.

What a grant and an approval allow stays as it is.

## Alternatives considered

- **Opening existing connections as well.** Not chosen: their grants and
  limits are stored choices, and what a bot may do there would grow unseen.
- **Grants for every bot.** Not chosen: other bots have nothing to do with the
  connection until the user says so.
- **No guard for other bots either.** Not chosen: two bots that answer each
  other would never stop.
- **Fixed times such as minute, hour, and day.** Not chosen: the owner asked
  for n minutes.

## Consequences

- **With Everyone on, nothing bounds what a new connection can cost on the AI
  account until a limit is set.** The same holds for an incoming webhook,
  whose sender decides how many events arrive. Before, 20 a minute did.
- One message at a time is still answered, and at most 100 wait for up to 30
  minutes. That slows a flood and does not bound its cost. Without a limit per
  person, one person can take all those places.
- Everyone who may write to the bot can ask it to post or react in any channel
  the connection allows, under the platform bot's name. With "Channel
  messages" on Auto nobody is asked. Before, that needed the user to turn
  **Send** or **React** on.
- A limit over a long time, such as 1000 in a day, can be used up at once.
- Not verified: no real Discord or Slack was used.

## Open questions

- Whether this ADR is accepted, with the drafted details above.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
