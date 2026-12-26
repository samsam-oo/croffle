# 0164 — Dream evidence and actions on ideas

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner
- Owner direction: improve when Dream runs, what it compares and how it
  keeps notes, and let the user act on an idea. No new results view.
  The rules, limits and formats below are drafts.
- Supersedes [0160](0160-nightly-dream.md) in part: the UTC-only clock,
  one attempt, separate-chat requirement, input and read-only ideas.
  Extends [0090](0090-capture-consolidation-and-skill-learning.md),
  [0109](0109-automatic-learning-on-by-default-and-set-per-bot.md) and
  the paired-device exception to [0104](0104-the-ai-manages-croffle-itself.md)
  item 1.

## Context

People can return to the same direct chat for weeks. Two messages a minute
apart there are poor evidence of a habit, but two conversations a week
apart may be as useful as two chats. A busy chat can crowd out another;
advancing to the newest reply regardless of what fit loses evidence.
A temporary failure can cost the whole night. Repeated observations can
also fill MEMORY with different wordings of one fact.

## Decision

1. Keep Dream per bot in its [local workspace](0163-local-accounts-and-friends.md).
   Run when idle from a chosen hour in a named time zone. Keep 03:00 UTC
   as the default and existing hours in UTC until changed. Allow one
   success in three attempts per local day, with 15 and 30 minute waits.
   A settings change does not buy another run. Switching memory learning
   or Dream off or on invalidates work in flight, clears current ideas and
   restarts the review window at that change.
2. Compare episodes for one speaker. A different chat, a new local date
   or six quiet hours separates episodes. Keep the seven-day initial
   limit, learning start, [Discord rules](0144-discord-learning-without-account-linking.md)
   and chat exclusions. Take new work oldest first. Reuse relevant earlier
   exchanges from up to 30 days as evidence, not as new work. Advance only
   through the part covered by a successful review, including `NO_CHANGE`.
3. Give the same tool-free review short excerpts from this bot's active
   learned topics. These and MEMORY are context, never evidence. Require
   exact user quotes including fresh evidence for every item, from two
   episodes for patterns and ideas. Corrections need a fresh explicit change
   from the same speaker, not silence or a guess.
4. Merge equivalent cited MEMORY notes for that speaker only. Keep sources
   and archive superseded wording. Track confidence, importance, new
   confirmations and actual retrievals, not how often a prompt includes
   MEMORY. Only old weak Dream notes neither reinforced nor recalled may
   age out this way. Archive rather than erase them.
5. Keep ideas in the existing bot settings row. A paired device can defer
   or dismiss one. Only the user's confirmation of the editable details
   there creates a [recurring prompt](0120-cron-expressions-for-schedules.md)
   in the bot's primary direct chat or a disabled [skill draft](0039-agent-history-task-skill-and-node-tools.md).
   Use the normal schedule approval record and delivery rules. A draft
   needs separate activation. Neither the review nor `/manage` can act on
   a suggestion. No notification or review log for the user.

See [Dream](../documents.md#dream) for the API, thresholds and upgrade.

## Alternatives considered

- Treat every turn as independent: a single discussion can repeat itself.
- Send all prior conversations or use a second model to merge notes:
  higher disclosure and cost for each review.
- Run an idea automatically: a suggestion can repeat untrusted chat text;
  it is not authorization.

## Consequences

Retries can cost additional model calls. Previously reviewed chat and
learned text can reach the bot's vendor again. A quote proves wording,
not identity, equivalence or a change of mind. A mistaken merge can hide
useful detail. An approved automation can use tools and incur cost long
after the idea disappears. See [security limits](../security.md#bot-documents).

## Open questions

Are the episode gap, lookback, and cutoffs for archiving weak notes useful
for both quiet and very busy bots?
