# 0200 — Mobile messenger navigation

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: make mobile feel like a familiar messenger, with a
  navigation bar separating screens. The layout and defaults below are drafts.
- Amends [0027](0027-conversation-first-workspace.md) item 3,
  [0165](0165-people-and-node-controls.md) item 1 and
  [0172](0172-personal-inbox.md) item 1 for narrow navigation, and
  [0103](0103-compact-mode-for-the-chat-list.md) items 2 and 4 for the
  default and how the browser remembers a choice.
- Proposed [0202](0202-mobile-tabs-and-new-chat.md) replaces the narrow
  Settings dialog with a fourth page and adds feedback to each tab tap.
- Superseded in part by [0300](0300-calm-floating-chat-layout.md) (proposed),
  only that wide screens start with compact rows: previews are the default at
  every width.

## Context

On a phone, switching between contacts, conversations and requests meant
finding icons at the foot of Chats. One-line rows fit more chats but hide
what was said last.

## Decision

Below 64rem, keep an icon-only bar above the bottom safe area on the
Friends home screen, Chats list and Inbox. Give each icon an accessible
name and use a solid icon for the current screen. Settings
opens the existing dialog rather than a fourth page. Keep the bar out of
conversations, including shared rooms, new chats and detail screens.
Leave [wide navigation](0182-workspace-navigation.md) alone.

Give Chats its own heading, search and New chat action. With no saved
choice, show the latest message on narrow screens and compact rows on wide
screens. Save an explicit Compact Mode choice as `true` or `false` in
`croffle.compact-chats` across widths. Keep the existing
[Mac and Windows preferences](0150-mac-app-without-the-keychain-and-saved-view-settings.md).

## Alternatives considered

Keeping the bar in a conversation would leave less room for messages and
compete with the composer when the keyboard opens.

## Consequences

Anyone looking at the phone can see message previews by default. Turning
on Compact Mode hides them. Previously, turning it on removed the saved
choice, so older explicit on choices cannot be distinguished from no choice.

## Open questions

None yet.
