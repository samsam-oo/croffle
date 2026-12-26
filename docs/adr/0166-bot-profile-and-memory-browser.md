# 0166 — Bot profile and memory browser

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (details pending)
- User direction: build the profile discussed for seeing who a bot is,
  browsing what it remembers and correcting it. The controls, API, limits
  and rules below are drafted defaults, not separately approved.
- Supersedes the no-UI scope of [0031](0031-bot-documents-memory-and-search.md)
  and [0060](0060-one-user-profile-shared-by-every-bot.md), and in part
  [0039](0039-agent-history-task-skill-and-node-tools.md) and
  [0090](0090-capture-consolidation-and-skill-learning.md) for viewing
  skills and learned notes. Supersedes [0109](0109-automatic-learning-on-by-default-and-set-per-bot.md)
  only on viewing learned skills. Extends [0164](0164-dream-evidence-and-ideas.md)
  item 5 with another place to see current ideas.

## Context

A tool step can tell you that a bot changed a memory, but not what it
wrote. Asking the bot to explain risks getting another interpretation.
The engine already has the text, versions, links and some references to
messages. What it lacks is a place to read them together and distinguish
this bot's notes from facts shared by all your bots.

## Decision

1. Open the same private profile from the bot's name or picture in a
   direct chat, from a new chat with just that bot selected and from
   its page in Settings → Bot settings. Keep model,
   permission and learning controls in Settings. Sharing a bot with a
   friend does not share this view or its [device API](../documents.md#bot-profile-api).
   The device key selects the [workspace](0163-local-accounts-and-friends.md).
2. Edit the display name, photo, short introduction and personality
   together. Use SOUL's summary and body for the last two, not a second
   persona. A request in the user's own direct chat can also change the
   name explicitly with a SOUL edit, subject to that bot's SOUL approval
   policy. Do not infer a rename from prose. A rename advances SOUL's
   version and adds `bot_name` to the [direct-chat context](../documents.md#soul-and-memory),
   even with empty documents. Other turns that can edit
   SOUL, including [channel replies](0133-explicit-memory-from-channel-turns.md),
   do not thereby get to rename the bot in the app.
3. Show recent memories, topics and a map over the same documents. Draw
   actual links, not guessed relationships. Count documents, not facts.
   Show the account's USER separately. Let people inspect skills and
   whether they are enabled, not activate them here. Activity reports
   document changes, not how often the bot learned or why it answered.
   Show current [Dream ideas](../documents.md#ideas), not a review log.
4. Open a memory to read it, follow links, check earlier versions and
   visit available direct-chat messages recorded as sources. Sources
   apply to the document, not to a particular fact or revision. Check the
   current version before saving or forgetting. Forget archives a topic
   or clears MEMORY or USER; it does not delete the record.

## Alternatives considered

- A second knowledge graph would need to stay in sync with the documents
  and distinguish inferred connections from real links.
- A general document editor would mix bot identity, private notes, tasks,
  skills and internal archives, which have different rules.

## Consequences

A correction to USER affects all of the account's bots. A shared bot can
still reveal private information in its answers. Earlier versions, sources,
chat and other copies can outlive a correction or Forget. The same fact
can be learned again. See [security limits](../security.md#bot-documents).

## Open questions

What would it take to trace individual claims or keep a forgotten fact
from returning without erasing unrelated conversation history?
