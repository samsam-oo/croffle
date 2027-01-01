# 0155 — Organize with bounded chat context

- Status: proposed
- Amended in part by proposed
  [0412](0412-persona-aware-organize-and-automatic-filing.md): bounded bot
  identity hints, already-filed eligible chats and independent automatic undo.
  The original rules below remain historical.
- Date: 2026-12-24
- Deciders: project owner
- Note (2026-12-26): superseded in part by proposed
  [0176](0176-organize-by-chat-and-folder-topics.md), which adds chat and
  folder topics, separate sampling for chat topics and diagnostic counts
  to items 1, 2 and 7. The text below is unchanged.
- Owner-approved direction, 2026-12-24 (summarized): besides chat titles,
  Organize may send the helper model the start of a chat's first message,
  the names of its bots, and the titles of existing folders, and also some
  of the chat's content. The assistant read "some content" as the latest
  messages the user wrote, not the bots' replies.
- Drafted for this change and not approved by the owner: everything else
  below, namely that reading, every limit and exclusion, which chats are
  offered, one chat for an existing folder, the rule for a repeated chat, the
  log line, and migration `0081`.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Supersedes, in part:
  [0074](0074-flat-chats-folders-and-a-helper-model.md) item 7 and its notes
  on Organize, only for which chats are offered to the helper, what it gets,
  the smallest folder, and an answer that repeats a chat. Its text is not
  rewritten beyond a note. The second press, the grouping by shared words in
  the engine, the undo, and the helper model itself stand.

## Context

Under [0074](0074-flat-chats-folders-and-a-helper-model.md) the helper model
got saved titles and nothing else. Titles such as "Quick question" or
"Draft 3" say nothing about the subject, and chats titled "New chat" or
"General" were never offered to the model. It did not know the existing
folders either, so it proposed a second folder for a topic that had one, and
a single new chat could not join it.

0074 left open whether Organize should ever see more than titles. More
context can sort better, but it sends more of what the user wrote to a
provider that need not be the one the chat's bot uses.

## Decision

1. **What is sent (content owner-approved; limits drafted).** One Organize
   makes at most one helper run. Besides fixed instructions, its prompt holds:
   - for each offered chat, under a number that is not its ID:
     - its saved title, unless that is "New chat" or "General";
     - the names of up to 3 of its bots, the lead first;
     - the start of its first eligible message;
     - the start of up to 2 of its latest eligible messages;
   - the titles of existing folders that are not archived, most recently used
     first, at most 8 KiB. Folders that only collect leftovers, such as
     "Misc", are left out.

   An excerpt is one line of at most 200 characters, without a group's
   leading mentions. The whole prompt has at most 64 KiB; when it would be
   longer, all excerpts are shortened to the same length, and so are bot
   names longer than that. Titles and names the secret guard refuses are left
   out.
2. **Which messages are eligible (drafted).** Only messages the user wrote
   in the app. A message is left out as a whole when
   - it starts with `/` after any leading mentions, which covers the node
     actions `/run`, `/read`, `/write`, and `/computer`;
   - the secret guard refuses it. The guard reads the full message, not only
     the excerpt, so a credential further down also keeps its start back; or
   - it is in the chat of a connected app
     ([0098](0098-connected-apps-chat-with-the-bot.md)), where the app and
     not the user writes. The title and bot of such a chat are still sent.

   In a long chat, only the first 8 and the last 8 messages that do not
   start with `/` are looked at.
3. **What is never sent (drafted).** Besides the messages left out by item 2:
   bots' replies, tool output, text from channels, scheduled prompts, what
   bots tell each other, images, chat IDs, and timestamps. All that is sent
   is quoted as data, which the instructions say not to follow.
4. **Which chats are offered (drafted).** Chats still titled "New chat" and
   used "General" chats are now offered to the model too, unless it would
   see neither a title nor a message of them. Pinned, archived, and
   channel-only chats, chats ever moved by hand, and unused primary chats
   stay out as before. The limit stays 150 chats, those with a saved title of
   their own first, each kind by newest activity.
5. **Smallest folder (drafted).** One chat may go into an existing folder
   that the model was offered; if that folder is gone by then, the chat stays
   where it is. A new folder still needs 2. So the model runs for 2 offered
   chats, or for 1 when there is a folder to offer.
6. **Checking the answer (drafted).** A chat that the answer names more than
   once keeps its first place. An unknown chat, a bad title, or anything but
   the expected JSON still refuses the whole answer. The grouping by shared
   words in the engine remains, for chats the model left out and as the
   fallback when it fails.
7. **One log line (drafted).** Each run writes one line with counts, the
   prompt's size, and the model's outcome or fault code: no title, name,
   message, or ID.
8. **Migration `0081_organize_context.sql` (drafted).** The record of the
   last Organize may hold a single chat. A new column marks the chats of
   connected apps for good, because the connection that identifies them is
   deleted when it is revoked. Existing chats are marked when a current
   connection uses them or when they are titled "MCP" or "MCP · …".

For the user the undo is unchanged: once, whole or not at all, for one hour.
An existing folder that a chat joined stays.

## Alternatives considered

- **Titles only**, as in 0074: replaced by the owner's direction. It exposes
  the least, but cannot place a chat whose title says nothing.
- **The first message, only for chats without a title of their own:** not
  chosen. It exposes less, but vague saved titles stay unsorted, and a chat
  that moved on to another subject is judged by how it began.
- **Whole transcripts:** not chosen. They would send bots' replies and tool
  output, which can hold file contents and command results, cost far more,
  and not fit one request for 150 chats.

## Consequences

- **Privacy.** One press can now send up to three excerpts of what the user
  wrote in each of up to 150 chats, with any bots, in one request. The helper
  account can be any signed-in account under Automatic, so the excerpts may
  go to another provider than the one the chat's bot uses, and, when an
  account fails before it answers, to the next one as well. A fixed account
  under Settings → Other → Helper model bounds that.
- A bot that asks through `/manage`
  ([0104](0104-the-ai-manages-croffle-itself.md)) starts the same Organize,
  so the approval there also lets the excerpts out.
- **The secret guard is no privacy filter.** It recognizes text shaped like a
  credential. Names, addresses, health, money, and other personal content in
  an excerpt are sent.
- **Not every app chat may be marked.** A connected app's chat from before
  migration `0081` stays unmarked when it was renamed and its connection is
  already gone. Its messages then count as the user's.
- **Injection.** Excerpts can hold text pasted from elsewhere that tries to
  steer the model. The run has no tools, and its answer can only name folders
  and file offered chats, which the undo takes back.
- **Cost.** A run sends more text than before, up to 64 KiB, and counts
  against the helper account's quota.
- Stop every older engine that writes to the same database first, as before:
  it would not mark the chats of newly connected apps.

**Evidence, and its limits.** The old and the new prompt were compared on
lists of chats that the assistant had made up, not on real chats. The model
was of the same family (Luna) but ran through a different command-line
client, not the engine's helper path, and the inputs were rendered by the
test's own code. The new instructions were tuned on one list and then scored
on another, the holdout list of 50 chats, by whether pairs of chats ended up
in the same folder (F1, 1 is best):

| Holdout list | Titles only (5 runs) | With context (9 runs) |
|---|---|---|
| All chats, average F1 | 0.45 | 0.75 |
| Clearly titled chats, average F1 | 0.78 | 0.74 |
| Invalid answers | 0 | 1 |

- The gain is in chats whose titles say little or that were not offered
  before. For clearly titled chats there was no clear difference.
- The invalid answer named one chat in two folders. It counts as 0 in the
  averages and is why item 6 keeps the first place instead of refusing the
  answer. That rule was not part of these runs.
- The runs are few and the lists small, so this shows a direction, not how
  well Organize sorts a real list. It was not tried with a real Codex or
  Claude Code CLI through the engine.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether the latest user messages are what the owner meant by some of the
  chat's content.
- Whether Organize needs a setting that keeps it to titles.
