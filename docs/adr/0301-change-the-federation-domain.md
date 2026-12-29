# 0301 — Change the federation domain

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29 (summarized from Korean): the
  Public domain in Settings → Administration → Federation must be changeable
  too. The details below were drafted by an agent and are not approved
  individually.
- Supersedes in part [0210](0210-friends-across-engines.md) (proposed),
  item 2: only that the domain stays the same for good, and the domain an
  account ID is bound to in item 1. Answers its open question.

## Context

The first activation fixed the domain for good, so an installation that lost
or replaced its name could never federate again. Peers know a person as an
account ID at a domain. To them another domain is someone else, and nothing
proves to them that both are the same person.

Two rules between engines also stood in the way. A peer bound an account ID to
its first domain forever. And an engine counted a peer's deliveries without
regard to the name they were sent to, so the first ones to a new name looked
like replays.

## Decision

1. **The owner and admins can change the domain at any time,** also while
   federation is off. Without relations to other servers there is no question.
2. **Otherwise the engine asks first.** It refuses with the number of
   friendships, pending requests and open shared chats that would end, across
   all accounts. Only a request that confirms this goes ahead.
3. **A confirmed change ends those relations here, all at once:** friendships
   and requests with people on other servers, bot sharing in both directions,
   and shared chats, which close as they do when a friend is removed. Queued
   deliveries are dropped. Messages stay. Local friends and chats, blocks, bots
   and rooms joined by invitation are untouched. A shared chat goes on if only
   local people are left in it and this engine orders it.
4. **Other servers are not told, and nothing moves.** There is no redirect and
   no transfer of friendships or grants. People there keep the old contact
   until they remove it, and then both can add each other again.
5. **An account ID can appear under another domain once nobody on that server
   has a request, a friendship or an open chat with it.** Until then a request
   from the new domain is answered like one to an unknown person. Blocks name
   the ID, so they hold under every domain.
6. **Each own name keeps its own order of deliveries.** Changing back to an
   earlier name continues where it stopped.
7. **An outdated editor can't change the domain back.** The app sends the
   domain it loaded. If another is in effect by then, or an older app sends
   none, the change is refused.

## Alternatives considered

- **Tell every peer under the old name first.** The old name is often already
  gone, and one unreachable server would hold up the change. Whoever wants a
  clean end can remove friends while the old name still works.
- **A signed move that carries friendships over.** Not chosen: whoever holds
  the old domain could take every friendship and grant with them. It would
  need consent on both sides and a protocol of its own.
- **Remove remote members and keep each chat open for the rest.** Not chosen:
  removing a friend closes shared chats too, and a second rule would differ
  from it.
- **Reset the delivery counters.** Not chosen: after changing back, a delivery
  that was already handled could be handled again.

## Consequences

- DNS, certificate and proxy must serve the new name first. Links and QR codes
  with the old address stop working.
- One person on another server who keeps the old contact prevents everyone
  there from adding that account under its new address.
- **Both servers need this version** (migration `0131`). An older one refuses
  people it knew under another domain.
- Once nobody on a server has relations with an account ID, another domain
  that knows the ID can claim it there. It gets no friendship, grant or
  chat, and a new request shows its own domain. The first domain to use an ID
  could already do that.
- The counts include every account's relations, without names.
- A change that meets a delivery or a post at the same moment can fail as a
  whole and has to be repeated.
- Checked with two engines on loopback, not with public DNS and TLS.

## Open questions

- Whether peers should be told while the old name still works.
