# 0307 — Customize a bot's picture

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-29 (summarized from Korean): let people
  customize a bot's picture to give it a concept, for example with glasses.
  Right after, on hearing that shape and color would still come from the name:
  let them decide the color and the shape too.
- Drafted by an agent and not approved individually: everything else below,
  above all which shapes, colors and accessories there are, one picker with
  tabs, where the choice is stored, and the API.
- Amends in part (both proposed, their texts unchanged):
  - [0300](0300-calm-floating-chat-layout.md) item 9: the name picks the shape
    and glaze only as long as the user doesn't. The same name therefore no
    longer always gets the same picture, and renaming a bot no longer always
    changes it;
  - [0166](0166-bot-profile-and-memory-browser.md) item 2: the drawn picture is
    edited together with the name, photo, introduction and personality.

## Context

A bot without a photo is a small pastry, drawn from its name in one of 56
looks ([0300](0300-calm-floating-chat-layout.md)). Two bots can look alike, and
nothing about the picture says what a bot is for. The only way to change it was
to rename the bot or to upload a photo, which replaces the pastry.

## Decision

1. **Five parts.** The user can choose each part of the drawn pastry, at most
   one of each kind. The color is the glaze.

   | Part | Choices | Without a choice |
   |---|---|---|
   | Shape | Croissant, Waffle, Triangle, Twist, Round, Heart, Bitten waffle | Auto, from the name |
   | Color | Caramel, Berry, Sky, Mint, Lemon, Violet, Coral, Graphite | Auto, from the name |
   | Eyes | Round glasses, Square glasses, Sunglasses, Heart glasses, Eyepatch | None |
   | Head | Chef hat, Beret, Beanie, Cap, Crown, Headphones, Graduation cap, Party hat, Ribbon, Flower | None |
   | Neck | Bow tie, Necktie, Scarf | None |

2. **Auto follows the name.** A bot nobody customized looks as before. After a
   rename, a chosen shape or color stays, and one left on Auto follows the new
   name. Accessories stay too.
3. **One picker.** It is in the bot's profile, under **Edit profile**, and shows
   one part at a time under the tabs Shape, Color, Eyes, Head and Neck. Choices
   apply with **Save changes**, like everything else there.
4. **A photo comes first.** A bot with a photo shows only the photo. What was
   chosen for the drawn picture is kept and shows again after **Reset photo**.
5. **Storage.** One text, `look`, stored with the bot but apart from the photo,
   as `profile_look` (migrations `0135` and `0137`). It is empty or has 1 to 5 different
   words, one per chosen part, such as `heart violet round-glasses`. Auto and
   None are stored as no word.
6. **The engine checks the form, the web app knows the catalog.** Any words of
   the right form are stored. The web app doesn't draw a word it doesn't know,
   and keeps it when another part changes as long as there are at most five.
7. **API.** `POST /api/bots/profile` returns `look` from `get`, `photo` and
   `save` ([reference](../documents.md#bot-profile-api)). In `save` it is
   optional: missing means unchanged, so an app tab from before the update
   can't erase it, and `""` clears every choice. A change to it alone checks and
   advances SOUL's version and sends `bot_profile_changed`, as a photo change
   does.
8. **Not for the bot.** Its AI can neither see nor change its picture.

## Alternatives considered

- **Accessories only,** with shape and color always from the name. Drafted
  first. The owner then asked to decide those as well.
- **Saving a customized picture as the photo.** It would need no new field. But
  photos are JPEGs, which have no transparent background, and are shown cropped
  to a circle, so the pastry would lose its outline. Its parts could no longer
  be changed one by one.
- **Accessories on photos.** Not chosen: they are drawn to fit the pastries,
  and nothing says where the face in a photo is.
- **A catalog checked by the engine.** Not chosen: every new shape, color or
  accessory would need an engine update as well.

## Consequences

- The engine and the web app are updated together, with a migration.
- A new shape, color or accessory needs only a change to the web app. In return
  the engine accepts words that no app draws.
- A new shape or color must not change what Auto gives existing names.
- Two bots left on Auto can still share one of the 56 looks. The user can now
  tell them apart without a photo or another name.
- Friends and shared rooms get only a name for other people's bots, so they
  still see the picture that comes from the name, as with photos. It can differ
  in shape and color from the one the owner of the bot sees.
- **Not included:** accessories on photos, presets and a random choice.
- Checked in headless Chromium, the screens at 1440, 390 and 320 pixels against
  a mocked API and the app with a debug build of the engine: a choice is saved,
  survives a reload and shows on a second page and a second device without one.
  **Not verified:** a real phone, and Safari or any other WebKit view.

## Open questions

- Whether the project owner accepts the drafted details, above all the
  shapes, colors and accessories to choose from
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
