# 0204 — Mobile conversation details and selection review

- Status: proposed
- Participant sheet in item 1 superseded by [0220](0220-chat-details.md)
  (proposed): open a separate page.
- Item 3 superseded in part by [0208](0208-bots-for-this-chat-only.md)
  (proposed): keep sharing confirmation only in Friends.
- Item 4 amended in part by
  [0268](0268-smooth-following-pane-slides-and-exits.md) (proposed): phone
  panes slide over their full width, and sheets have an exit. In the
  implementation note, a sent message moves into place as soon as it is
  sent, per [0267](0267-show-sent-messages-at-once.md) (proposed). The chat
  under **Chat details** stays rendered and is no longer `inert`, per
  [0291](0291-motion-that-holds-in-webkit.md) (proposed).
- Item 2 amended in part by [0327](0327-the-inbox-beside-the-chat.md)
  (proposed): a reload keeps the way back to Inbox.
- Date: 2026-12-27
- Deciders: project owner (pending)
- Extends [0200](0200-mobile-messenger-navigation.md) and
  [0202](0202-mobile-tabs-and-new-chat.md).

## Context

A phone header can cut several bot names down to fragments. Opening a
reply can also take someone away from a filtered Inbox. In a long list
of friends and bots, a count alone doesn't tell you who you checked.

## Decision

1. On phones, show the bot count under the title of a private group chat.
   Tapping the header opens a read-only sheet with the full title and
   bot names in order, marking the lead. Keep names inline on wide screens.
2. When a conversation opens from [Inbox](0172-personal-inbox.md) on
   mobile, take **Back** to Inbox with the same view and **Unread only**
   setting. Don't infer an Inbox visit from a message link alone.
3. In **New chat** and [**Share bots**](0195-share-bots-in-friends.md),
   offer **Selected** to review just the checked entries and uncheck any
   mistakes. Keep the same removal rules and sharing confirmations.
4. Use gentle transitions for mobile screens and sheets. Switch instantly
   when the device requests reduced motion.
5. Request the same light feedback as a tab tap when checking or
   unchecking entries in **New chat** or **Share bots**, changing Inbox
   filters or changing a chat's model, effort or **Fast** setting.
   Don't request feedback for every tap.

## Alternatives considered

None recorded.

## Consequences

The full group list takes a tap on phones. Inbox can have fewer results
on return if opening the conversation marked activity as read. Reviewing
selections alone never grants access or starts a chat.

**Implementation note (2026-12-27):** On narrow screens, a message you
just sent glides gently into place. Reopening a chat or loading history
doesn't replay the motion. With reduced motion, messages appear at once.

## Open questions

None yet.
