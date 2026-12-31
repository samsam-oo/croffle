# 0156 — Stop replies that run away with tool calls

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- Superseded in part by [0158](0158-tool-call-bursts-and-chat-rendering.md)
  (proposed): the burst, refusal and failure limits in item 1, the display
  timing in item 7, and the examples based on those numbers.
- Superseded in part by
  [0283](0283-native-web-operations-outside-the-burst-limit.md) (proposed):
  native web operations count only toward the total of 200.
- Extended by
  [0313](0313-repeated-command-failures-in-unattended-turns.md) (proposed):
  in turns nobody watches, one command that keeps failing the same way also
  ends the reply, which item 3 leaves out.
- Superseded in part by
  [0390](0390-tool-calls-wait-instead-of-being-refused.md) (proposed, 2026-12-31): items 1 to 3; calls wait instead of being refused.
- User direction, 2026-12-24 (summarized from Korean): after one bot reply
  made 138 `/run` calls in 24 seconds and the app stuttered, the user
  approved the proposed fixes. One of them is a hard stop for such replies
  in the engine; and this must never happen again, for whatever reason.
- Drafted for this change and not approved by the owner: everything specific
  below, namely the four limits and their numbers, what counts as a failure,
  the `runaway` code, the wording, and how the app publishes events.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Amends, in part: [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md),
  whose limits on a reply (time, silence, size) gain these.
- Unchanged: approvals ([0053](0053-approval-settings-per-bot.md)), Stop, and
  which account answers ([0034](0034-ordered-account-and-model-steps.md)).
- Related: [0157](0157-show-a-screenshot-the-ai-just-took-in-the-chat.md)
  removes the likely reason for that reply, copying a screenshot in pieces.

## Context

Codex calls the `croffle` tool from scripts, so a loop can make calls far
faster than a model that decides on each one. Nothing limited how many calls
a reply made: only its time, its silence, and its size had limits, and a
reply busy with calls meets none of them for up to an hour. Every call writes
at least two events, which every open app receives and shows.

In the owner's log, ordinary replies made 10 to 20 calls in about a minute,
and one made 105 in 42 minutes. Replies that ran away made 138 calls in 24
seconds and 194 in 95 seconds. Guidance alone cannot rule this out: a script
may ignore what it is told, and a node that is offline fails each call at
once.

## Decision

1. **Four limits for each reply (drafted).** The engine counts every tool
   call when it arrives, before it waits, runs, or writes an event.

   | Limit | Number | What happens |
   |---|---|---|
   | At once | 30, and one more every 2 seconds | the call is refused |
   | Refused calls | 10 in one reply | the reply ends |
   | Failures in a row | 10 | the reply ends |
   | All calls | 200, refused ones included | the next one ends the reply |

   By these numbers the ordinary replies above meet no limit, and the two
   that ran away end at their 43rd and 52nd call.
2. **A refused call** does not run and leaves no event. The CLI gets a failure
   at once that starts with `runaway:` and says to stop loops and scripts and
   to answer with what it has. A model that does so finishes normally.
3. **What is a failure.** Any fault code, such as `unavailable` for a node
   that is offline, and a call without a proper action. `forbidden` neither
   counts nor ends a row, because it is also how a denied approval comes
   back. An answer ends the row even when it reports a failure of its own,
   such as a command with an exit status or a closed question: something
   answered, and the AI can act on it. Waiting for an approval or for the
   user's answer counts for nothing.
4. **The end.** The reply ends like any failed one, with `ai_failed`
   `runaway`. The CLI's process group is killed as by Stop, the running call
   is dropped, and calls that still wait never run. The text so far stays,
   and the next message in line is answered. No other account or step takes
   over. The log gets one warning with counts and no action text.
5. **Every reply that can run tools.** Direct chats, each member of a group
   for itself, connected apps, schedules, work for other bots, and answers in
   Discord and Slack with app tools, where nothing is posted. Work for
   another bot is reported as failed and not started again. The channel
   helper's calls count too. One-shot runs that only look something up keep
   their own limit of 8 calls.
6. **In the app** the reply shows "The reply was stopped because it called
   tools too many times." `limited` is not used, since the app explains it
   as an account's usage limit.
7. **Events in a burst (drafted).** The web client
   (`web/src/features/connection/client.ts`) publishes live events that
   arrive in a burst together, at most about every 50 ms, so that the screen
   is not drawn again for each one. This concerns display only: no event is
   left out or stored differently.

## Alternatives considered

- **Only better guidance.** Not chosen: a script or a model may ignore it.
- **Slowing calls down instead of refusing them.** Not chosen: a loop would
  go on for up to an hour, and the model would never learn why.
- **Ending the reply at the first call too many.** Not chosen: a model that
  heeds the refusal can still give a useful answer.
- **Counting `forbidden` as a failure.** Not chosen: a user who denies several
  requests would end a reply that can still go on. The other limits still
  hold for such calls.
- **Counting failed commands.** Not chosen: searches and tests that fail many
  times are ordinary work.
- **Settings for the numbers.** Not chosen for now.

## Consequences

- One reply makes at most 200 tool calls, about 40 when they come all at once.
  A reply that needs more ends without finishing, and the user has to ask it
  to go on.
- Ten calls sent together to an offline node end the reply before the model
  can explain it.
- What ran before the end is not undone.
- Within the limits a call does whatever its permissions allow. This is a
  guard against accidents, not against a model that means harm.
- The limits are for one reply. A schedule that runs away does so again at
  its next time, and is ended again.
- No migration, setting, or change to the wire format. An older app shows
  "Failed (runaway)."
- Not run with a real AI CLI.

## Open questions

- Whether this ADR and its numbers are accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether a long, useful reply that was ended should be easy to continue.
