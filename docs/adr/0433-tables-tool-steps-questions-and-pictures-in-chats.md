# 0433 — Tables, tool steps, questions and pictures in chats

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner
- Owner direction, 2027-01-01, with confirmed drafts for items 1 to 3
  (summarized from Korean): tables look like a sheet with row numbers and keep
  their size when copied; an opened tool step says only what its line does not,
  in one line; a question never covers the text the bot wrote before it, and a
  question without a deadline shows no time left; large pictures load smoothly
  on a Mac.
- Drafted for this change, not approved individually: the limits and the means
  below.
- Amends in part (all proposed, texts unchanged):
  [0356](0356-titles-first-table-copy-and-last-failure.md) items 4 to 7 and
  [0378](0378-scroll-and-navigation-without-surprises.md) item 1 (look of a table
  and place of Copy); [0081](0081-tool-steps-in-plain-words.md) (what an opened
  step shows); [0113](0113-images-in-chat-in-both-directions.md) (how a tile
  draws its picture); [0178](0178-question-cards-and-remembered-preferences.md)
  (where the chat stands when a question arrives).

## Context

Copy beside a table changed its box. An opened tool step repeated its closed line
over several rows. A question taller than the view pushed the text it was about
out of it. A gallery of large pictures kept each one decoded at full size.

## Decision

1. **Tables** have a head, a column of row numbers and Copy in the corner, all of
   which stay while the cells scroll. The numbers are drawn, not written:
   selecting and copying leave them out. Copying changes no size.
2. **Tool steps.** An opened step has its facts on one line above the command and
   the output. The arrow stands right after the text. A step with nothing more to
   say cannot be opened.
3. **Questions.** When a question arrives under text that would leave the view,
   the view stays at that text with **Answer** to go down and **Back to the
   message** to return. A reader farther up is not moved. Time left shows only
   for a question that has a deadline; one whose turn ended stays answerable.
4. **Pictures.** A tile paints a small copy made in a worker. Viewing, saving and
   dragging use the original. Copies of the last 60 pictures are kept.

## Alternatives considered

- Small copies made by the engine: not needed for this, and a change of its API
  and storage.
- A question docked at the bottom beside its text: shown in the draft, not
  chosen.

## Consequences

- Web client only. Measured with six pictures of about 2600 by 4000: repainting
  them in WebKit took 17 ms instead of 320 ms, and the page held about 0.7 GB
  instead of 1.9 GB. Not measured on a real Mac.
- The full-size viewer still decodes the original.

## Open questions

None yet.
