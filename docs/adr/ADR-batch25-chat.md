# ADR-batch25-chat — Chat on a phone and quiet activity

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (the designs marked below); the rest is drafted

The number is assigned when the branch is merged.

## Context

The owner asked for several fixes to the chat screen on 2026-12-31 and chose
from mockups: a floating phone header, a long press that feels like an iPhone
app, calmer activity between messages, and a smaller row of buttons under a
message. They also reported tooltips cut off at the last message, the Inbox
page sliding over the others on a phone, and broken layouts.

## Decision

1. **Phone header** (owner: 25A). Below 64rem a chat's header is no bar: Back,
   a pill as wide as its content and the screen button float over the log,
   which fades out under them. The pill has the avatar, the title and the
   bot's name, or in place of the name what the bot is doing. Its color follows
   the theme, without a blur, which could cost iPhone frames. The notification
   button moves into the menu of the pill; wide screens keep it. This replaces
   [0300](0300-calm-floating-chat-layout.md) item 11 and the title row of
   [0204](0204-mobile-conversation-details.md) item 1.
2. **Long press** (owner: 17A). By touch, the page behind dims and blurs, the
   message stays sharp, and its menu stands below it, or above without room:
   at the right for the user's own, else at the left. A right click and menu
   buttons are unchanged. An on-screen keyboard that moves no longer closes a
   menu.
3. **Activity** (owner: 23B). Compactions, ended background jobs, tool calls,
   automation notes and notices between bots are rows of 32px, also by touch.
   Those in a row are joined by one vertical line through their icons. None
   has a horizontal rule, which amends
   [0385](0385-bot-waits-full-replies-and-compaction-divider.md) item 3, and
   compactions in a row show as one. All of a job's row opens its log. The
   avatar stands by a bot's first message, not by its tool calls, which amends
   [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md).
4. **Buttons under a message** (owner: 28B). For a mouse, icons are 14px in
   24px buttons. They show while the pointer is on the message or their line,
   not beside it, rise in over 200ms, and name themselves after 300ms. Touch
   sizes are unchanged. This is an exception to the icon sizes and the 32px
   minimum height of [0013](0013-design-system.md); the lint
   allows `size-3.5` in `MessageFoot.tsx` alone.
5. **Tooltips** are in the top layer, so no scrolling pane cuts them off, and
   flip at the edges of the screen.
6. **Inbox tab**. Below 64rem it opens and closes at once, like the other tabs.
   The slide of [0352](0352-motion-that-carries-on.md) item 7 stays on wide
   screens, and so does the slide from the Inbox into a chat and back.

## Alternatives considered

- Header: Back inside a pill at the left.
- Long press: a sheet from the bottom; a thin bar over the message. The
  native iOS menu was not chosen, as it needs a new app and a second menu.
- Activity: even spacing with the compaction rule kept; folding past activity
  into one line.
- Buttons: a smaller background only, shown from the whole row as before.

## Consequences

- Only the web app changes; a new engine deployment delivers it.
- Rows of activity are shorter than the 44px touch target of
  [0013](0013-design-system.md), as in the chosen design.
- Checked in Chromium with simulated touch, safe areas and keyboard sizes.
  Real iPhones, WebKit and screen readers are unverified, including the cost
  of the blur behind a long press.

## Open questions

- Should activity rows keep a 44px target on touch screens?
- Should wide screens move the notification button into the menu too?
