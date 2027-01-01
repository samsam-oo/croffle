# 0395 — Turns that end without a reply

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (the direction only)
- Owner direction, 2026-12-31: a bot must be able not to answer a message
  when the situation calls for it, in every situation; until now it said that
  it could not send something that shows nothing. Everything below is
  drafted.

## Context

A bot had no way to say nothing. The engine already took an empty reply as a
normal ending, but a model cannot count on producing one. With Claude Code
2.1.358, a run against a local stand-in for its API showed that an empty
response is not accepted: the CLI asks the model again with "[Your previous
response had no visible output. Please continue and produce a user-visible
response.]". Codex 0.180.0 ended the same turn normally. A channel or webhook
answer without text was a failure in croffle itself.

## Decision

1. **One mark.** A bot that has nothing to say makes its whole final message
   exactly `NO_REPLY`. Both CLIs end such a turn normally, and it stays in
   their conversation, so that a resumed session knows of the choice.
2. **The engine takes the mark out before anything is stored or posted.** A
   line that may still become the mark is held back, so no part of it is
   streamed. The turn ends with an empty `assistant` event, which chats,
   previews, unread counts, Inbox, alerts, learning and search already leave
   out. There is no new event, column or wire field.
3. **Notes go, steps stay.** Text the bot wrote earlier in the turn, such as
   notes between tool calls, leaves with the reply. Tool calls, approvals,
   errors and pictures stay. What it had answered before it took another
   message into the turn ([0065](0065-steering-a-running-reply.md)) stays too.
4. **Text beside the mark is a reply.** Only the mark's line is removed.
5. **Every path.** Direct and group chats, channels, webhooks, connected
   apps, schedules, notices, delegated work and ended background commands:
   - in a group the others still answer, also those the silent bot called
     with `/room call`. This amends the "nonblank reply" condition of
     [0085](0085-lead-answers-and-may-bring-in-others.md);
   - a channel gets no post and no completed reaction, and the typing sign
     and processing reaction go. The Discord thread of an answer is opened only
     once something is posted in it (owner decision, 2026-12-31), so none is
     left empty; until then typing shows in the channel. This replaces the
     early threads of [0106](0106-progress-in-slack-and-early-threads-in-discord.md);
   - delegated work is done, and its report says "(no reply text)";
   - a connected app gets an empty answer with `"status":"no_reply"`, and with
     several bots "(no reply)" under the name of a silent one.
6. **A failure or a stop is never silence.** It shows as before. So does a
   picture that could not be made or posted in a channel.
7. **When it fits.** The built-in instructions allow it when the situation
   needs no answer or the bot was asked to stay quiet. They rule it out for
   a question or request that expects an answer, delegated work, an
   approval, a failure and work left undone. What every turn carries names
   only the mark and what it takes back; the rest is in the guide `ask`, which
   the bot reads on demand, since that text has a fixed limit of 12 KiB.

8. **Questions of friends and shared rooms** (owner decision, 2026-12-31). The
   bot answers `{"kind":"silent"}`. Its asker waits for a message, which every
   engine requires to be of a known kind, with known fields and with text. So
   the room gets an ordinary `reply` with the fixed text `(no reply)`. This
   engine shows, counts, finds and announces nothing for it, also where the
   posts of a room are in the chat log
   ([0403](0403-friend-and-group-chats-in-the-chat-log.md)). A bot that asked
   with `/friends` is told that the other one chose to say nothing. An older
   engine shows those words, and there too the question is done. A silent answer never stands for a decline or an offer.

## Alternatives considered

- **An empty final message**: Claude Code does not accept it.
- **A croffle action that ends the turn in silence**: the CLI would still ask
  the model for visible text after the call, and channel answers without app
  tools have no such action.
- **A new message kind or field for shared rooms**: older engines refuse a
  message or a whole room with one, and the asker would wait on.
- **Keeping the notes before a silent ending**: the chat would show, and alert
  about, a "Let me check" that nothing follows.

## Consequences

- On an engine from before this decision, a silent answer to a friend shows as
  "(no reply)". A bot's reply of just these words does not show.
- A bot that answers first and then ends with the mark takes its answer back.
  The instructions say so; the streamed pieces remain in the event log.
- A reply that is only the word `NO_REPLY` cannot be shown.
- A missing permission to open Discord threads shows only after the bot has
  written its answer, which is then not posted.
- Verified with the fake CLIs, and the two real CLIs against a local stand-in
  for their providers. How well real models choose when to stay silent is not
  verified.

## Open questions

None yet.
