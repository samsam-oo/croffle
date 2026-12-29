# 0312 — Skill and service lists only when they change

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29: cut token use and "match it
  the same as OpenMausBot". OpenMausBot is a methodology reference only; no
  code or wording is taken.
- From that reference: the skill index is in a session once, as part of its
  system prompt, instead of with every message.
- Drafted, not decided: everything else below, above all sending the lists
  only on a change instead of moving them to the system prompt, treating
  service names the same way, the form of the stamp, and what happens around
  a compaction and a failed turn.
- Amends in part (both proposed):
  [0039](0039-agent-history-task-skill-and-node-tools.md) item 6 and
  [0111](0111-find-service-tools-by-query-before-the-browser.md) item 1: when
  the lists are sent and how long they count.
- Unchanged: what the lists hold, their limits and escaping, group turns, the
  approval of skills, and that a list grants nothing. Recalled excerpts and
  the blocks on asking and on kept answers still belong to one message.

## Context

Every message of a direct chat carried the bot's active skills (up to 8 KiB)
and the names of its services (up to 2 KiB). They stay in the provider's
session, so a long chat held one copy per message, and each model call read
all of them again.

OpenMausBot avoids that with a system prompt that is not part of the history.
croffle keeps text of users and third parties out of system guidance and CLI
arguments on purpose ([security](../security.md)), and that stays.

## Decision

1. **Once per session, then on a change.** A new provider session gets the
   lists that are not empty, as before. A resumed session gets a list only if
   it differs from the one it last received. The two lists are compared
   separately.
2. **A list that became empty is a change.** A notice then says that none of
   the skills, or none of the services, listed before count any more.
3. **The latest block counts.** The built-in guidance, the guides and the
   blocks themselves say that a block counts until a newer one replaces it.
   Before, it counted for its own message only.
4. **The stamp.** The record of what a session received
   (`croffle.ai_sessions.context`) gets a zero and one number per list after
   what it held before: the first 63 bits of the SHA-256 of the list, or 0 for
   an empty one. No migration is needed. A stamp from before says nothing
   about services, and of skills only whether there were any. Such a session
   gets what it may lack, or the notice, once; its documents are not sent
   again for that.
5. **After a compaction, once more.** A compaction may drop the blocks.
   - The CLI compacts during a turn: the stamp is deleted when the CLI reports
     it, so this also holds if the reply is then stopped or fails. The next
     message carries both lists and the documents again, the one after it
     none.
   - Compaction on request or while idle, in place or on a fork: it stores no
     stamp, with the same result.
   - A fresh session from a summary or excerpts is a new session (item 1).
6. **Between a compaction in a turn and the next message** nothing is sent
   again: the engine adds no text to a running turn for this. For the rest of
   that turn the bot has what the CLI's own summary kept. `/skill list` and
   `/mcp list` still answer with the current state, and the guidance names the
   first for this case. The built-in guidance itself is not affected.
7. **A failed or stopped turn.** Before a changed list is sent to a resumed
   session, the stored stamp is marked as unknown for both lists. If the turn
   does not complete, the next message carries both. Otherwise a list changed
   back in the meantime would look as if the session already had it.
8. **Safety does not rest on the lists.** `/skill read` still tells whether
   the skill is enabled and at which version, and the bot follows it only if
   both match. A service taken from the bot still fails when called.

## Alternatives considered

- **The lists in the system prompt,** as OpenMausBot does. Not chosen: titles,
  summaries and names are data of users and third parties, and would gain the
  rank of croffle's own rules.
- **Codex `additionalContext`,** which is sent again only on a change. Not
  chosen: it has the same rank problem, and Claude Code has no equivalent.
- **The versions of the skills in the stamp instead of a hash.** Not chosen:
  services have no versions, and the stamp would grow with the lists.
- **Sending the lists again during the turn that compacted.** Not chosen: the
  CLIs offer no way for it other than a message in the user's name.
- **Keeping the services block in every message,** since it is small. Not
  chosen: it piles up in the same way.

## Consequences

- A chat whose lists do not change holds each once instead of once per
  message.
- In a long session the lists can be far back. A model may then overlook a
  skill or service it would have used right after reading the list.
- For the rest of a turn after a compaction the bot may not know its skills
  and services (item 6). The more often CLIs compact, the more this matters.
- If the registry of services cannot be read for one message, the bot is told
  that none are listed, and gets the names again with the next message.
- After the update each existing session gets one resend or notice.
- An older engine reading a new stamp sends the documents once more.
- Not verified: how well real Codex and Claude Code models follow an older
  list, and how many tokens this saves in real chats.

## Open questions

- Whether this ADR is accepted.
- Whether the lists should also be repeated after a certain amount of
  conversation.
