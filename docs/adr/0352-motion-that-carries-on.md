# 0352 — Motion that carries on

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-30 (summarized from Korean): let the
  characters hop about in the chat list too while they work; when a character
  changes what it does, its movement is cut and the expression changes at once,
  which should not be; and the Inbox should feel as if it sweeps over from left
  to right.
- Drafted by an agent and not approved individually: everything else below, above
  all which moods move in the list, Done there, how a change is drawn, what a
  crowd of moving pictures leaves out, how high small pictures hop, and what
  moves with the Inbox on wide screens and on phones.
- Amends in part (all proposed, their texts unchanged):
  - [0328](0328-bots-show-how-they-feel.md) items 2 and 6: the chat list is one
    more place where a picture moves, and each bot of a group shows its own mood
    there;
  - [0327](0327-the-inbox-beside-the-chat.md) items 1 and 2: the Inbox slides
    into the rail and out of it;
  - [0268](0268-smooth-following-pane-slides-and-exits.md) item 4: on phones the
    Inbox tab slides as well.

## Context

In the chat list the pictures showed a face but never moved. The reason given
in 0328 was that a list can hold over a hundred of them.

Sampled frame by frame, a change of mood had two breaks. A still picture and the
moving one took each other's place in one frame, with a jump of up to 12.5% of
its size and another face. And a moving one first went to rest and stood there
for about 15 frames before its next movement began from the start.

The Inbox and the chat list took each other's place at once.

## Decision

1. **Work moves in the chat list.** While a bot writes a reply or runs a tool or
   command in a chat, its picture in that chat's row moves as in the chat. This
   follows the turn in the chat's log, not a timer. A turn the page saw running
   and that ended well shows Done for the same 4 seconds as the open chat, then
   idle.
2. **What waits holds still.** Waiting for an approval or an answer, Blocked,
   Stopped and Offline show their face without moving, as they can last for days.
3. **Groups.** Only the bots at work move. A row shows a group's first two bots;
   when the one at work is not among them, only the icon and text of the row
   tell. Pictures of other people's bots and rooms stay as they were.
4. **One movement turns into the next.** The old movement goes on underneath
   while the new one takes over, from whatever shows at that moment, also in the
   middle of another change. A bot in the air comes down. Eyes, brows and mouth
   blend; where open eyes would bend out of shape on their way to an arch, they
   pass through a blink. A still picture comes to life for a change of mood, and
   the still image returns only when the figure stands exactly as it does.
5. **Light in a list.** Only pictures in view move. They stop in a hidden page
   and under a pane that covers them. Below 80 pixels a figure is one layer. With
   more than six moving in view, all but the largest stop glancing around, blink
   in turn, and stand still while their list scrolls. At most 24 still pictures
   come to life for changes of mood at the same moment; others just change.
6. **Small pictures hop higher** for their size: below 30 pixels a hop was less
   than half a pixel high.
7. **The Inbox comes from the left.** On wide screens it slides over the chat
   list, within the rail, and off it to the left when it closes. What it covers
   stays in place. The list and the Inbox each keep their own width; the chat
   beside them is laid out once and glides along. On phones it slides over Chats
   or Friends the same way while the tab bar stays. Its curve and time are those
   of the other panes, and a slide that is turned around goes on from where it
   is.
8. **What does not slide.** To and from Settings the change stays immediate, as
   Settings lies over the other tabs. So do a page the browser has already
   animated, a change between the wide and the narrow layout, and the first page.
   A chat opened from the Inbox on a phone still comes from the right.
9. **Reduced motion.** Faces change at once, nothing hops and the Inbox opens
   without a slide.

## Alternatives considered

- **Moving every picture that is not idle.** An unanswered approval would hop for
  days.
- **An own, simpler animation for the list,** such as the still image going up
  and down. Two drawings of one character would not turn into each other.
- **Going to rest between two movements.** That is what looked cut.
- **Pushing the chat list aside,** as a chat on a phone does. The owner asked for
  something that covers. The Inbox is also no step further into what it covers.
- **Animating the width of the rail.** The open chat would be laid out again in
  every frame.

## Consequences

- With 30 bots at work in a list of 40, the page has more to do: 56–66 ms of
  main-thread time per second against 37–40 with still pictures, and 99–112
  against 69–90 beside a chat with a running reply. At rest 99% or more of the
  frames came within 20 ms. While scrolling with a reply streaming, the median
  (16.7 ms) and the 95th percentile (33.4 ms) are those of still pictures, with
  73–98 frames over 20 ms in 8 seconds against 55–86. Measured in a development
  build in headless Chromium, drawn in software, on a busy machine.
- On wide screens the chat pane's edge steps by half of what the rail gains, 36
  pixels at the default width, before it glides the rest.
- A command of a person that was cut by a restart of the engine leaves no end in
  the log, so its bot keeps moving until the chat's next message, like the icon
  beside it.
- After a fresh load, a tool call older than the newest 100 events shows as
  thinking instead of working. It still moves.
- No change of the engine, its data or its events.
- **Not verified:** Safari or any other WebKit view, Firefox, real phones, the
  macOS window, a graphics card, and a run against a real engine.

## Open questions

- Whether the drafted details are accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
