# 0442 — New chat's composer at the bottom, and the phone's keyboard

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner
- Owner directions, 2027-01-01 (summarized from Korean):
  - On a phone the composer of New chat sits at the bottom, right above the
    keyboard. Chosen from two drafts: the large composer as it is, with its
    model row, moves down; the recipients stay at the top.
  - On an iPhone the key that read "Send" adds a line. Only the button sends.
  - "Jump to latest" keeps the keyboard open. Only scrolling by hand closes it.
- Drafted details, not individually owner-approved: what a keyboard attached to
  an iPad does, which other fields follow, where errors show.
- Amends item 8 of [0377](0377-mentions-anywhere-and-multiline-answers.md) (New
  chat grows downward) on a phone only, and the "Send" key of
  [0059](0059-phone-chat-in-the-visible-screen.md) on an iPhone and iPad only.

## Context

On a phone New chat had its composer under the recipients, with empty space
down to the keyboard, and it fell by 185px as the first message was sent. The
keyboard of an iPhone has no Shift+Enter, so it could not add a line. Pressing
"Jump to latest" moved the focus to the log, which put the keyboard away.

## Decision

1. **New chat on a phone** (under 64rem wide): title and recipients at the top,
   the composer and its model row at the bottom, where those of the chat will
   be. The text field starts three lines tall and grows upward to 352px at most,
   and less where the recipients would not fit; then the text scrolls. On the
   first send only the height shrinks. Its bottom edge and the model row stay. A
   failure to create the chat shows above the composer. The wide layout is
   unchanged.
2. **Enter on an iPhone or iPad** adds a line, in the app and in browsers, in
   every field that sends or saves a message: chats, New chat, rooms, editing a
   message and the reply in an in-app alert. The key has its usual label. A
   private brief keeps "Next", which sends nothing. Computers and Android are
   unchanged.
3. **A keyboard attached to an iPad** cannot be told from the on-screen one: the
   browser reports the same Enter for both. So Enter adds a line there too, and
   Command+Enter or Ctrl+Enter sends. Enter takes a suggestion only after an
   arrow key chose it.
4. **"Jump to latest"** leaves the focus in the message field. The app closes the
   keyboard only for a finger that swipes or taps beside the controls, never for
   a scroll of its own.

## Alternatives considered

- The composer of an open chat in New chat: recommended for not moving at all on
  the first send; the owner chose the large one.
- Telling the keyboards of an iPad apart by the visible height: a floating
  on-screen keyboard covers nothing, so its Enter would send by surprise.

## Consequences

- No change in the engine, the protocol or the apps; the iOS app shows the
  served web app.
- Checked in Chromium with a simulated keyboard. A real iPhone, an iPad with a
  keyboard, and Korean input on them are unverified.

## Open questions

None yet.
