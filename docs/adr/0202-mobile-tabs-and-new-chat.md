# 0202 — Mobile tabs and New chat

- Status: proposed
- Item 4 amended in part by
  [0377](0377-mentions-anywhere-and-multiline-answers.md) (proposed;
  owner-confirmed draft 08, 2026-12-31): before the first send the title and
  first text line stay put while the field grows downward and the send button
  moves down, to a 384px desktop / 352px mobile text-field ceiling or earlier
  text-only scrolling in short visible space. After the first send the existing
  chat behavior is unchanged. Historical text below is unchanged.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: give Settings its own tab, add light feedback to each
  tab tap, improve the placement of Unread only and put New chat at the
  bottom on mobile.
- Item 3 amended in part by [0327](0327-the-inbox-beside-the-chat.md)
  (proposed): **Unread only** is an icon button at the same place.
- Amends [0200](0200-mobile-messenger-navigation.md) and
  [0026](0026-settings-window-and-autosave.md) for narrow Settings, and
  [0074](0074-flat-chats-folders-and-a-helper-model.md) item 4 for the draft.

- Superseded in part by [0378](0378-scroll-and-navigation-without-surprises.md)
  (proposed), item 1: the four tab roots, including the Settings list, have no
  in-app back swipe. Returning from a Settings detail to its list remains.

## Context

Settings looked like a fourth destination but opened over the other three.
On a phone, the first message field sat higher than it does in a chat.

## Decision

1. Below 64rem, show Settings as a page, not a dialog. Mark just one tab
   current. Use the same background and consistent heading and list text
   sizes across the four main screens. Align Back at the top left on
   detail pages.
   Keep the bar on the phone's Settings list, not on a detail
   page. “Back to settings” returns to the list. A back swipe from the
   list returns to the previous screen. Where the rail and page fit side
   by side, keep the bar under both. At 64rem and above keep the dialog.
   Reuse the [pages and links](0168-settings-navigation.md).
2. Request light feedback on every bottom tab tap, even on the current
   tab: native selection feedback in the iOS app or a short vibration
   where supported. Navigation does not depend on feedback.
3. On phones put **Unread only** beside the [Inbox](0172-personal-inbox.md)
   title. It applies to all four views.
4. On mobile dock the first-message draft at the bottom of the
   [visible screen](0059-phone-chat-in-the-visible-screen.md). On phones,
   **To** and **Add people** open a bottom sheet.
   Keep the centered draft and recipient dialog on desktop.
   On phones, show the full model and effort labels below the message
   field and keep account names available in the picker.
5. If a message link points into an [archived chat or
   folder](0057-archived-chats-in-settings.md), say which needs restoring
   and offer **Archived chats**. If the chat
   is unknown, report only that the message is unavailable. Never restore
   an item automatically or substitute a different chat.
6. Match [Share bots](0195-share-bots-in-friends.md) to the New chat
   picker: a bottom sheet on phones and a compact dialog on desktop.
   Show bot search, checkboxes, the selected count and the warnings
   about AI use and private memory. Require **Share** for the named
   friend. Do not create a chat.

## Alternatives considered

Keeping the Settings dialog would still require closing it before switching
between tabs. Centering the draft leaves a gap below the message field.

## Consequences

Switching tabs no longer requires dismissing Settings. Devices without
haptic support still show the current tab. Tab feedback has not been
verified on physical devices.

**Implementation note (2026-12-27):** On mobile the bottom bar used to
rise above the on-screen keyboard during search. It now hides when the
keyboard reduces the [visible area](0059-phone-chat-in-the-visible-screen.md)
and returns when the keyboard closes. Focus alone doesn't hide the tabs,
so they remain available with a hardware keyboard.

On phones, **Search** in **Chats** and **Friends** dismisses the keyboard
without clearing the query. Enter that confirms an IME composition does
not dismiss it. Tapping a field or the composer leaves the caret visible
with less emphasis on the outline. Keyboard navigation and forced colors
keep the [focus rings](0050-white-light-theme.md).

## Open questions

None yet.
