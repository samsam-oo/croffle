# 0443 — Bot answers in friend and group chats look like one-to-one ones

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (item 36: no long quote, the same dots and smooth
  text, steps for the bot's owner only, friends see the finished text, no new
  look); details drafted here

## Context

[0416](0416-owner-only-room-progress.md) sends the owner of a bot its progress
in shared rooms and says where an answer stands. The app still showed
"… is answering…", jumping text and the whole question over each answer.

## Decision

- **Words.** An answer being written uses the component of one-to-one replies:
  three dots, then a steady flow that goes on through the posted answer.
- **Steps.** They show above it in the tool list of one-to-one chats. Only the
  kind of tool is known, so a step reads "Used documents" or, for a kind this
  app does not know, "Ran action". They go once the answer is posted, as
  nothing stores them.
- **Only own bots.** The page also ignores progress of any other author, in
  case an older engine still sends it. Of a friend's bot the chat says that it
  waits for the reply, then shows the finished answer.
- **Question.** Right below its question an answer shows no quote. Elsewhere it
  has the grey box of before, cut to one line; a press goes to the question.
  Several questions sent as one count as one message, lines such as "Ben
  joined" do not count, and a deleted question is not quoted.
- The app finds the place from the loaded messages. Only for an answer that
  opens the loaded part it asks `ChatQuotes` with `replies`, and shows no
  quote until it knows.

## Alternatives considered

- The two-line quote people's replies have: the owner asked for one line.
- Asking the engine about every answer: each new one would show without its
  quote first and then move.
- Keeping the steps until the page closes: other devices would not have them.

## Consequences

Private chats with a friend's bot follow the same quote rule and have no
progress. The question no longer opens its own menu above an answer.

## Open questions

None yet.
