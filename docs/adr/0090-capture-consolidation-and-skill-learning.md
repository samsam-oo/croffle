# 0090 — Capture, Consolidation, and Skill Learning, and notes for one chat

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 10, every turn of a chat may read and change its `/thread`
  notes.
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the owner asked by which criteria croffle and
  OpenMausBot save memories, documents, and skills. After a comparison
  and a proposal, the owner said to apply it (summarized from Korean).
  Agreed that way, as a direction:
  - six questions decide where something belongs (item 1);
  - the work in the background is split into Capture, Consolidation, and
    Skill Learning.

  The comparison also listed notes for one chat, expiry dates, and an
  archive as things croffle lacked; the proposal did not spell out how
  they should work.
- Drafted for this change and not approved by the owner: everything else
  below, namely all triggers, limits, checks, formats, settings, and
  storage, that Skill Learning is off by default and writes only disabled
  drafts, and how notes for one chat work.
- OpenMausBot is a methodology reference only, as in
  [0001](0001-product-scope-and-architecture.md); no code is taken from it.
- Superseded in part by:
  [0109](0109-automatic-learning-on-by-default-and-set-per-bot.md)
  (proposed): the environment variables are gone, and the reviews are set
  per bot in the app (items 2, 6, and 8); Skill Learning is on by default
  (item 8); and a new learned skill may become active by itself (item 9).
  The text below is unchanged.
- Superseded in part by:
  [0144](0144-discord-learning-without-account-linking.md) (proposed), only
  that every channel conversation is left out (items 3 and 8): answered
  exchanges with people in Discord count too, and Capture may keep what they
  say about themselves, with their Discord ID. The text below is unchanged.
- Supersedes, in part: [0031](0031-bot-documents-memory-and-search.md)
  item 11 (when the idle review runs, what it is sent, and that it
  rewrites MEMORY as a whole) and, only for documents the engine made
  itself, item 4 ("writes only MEMORY … never any other document").
- Amends, in part:
  - [0038](0038-built-in-memory-skill.md) item 3 and
    [0060](0060-one-user-profile-shared-by-every-bot.md) (the built-in
    guidance on where something belongs);
  - [0039](0039-agent-history-task-skill-and-node-tools.md) item 1 (one
    more action, `/thread`), item 2 (`/history` is refused to some turns),
    and item 4 (the engine drafts skills too);
  - [0045](0045-check-back-reminders-and-work-between-bots.md), only a
    turn started by another bot in a chat that ever had notes;
  - [0067](0067-natural-replies-and-quiet-memory-steps.md) item 5
    (`/thread` is logged as `/memory` too).

## Context

croffle had places for what a bot knows, but little that filled them
well. The idle review of 0031 waited for ten quiet minutes and then let a
model rewrite the whole MEMORY. It could drop a line that still mattered,
and nothing checked that the user had said what it wrote. Details had
nowhere to go but MEMORY, which holds 8 KiB. Nothing expired, and nothing
learned from work that went well.

The forces from 0031 still hold: what the agent reads is untrusted, every
review is a paid model call on the user's account, and a wrong note
reaches every new session.

## Decision

### Where something belongs

1. **Six questions (direction agreed by the owner).** What something is
   about decides, not how long it should last:

   | Question | Where |
   |---|---|
   | Who is the bot? | SOUL |
   | Who is the user? | USER |
   | What should it remember? | MEMORY: confirmed work, in short lines |
   | What should it know? | documents: the details, one per subject |
   | How should it work? | skills: reusable procedures |
   | What is left to do? | tasks |

   During a chat this is guidance to the model. The engine does not check
   that a text is in the right place.

### Capture

2. **When.** Two minutes after a bot's newest reply, or as soon as six
   turns wait, and only while none of its direct chats is answering. It
   is on by default, as the idle review was.

3. **What is sent.** One isolated model run without tools gets up to 12
   successful direct-chat turns, shortened, the current MEMORY, and the
   titles of up to 20 documents the engine made. SOUL, USER, tool calls
   and output, and other documents are not sent. Group chats, channel
   conversations, schedules, work from other bots, and chats that ever had
   notes of their own (item 10) are left out.

4. **The model proposes, the engine files.** The answer is a strict list
   of facts and of MEMORY lines to move. The model can neither write a
   document nor name one by ID. Each fact needs a quote that stands word
   for word in the user's own message; a fact without one is dropped. An
   answer that is malformed or contains something like a credential is
   discarded whole. A fact with a subject goes into the document for that
   subject, any other into MEMORY.

5. **Never SOUL, USER, or tasks.** What the user says about themselves is
   saved only in the conversation, by the agent.

### Consolidation

6. **After Capture and every hour, without a model.** The engine moves
   the lines Capture named, archives what was replaced or has expired,
   keeps one of several equal notes, and moves the oldest notes out of a
   MEMORY that gets full. Moving and archiving keep the text word for
   word.

7. **Only its own notes.** Cleanup touches a line only if it cites a
   conversation that MEMORY really records as a source. Every other line
   stays until a review names exactly that line. Documents the user or the
   agent made are never changed.

### Skill Learning

8. **Off unless turned on.** With `CROFFLE_SKILL_REVIEW=1`, a direct chat
   is reviewed after 10 successful tool steps
   (`CROFFLE_SKILL_REVIEW_STEPS`, 3 to 100). It is separate from Capture:
   another model run, another switch. The model sees the requests, the
   replies, the bare names of the steps, and the bot's skills, never
   commands, arguments, or output.

9. **Drafts only.** A review writes at most one skill, always disabled.
   The engine never enables one. It improves its own draft while nobody
   else has changed or enabled it; for any other skill it writes a
   separate proposal and leaves the original as it is. The user decides,
   under the existing rules for enabling skills.

### Notes for one chat

10. **Explicit, and only there.** With `/thread` the agent keeps up to
    4 KiB for one direct chat when the user limits something to it. No
    other chat, bot, search, or document gets them. A chat that ever had
    such notes is left out of Capture and Skill Learning for good, because
    a later message can repeat a note. A turn that another bot starts there
    gets neither the notes nor the chat's history.

### Common rules

11. **Every write is checked again.** The device behind the newest reply
    must still be active, no direct chat of the bot may be answering, and
    the document must be at the version that was read. Otherwise nothing is
    written. Each change is an ordinary version with its sources and a
    `document_changed` event. Logs hold no text.

Exact limits, formats, retries, and storage are in
[documents.md](../documents.md#automatic-learning). Migrations: `0052`
(cleanup times), `0053` (positions of Skill Learning), `0054` (chat
notes). There is no app UI.

## Alternatives considered

- Keeping one model call that rewrites MEMORY: not chosen; it can lose
  lines nobody meant to change, and there is nothing to check it against.
- One review for facts and skills: not chosen; they need different input,
  come due at different times, and only one of them should cost anything by
  default.
- Skill Learning on by default, or enabling what it learns: not chosen. A
  skill steers every later turn, and with automatic approval nobody would
  see it first.
- Rewriting the user's skills in place: not chosen; an edit also turns an
  enabled skill off.
- Sending commands and output so that skills become more exact: not
  chosen; they can hold secrets and text from others
  ([0088](0088-shell-commands-kept-out-of-the-shared-log.md)).
- Letting Capture write USER: not chosen, as in 0060; a mistake would
  reach every bot.
- A second model to find contradictions and similar notes: not evaluated
  in depth; it would cost another call.
- Loading a chat's notes elsewhere, or learning from that chat except for
  the notes: not chosen; the engine cannot tell whether a message repeats
  a note.

## Consequences

- **More model calls.** Capture runs after 2 minutes instead of 10, and
  during a long conversation after every six turns, so it uses more of the
  account's quota than the idle review did. Skill Learning adds calls of
  its own when turned on. Consolidation adds none.
- **A quote is not proof of the fact.** It shows that the user wrote those
  words, not that the note follows from them. Leaving out guesses,
  personal details, and one-off requests is only asked of the model.
- Something pasted into the user's own message counts as the user's
  words, so injected text can still reach MEMORY.
- MEMORY can be shown to people in a channel where the user turned that on
  ([0089](0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)).
  What Capture adds is then included.
- A learned skill is judged from requests, replies, and step names alone,
  and can be wrong. It waits as a draft without a notice; the user has to
  ask the bot for it.
- Where a bot's "Skills" approval is Auto, enabling a draft in the chat
  asks nothing further. That the agent does so only on request is
  guidance.
- Notes in different words that say the same or contradict each other can
  stay side by side, above all inside documents.
- In a chat with notes of its own, nothing is remembered automatically
  any more. An explicit request still works.
- The archive and earlier versions keep what was replaced or expired.
  Expired does not mean erased.
- **Not verified:** nothing here has run against a real Codex or Claude
  Code CLI, and how well real models choose facts and skills is unknown.

## Open questions

- Whether this ADR is accepted beyond the direction in the note above,
  above all that Capture stays on by default at the higher cost.
- Whether the two minutes and the six turns should be settings, and
  whether the number of calls needs a cap.
- Whether the app should show learned skills, and where notes came from.
- Whether a chat that had notes should be able to return to automatic
  learning.
- How long the archive and old versions are kept.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
