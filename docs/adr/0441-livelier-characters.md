# 0441 — Livelier characters, larger in the chat list

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (direction and confirmed drafts); details pending review
- Owner direction in chat, 2027-01-01 and 2027-01-02 (summarized from Korean):
  make the characters cuter and livelier, at the middle of three rendered steps;
  make them moderately larger where chats are listed; beside messages they hold
  still, and only the one by the chat's title moves. Which bots move in the chat
  list stays as it is.
- Confirmed from drafts: the face with larger eyes, a small mouth and rosy
  cheeks; the softer bodies; the strength of the movement; the sizes in item 4.
- Drafted by an agent and not approved individually: everything else below.
- Amends in part (all proposed, their texts unchanged):
  - [0328](0328-bots-show-how-they-feel.md) item 1 (the drawing) and item 6:
    the picture beside the reply being written no longer moves;
  - [0352](0352-motion-that-carries-on.md) item 6 (how high small pictures hop);
  - [0103](0103-compact-mode-for-the-chat-list.md) and
    [0300](0300-calm-floating-chat-layout.md): the sizes of the pictures in the
    chat list.

## Context

The characters were small in the chat list, their faces faint at that size, and
their movement easy to miss. In an open chat several moved at once: the one by
the title and up to three beside messages.

## Decision

1. **The drawing.** All seven shapes are rounder. Eyes are larger and catch the
   light, mouths are smaller, and cheeks show at every size. A small picture on a
   screen with fewer than 1.5 pixels to a point leaves out the light in the
   eyes, where it would be a smudge. Names and saved looks give the same shape,
   color, accessories and personality as before.
2. **The movement.** Each of the nine moods has a stronger movement with a soft
   swing at its end: breathing, leaning back to think, hops at work, leaning over
   to ask. Now and then an idle, thinking or waiting character does something of
   its own, such as a stretch or a look around, by its personality. It leans
   towards a mouse pointer; pressed, it is squashed, then hops and smiles. The
   press still does what it did.
3. **Where.** In the chat header, also of chats with friends, in the profile, and
   in the chat list by the rule of 0352. Beside messages a picture shows the mood
   but never moves, not even from one mood to the next. So does the small floating
   chat.
4. **Sizes in the chat list**, in CSS pixels. Pictures of people there follow, so
   that titles line up. All other pictures keep their size.

   | Row | Before | Now |
   |---|---|---|
   | Two lines, wide screen | 32 | 36 |
   | Two lines, phone | 48 | 54 |
   | One line, or a fork under its source | 20 in 24 | 24 in 28 |
   | The same fork on a phone, two lines | 30 in 36 | 36 in 42 |
   | Each of a group, two lines | 20, phone 30 | 22.5, phone 33.75 |
   | Each of a group, one line | 16 | 19 |

   A row with two lines is 52 pixels high instead of 50 on wide screens. All
   other rows keep their height, and the ring of
   [0428](0428-chat-list-by-touch-and-a-menu-for-each-place.md) its corner.
5. **Light.** What repeats is `transform`, `translate`, `rotate` and `scale`, run
   by the browser's compositor. React draws nothing for it. A blink or
   a glance draws the face anew for a few frames, as before. Out of view, in a
   hidden page and under another pane nothing runs, no timer either. With more
   than six moving in view they take turns with what they do of their own, and
   blink in turn as before.
6. **Reduced motion.** Nothing moves, by itself or by a press; the face still
   changes with the mood.

## Alternatives considered

- **The strongest step.** Not chosen by the owner.
- **Larger pictures in the same rows,** by cutting the room around them. They
  touched their neighbors' text while they hopped.
- **Movement beside the reply being written.** The owner asked for stillness
  there.

## Consequences

- Every bot without a photo looks a little different after the update.
- Engine, data and stored looks do not change.
- A hop can leave its box by about a fifth of the picture for a moment. Nothing
  clips it, and rows have room for it.
- Measured in a development build in headless Chromium at a quarter of the
  CPU's speed, in main-thread time per second: 3 at work 64 ms, 6 at work 98 ms,
  30 at work in small rows 97 ms, 30 idle 120 ms. One in the header of an open
  chat, at full speed, is within the noise (12 ms).
- **Not verified:** Safari or any other WebKit view, Firefox, real phones, and
  battery use.

## Open questions

- Whether the drafted details are accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
