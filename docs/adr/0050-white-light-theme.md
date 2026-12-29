# 0050 — White light theme

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Supersedes, in part: [0024](0024-tonal-chat-app-design.md) item 1,
  only the warm off-white light surfaces, and
  [0027](0027-conversation-first-workspace.md) item 6, only the warm
  light tones (porcelain canvas, stone rail, charcoal ink). The rest of
  both ADRs stands.
- Amends, in part: [0024](0024-tonal-chat-app-design.md) item 2 (a
  `selected` role for selected rows, a `bubble-self-foreground` role, and
  `bubble-other` following `surface-raised` in light) and
  [0027](0027-conversation-first-workspace.md) item 5 and its consequence
  that avatar colors do not follow the theme (the light avatar paper is
  neutral; the inks and the dark paper do not change).
- Note: on 2026-12-20 the project owner said the light theme was not
  white and approved a proposal to redesign the light theme alone as a
  pure white one (summarized; owner-directed). After the first preview
  the same day, the owner corrected the draft: the bot's replies are in
  light gray bubbles again, not unfilled text on white (owner-directed).
  The values below are drafted defaults.
- Amended in part by [0300](0300-calm-floating-chat-layout.md) (proposed):
  other values for the grays of items 2 and 3, no avatar paper (item 5), and
  a 1px outline around the message field (item 6). The white canvas and the
  gray bubbles stand.

## Context

The light theme of [0024](0024-tonal-chat-app-design.md) and
[0027](0027-conversation-first-workspace.md) used warm, slightly yellow
grays for every surface, so it read as ivory rather than white. The owner
asked for a white light theme. Regions are still told apart by tone, not
lines or shadows.

## Decision

1. **Light only (owner-directed).** Only the light token values change.
   The dark theme, its bubbles, and its avatar paper keep their current
   appearance.
2. **White canvas (owner-directed; values drafted).** The chat and the
   Settings page are pure white (`#FFFFFF`). Neutral grays without a warm
   tint tell the other regions apart: the rail about `#F7F7F8`, the right
   panel about `#FAFAFA`, the message field about `#F3F3F4`, and a
   selected roster or Settings row about `#EAEAEC`. `surface-raised` is a
   soft neutral near `#F6F6F7`, so Settings groups and cards sit slightly
   recessed on the white page.
3. **Messages (owner-directed; values drafted).** The user's messages
   are a light gray bubble with dark text. The bot's replies are a light
   gray bubble too, the `surface-raised` tone near `#F6F6F7`.
4. **Text (drafted).** Text is about `#171717`, quiet text `#5F5F66` or
   darker so it still reads on a selected row, and the primary color
   about `#18181B`. Text keeps the 4.5:1 contrast of 0024, state
   indicators 3:1.
5. **Tokens (drafted).** `web/src/tokens.css` gains the roles
   `selected` (light about `#EAEAEC`, dark the current `surface-raised`),
   `bubble-self-foreground` (light the `foreground`, dark the
   `primary-foreground`), and `sidebar-raised`, the fill of the Settings
   search field and the phone Settings lists that sit on the `sidebar`
   (light white, so they are not gray on the same gray; dark the current
   raised fill, unchanged). In light, `bubble-other` follows
   `surface-raised` and `background` is pure white. The light
   `avatar-paper` is a neutral near white; the inks stay. Item 6 adds
   `field-ring`. No borders or shadows are added, and the lint rules of
   [0013](0013-design-system.md) do not change.
6. **Focus outline (owner-directed; values drafted).** The owner asked
   for a lighter focus outline. In light, `ring` is about `#7E7E85`, and
   a new `field-ring` role, the focus outline of `Input`, `Textarea`, and
   the message composer, is about `#8C8C90`; in dark, `field-ring`
   follows the existing `ring`. Outlines stay 2px and keep at least 3:1
   against the adjacent surface (`#8C8C90` is 3.02:1 on `#F3F3F4`).

## Alternatives considered

- Retuning the warm grays lighter: not chosen; the owner asked for white.
- Changing both themes: not chosen; only the light theme was the problem.
- The bot's replies as unfilled text on white: drafted first, then
  rejected by the owner after the first preview.
- Borders or shadows to separate regions on white: not chosen; they add
  the chrome 0024 removed.

## Consequences

- Tone steps on white are small; each must stay visible, and the inks
  must keep their contrast on the neutral avatar paper.
- The changed light screens still need the first-view review of
  [0032](0032-at-a-glance-ui-and-first-view-review.md).
- No engine, wire, or behavior change.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
