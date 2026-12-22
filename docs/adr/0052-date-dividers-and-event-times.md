# 0052 — Date dividers and engine event times

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0024](0024-tonal-chat-app-design.md) item 5 ("The
  wire `Event` has no timestamp"): events carry the time the engine
  appended them, used only to date chat entries. The time of day beside
  a live message stays its local arrival time, replayed history still
  shows no time of day, and no time is invented. The rest of 0024
  stands.
- Builds on: [0003](0003-transport-and-wire-format.md) (the app is a
  view of the log; the protobuf field is added, nothing is renumbered),
  [0004](0004-database.md) (PostgreSQL),
  [0037](0037-send-during-a-reply-and-paged-history.md) item 8 (the
  history route returns the wire `Event` fields in snake_case), and
  [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md)
  (one turn shown as several messages and tool steps).
- Note: on 2026-12-20 the user asked (summarized from Korean) for a date
  divider when the day changes in a chat. Only that is asked; the event
  time, the wire field, and the layout below are drafted for this
  change and not approved by the owner.

## Context

Under 0024 item 5 events had no time: the app showed the local arrival
time of live messages and nothing for replayed or paged history
([0037](0037-send-during-a-reply-and-paged-history.md)). A chat that
spans days gave no sign of where a day starts. Arrival times cannot
date it: replayed events have none, and devices receive the same event
at different moments. A date needs a time recorded once, when the event
is appended.

## Decision

1. **Date dividers (user-asked; layout drafted).** In a chat, direct
   or group, the app shows a quiet tonal label with the full date in
   the device's language (`Intl.DateTimeFormat` with `dateStyle`
   `full`) on the device's local calendar, above the first displayed
   entry of each later day. The day is compared with the latest dated
   day shown above; undated entries are skipped, and an entry dated
   earlier than one above it adds nothing. There is no divider before
   the first dated entry of the loaded messages. A divider also starts
   a new group of same-sender messages. It is plain text read in order,
   not a line, and applies the same to live and paged history.
2. **What dates an entry (drafted).** Every displayed entry (a message,
   a part of a reply split at a tool call, a tool step, an approval, or
   a note) takes the time of the event whose cursor the app already
   uses as its key.
3. **Event time (drafted).** Migration `0027` adds `created_at_ms
   bigint NOT NULL` to `croffle.events`: Unix milliseconds of the
   database clock (`clock_timestamp()`) when the event is appended.
   Events from before it read 0, meaning unknown; nothing is backfilled
   or guessed, so they stay undated. The engine always stores the
   database time and ignores any time in the event it is given. The log
   stays append-only; adding the column updates no row.
4. **Wire (drafted).** `Event` gains `int64 created_at_ms = 8`, a plain
   field: 0 is unknown, any other value the append time. Valid values
   are 0 to 8 640 000 000 000 000 inclusive (the range of a JavaScript
   `Date`); anything else makes the event invalid. WebSocket replay and
   live events carry it; an older engine sends none, which reads as 0,
   and older clients ignore it.
5. **History route (drafted).** `POST /api/chat/history` events carry
   `created_at_ms` as a JSON number with the other wire fields. The app
   reads a missing field, from an older engine, as unknown. The request
   and its limits do not change.
6. **Unchanged.** The time of day beside a live message is still its
   arrival on this device, and replayed or paged messages still show
   none. The agent's `/history` answers still carry no dates and have
   no date filter.

## Alternatives considered

- Dividers from device arrival times: replayed history has none, and
  devices would disagree.
- A time supplied by the app or the sender: not chosen; the engine
  records one time that no device can set.
- Backfilling older events from other tables or their neighbours:
  rejected; a guessed date misleads, as 0024 item 5 said of times.
- A `timestamptz` column or a protobuf `Timestamp`: not chosen; Unix
  milliseconds match the other times the engine answers (for example
  `GET /api/devices`) and a JavaScript `Date`.
- An `optional` field: not chosen; 0 as unknown keeps one encoding.
- The engine's or a configured time zone: not chosen; the reader's own
  calendar decides where a day starts.

## Consequences

- Chats show where each day starts from the first events appended after
  migration `0027`; earlier events stay undated and get no divider.
- Every active device, and the database, now has when each event was
  appended. The audience is unchanged, since every active device reads
  the whole log.
- Dates follow the database server's clock; a wrong clock dates
  entries wrongly. Order stays by cursor, so a clock adjustment can
  give an entry an earlier time than the one above it, which adds no
  divider.
- Devices in different time zones may place a divider differently.
- An app with this change shows no dividers against an older engine.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether replayed messages should show the stored time of day instead
  of none, and live ones the stored time instead of their arrival.
- Relative labels such as "Today" and "Yesterday".
- Dates in the agent's `/history` and a date filter.
