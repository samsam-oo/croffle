# 0328 — Bots show how they feel

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-29 and 2026-12-30 (summarized from Korean):
  make the characters more three-dimensional and give them expressions while
  they work, are stopped and so on. No waffle holes, but a personality of its own
  for each character. Body and eyes in one style, and matte accessories on a
  matte body. Slightly smaller eyes, and a face whose proportions fit each shape.
  Bolder expressions and real hops. The owner approved the look of a rendered
  preview for the app on 2026-12-30.
- Drafted by an agent and not approved individually: everything else below, above
  all which moods there are and when each shows, the six personalities and their
  names, "Auto" from the name, the sixth word of the look, where a picture moves,
  and reduced motion.
- Amends in part (both proposed, their texts unchanged):
  - [0300](0300-calm-floating-chat-layout.md) item 9: the pastry is matte instead
    of glossy and has no waffle print. The name also gives a personality. In a few
    places the pastry is drawn in the page and moves instead of being one image;
  - [0307](0307-customize-a-bots-picture.md) items 1 to 3, 5 and 6: a sixth part,
    Personality, with a tab of its own, and up to six words in `look`. Because of
    the new drawing, a bot nobody customized no longer looks as before.

## Context

A bot without a photo is a small pastry whose shape and color come from its name
or from the user's choice. Its face was always the same. Whether a bot was at
work, waiting for an answer or had failed was said only by text and icons, and
two bots of the same shape and color had nothing of their own.

## Decision

1. **One soft look.** Body, face and accessories are matte, with rounded shading.
   The waffle print is gone. The place and size of the face are set for each
   shape. The seven shapes, eight colors and all accessories stay, and a name
   gives the same shape and color as before.
2. **Nine moods.** The picture shows what the bot is doing in that chat:

   | Mood | When |
   |---|---|
   | Idle | Nothing else applies |
   | Thinking | It writes a reply |
   | Working | A tool or command runs |
   | Asking | A question waits for the user |
   | Waiting | An approval waits for the user |
   | Blocked | Its last reply failed |
   | Done | It has just finished; for a few seconds, then idle |
   | Stopped | A person stopped its last reply |
   | Offline | The engine can't be reached |

   Opening a chat that finished earlier shows no Done. When an approval and a
   question of the same bot are open, Waiting shows, as in the status beside it.
   In a group, only the bot that is acting shows a mood, except that all of them
   show Offline.
3. **Six personalities.** Relaxed, Lively, Meticulous, Shy, Cool and Quirky. Each
   has its own eyes, mouth and posture, and its own way to show and move in every
   mood. **Auto** takes one from the bot's name, independently of shape and color.
4. **Chosen like the other parts.** Under **Edit profile**, the tab
   **Personality** stands beside Shape and Color and starts with Auto. Each choice
   shows on this bot's own picture. It is about the picture only and has nothing to
   do with **Role and personality**, the text the bot follows. The bot learns
   nothing of it.
5. **Storage.** The choice is one more word at the end of `look`, such as
   `heart mint beret shy`, so looks saved earlier stay as they are. `look` now
   holds up to six different words (migration `0142`). The engine still checks
   only their form.
6. **Movement in a few places only.** The pastry moves in the chat header, beside
   the reply being written, and at the top of the bot's profile and of **Edit
   profile**. Everywhere else, the choices of the picker included, it is a still
   picture. Moving and still pictures come from the same drawing.
7. **Reduced motion.** With the system's setting for less motion, the face still
   changes with the mood, but nothing moves.
8. **Text and icons stay.** At 20 pixels a face is not clear enough to be the only
   sign, and screen readers skip it. Nothing that was said in words or by an icon
   goes away.

## Alternatives considered

- **Still pictures only.** One for each mood, without any drawing in the page. It
  is lighter, but nothing would hop, and a face would jump from one mood to the
  next.
- **A 3D library.** Not evaluated in depth: a large download and a graphics
  context for a few small faces.
- **Lottie or Rive.** Not evaluated in depth: a player to ship, and animation files
  to keep for every shape, color, accessory and personality, which today come from
  one piece of drawing code.
- **Movement everywhere.** Not chosen: a chat list can hold over a hundred
  pictures, which would be slow and restless.

## Consequences

- **Every bot without a photo looks different** after the update, although its
  shape and color stay.
- The engine and the web app are updated together, with a migration. An app tab
  from before the update doesn't know the new word: it keeps it, but can drop it
  when that tab saves a look with all five other parts.
- The 56 looks a name gives become 336 with the personality. A personality added
  later must not change what Auto gives existing names.
- **Photos show no mood.** A bot with a photo looks the same whatever it does.
- **Other people's bots** show the personality their name gives, in friends' chats
  and shared rooms, not the one their owner chose, and no mood.
- **At 20 pixels** some moods are hard to tell apart, above all thinking and
  working.
- **WebKit risk.** The soft shading uses blur filters, which can be slow to draw
  in WebKit, above all while the picture moves.
- **Not verified:** Safari or any other WebKit view, and real phones.

## Open questions

- Whether the project owner accepts the drafted details, above all the moods, the
  personalities and the places where the picture moves
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether the moving pictures are smooth enough in WebKit and on real phones. If
  not, the blur filters or the movement have to go there.
