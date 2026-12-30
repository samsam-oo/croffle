# 0317 — Search message contents

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (in chat): the chat search box should also find
  what messages say. The owner approved leaving out archived chats, and shared
  rooms for now.
- Drafted, not approved individually: everything else below, including how
  words match, the route and its limits, the index, and how results look.
- Amends [0185](0185-chat-search-panel.md) (proposed): "Neither layout searches
  message history" no longer holds.

## Context

"Search chats" compared titles only. Whoever remembered what was said, but not
in which chat, had to open chats and scroll.

The event log already has trigram indexes over user messages, stored replies
and imports, for recall ([0263](0263-recall-notes-and-other-chats.md)). A
trigram index needs three characters in a row. Many Korean words have two, and
they often stand inside a longer one: "회의" in "주간회의". Recall looks for
such words only at the start of a word, which a search box must not do.

Most of the log is not messages. A reply is streamed in pieces of a tenth of a
second, and tools log their calls and results.

## Decision

1. **`POST /api/chat/search`** takes `{"q", "before"?}` from an active device
   and answers at most 20 messages, newest first, each with its chat, bot,
   role, time, cursor and a snippet of about 200 characters. `next` goes on to
   older ones. An older engine answers 404, and the app then searches titles as
   before.
2. **Words match as written**, in any letter case, also inside other words, and
   with their punctuation. `%` and `_` are characters like any other. Every
   word of the query, at most 8, must be in the same message. The query has 2
   to 256 characters.
3. **What is searched** is what the user wrote, stored replies of every turn,
   scheduled ones included, and imported messages, in all chats the list
   shows. Left out are archived chats and those in an archived folder, chats of
   deleted bots, chats only a channel uses, shared rooms, tool calls, reminders
   and scheduled prompts, and the captions of images a bot shows.
4. **The newest messages are read first.** The 2,000 newest are read one by
   one, which finds frequent words at once. For the rest the engine asks the
   trigram indexes when a word has three letters or digits in a row, and then
   compares the text itself. Otherwise it reads on, up to 20,000 messages at a
   time.
5. **Bounded time.** After 2 seconds a page ends with what it has and says so
   (`partial`), and `next` goes on exactly there. The database ends each
   statement itself, after 2 seconds, or 0.75 for the trigram indexes, whose
   place reading then takes. Two searches run at once per engine; others wait.
6. **One small index**, `events_messages` (migration `0140`), holds the cursors
   of messages alone, so that reading them passes over everything else.
7. **An imported message in parts is one result**, named by its last event, by
   which the app shows it. A long reply is stored in parts of 16 KiB, and each
   part is a result of its own that opens its place in the reply.
8. **In the app** messages show below the chats that match by title, with the
   words marked. A result opens the chat at that message. On narrow screens
   they show in the list under "Search chats". The app asks 0.25 seconds after
   the last key, and only while connected.

Nothing about a search is stored or logged.

### Measurements

PostgreSQL 18 (Alpine) without disk sync, one desktop computer, invented Korean
and English text: 500,000 messages, on average 350 characters, among 3.3
million events, 1.1 GB. Times are of whole pages in a development build, with
the data mostly in memory.

| Query | Time |
|---|---|
| Two characters, frequent ("회의", in 8 % of messages) | 35 ms |
| Two characters, 5 matches among the oldest messages, Korean | 2.1 s for a partial page, then 0.3 s to the end |
| Two letters, no match, Latin | 2.2 s, 2.2 s and 1.4 s to the end |
| Three characters, 5 matches | 28 ms |
| Four characters, frequent ("프로젝트", in 8 %) | 23 ms |
| Four characters, no match | 23 ms |
| Four characters, frequent, but not in the newest 2,000 messages | 1.0 s, of it 0.75 on the trigram indexes in vain |

Latin letters take about three times as long to compare, because the text has
to be put in lower case.

`events_messages` takes 11 MB, against 320 MB of the trigram index, and took
0.6 seconds to build. Reading all 500,000 messages took 2.2 seconds with it and
5.6 without. The synthetic log has only 7 streamed pieces per reply; real ones
have more, which slows only the way without the index. Storing 100,000 messages
one after another took 38 to 40 seconds with and without it, so its cost was
within the noise.

## Alternatives considered

- **Reading by the primary key, without a new index.** Works, but took 2.5
  times as long here and gets slower with every streamed piece.
- **An index of all pairs of characters.** Would answer two-character words at
  once. It needs a function of our own, and probably more space and more work
  for each stored message than the trigram index. Not measured; reading is fast
  enough for now.
- **The matching of recall.** Finds two-character words only at the start of a
  word and ignores punctuation.
- **PostgreSQL full-text search.** Has no Korean word endings and does not
  match inside words.
- **Searching on the device.** The app holds only a part of each chat.

## Consequences

- A rare two-character word in a very long history can need "Search older
  messages" once or more.
- Words of a stopped or failed reply that exist only as streamed pieces are
  shown in the chat but not found. The engine stores the text of a reply only
  when it is complete.
- Words on both sides of a cut between parts of a long message are not found
  together, nor is a word that the cut splits.
- Text matches only in the Unicode form it is stored in. The app sends composed
  characters, so Hangul stored as separate jamo is not found.
- Every paired device could already read all of these messages. Search makes
  that faster for whoever holds a device.
- Migration `0140` locks the event log while it builds the index.
- Not tried: a real log of this size, a slow disk, and a real phone.

## Separate archive discovery

The owner's 2026-12-31 request to improve archived-chat discovery is implemented
separately as `POST /api/chat/archived`, documented beside Message search in
[security.md](../security.md). It reuses this query's literal word validation
and matching (Korean substrings included), but returns detailed private chats
matching their displayed title, a bot's name or the folder path by default.
The owner's later clarification makes message search opt-in with
`search_messages:true`, which also returns the newest matching message's
snippet; the existing latest-message preview stays available. It includes
archived ancestors, can filter that inheritance, sorts archive dates in either
direction, and excludes hidden chats. It does not add archived chats to
`/api/chat/search` or change its paging. The archive API is engine-only; its
filters and paging details are drafted defaults, not a newly accepted decision.

## Open questions

- Whether the owner accepts the drafted details.
- Searching shared rooms, whose messages are stored differently. Archived
  private chats have the separate engine discovery API above.
- Whether the captions of a bot's images should be found.
