# 0024 — Tonal chat-app visual direction

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Supersedes, in part: [0013](0013-design-system.md) owner decision 1,
  owner-delegated item 7, and "A thin-border look is preferred." The rest
  of 0013 stands.
- Note: the direction in Decision item 1 is owner-directed (2026-12-20);
  the token roles, radius steps, and time display are drafted defaults.
- Superseded in part by: [0027](0027-conversation-first-workspace.md)
  (proposed), only where item 2 has `sidebar` also cover a top bar; there
  is no top bar, and `sidebar` is the roster rail. The rest of this ADR
  stands.
- Amended in part by: [0034](0034-ordered-account-and-model-steps.md)
  (proposed), only where item 1's "generous spacing" would apply to a
  bot's step choices and the choices under the composer: those are
  compact (0034 item 14). The rest of this ADR stands.
- Superseded in part by: [0050](0050-white-light-theme.md) (proposed),
  only the warm off-white light surfaces in item 1; light is white with
  neutral grays. Amended in part by 0050 in item 2: a `selected` role
  for selected rows, a `bubble-self-foreground` role, and `bubble-other`
  following `surface-raised` in light. The rest of this ADR stands.
- Amended in part by:
  [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md)
  (proposed), only where item 1 shows tool calls as compact cards: an
  AI tool call is one closed line that opens on request, and a pending
  approval keeps its card. The rest of this ADR stands.
- Amended in part by: [0052](0052-date-dividers-and-event-times.md)
  (proposed), only item 5's "The wire `Event` has no timestamp": events
  carry the engine's append time, and chats show a date divider where
  the day changes. Live arrival times, no time of day in replayed
  history, and no invented times stand. The rest of this ADR stands.
- Proposed exception to items 1 and 3:
  [0162](0162-one-frame-around-the-chat-pane.md) frames only the chat
  pane when it sits beside the chat list.
- Amended in part by: [0300](0300-calm-floating-chat-layout.md)
  (proposed): on wide screens the chat header floats over the thread
  (item 1), the tone values of item 2 change, avatars keep the outline of
  their shape (item 4), and the frame of 0162 goes. The rest of this ADR
  stands.

## Context

[0013](0013-design-system.md) set a Grok Bot-like light theme and a
Linear-like dark theme, both separating regions with thin lines in a dense
layout. On 2026-12-20 the owner asked instead for a calmer, chat-app look.

## Decision

1. **Direction.** Calm and restrained: large soft shapes, generous spacing,
   quiet type, almost no chrome. The app reads as a messenger: a roster
   with avatar, name, preview, and state; a sticky chat header; grouped
   message bubbles that distinguish senders; a large rounded composer docked
   at the bottom; tool calls and approvals as compact cards in the thread;
   on mobile, the list and then the chat. Regions differ by background
   tone, not lines, in both themes. Light (main) uses warm off-white
   surfaces with a near-black accent; dark uses deep neutrals layered by
   lightness. Text keeps 4.5:1 contrast, state indicators 3:1.
2. **Tonal roles.** New color roles: `sidebar` (roster and top bar),
   `surface` (right panel, inline cards), `surface-raised` (selected rows,
   dialogs), `surface-sunken` (inset code), `bubble-self` (the user's
   messages, strong ink), and `bubble-other` (the bot's messages).
   `background` is the chat canvas and `input` a tinted field fill.
3. **Borders.** No decorative borders or dividers. Borders remain only for
   accessibility: the checkbox boundary, focus rings, and outlines under
   forced colors, where background tones are not shown.
4. **Radius.** New steps `xl` (16px) for rows and cards and `2xl` (24px)
   for bubbles, the composer, and dialogs; avatars and icon buttons are
   round. The lint allows these steps; no other rule changes.
5. **Times.** The wire `Event` has no timestamp. Messages received live
   show their local arrival time; replayed history shows none, and no time
   is invented.

## Alternatives considered

- Keeping thin lines with retuned colors: rejected by the owner.
- Shadows instead of tone: adds the chrome the owner asked to remove.
- Synthetic times for replayed messages: misleading.

## Consequences

- Each tone step must stay visible in both themes while meeting contrast.
- History has no times until events carry one, which needs a wire change.
- No engine, wire, or behavior change; 0013 and this ADR stay proposed.

## Open questions

- Whether events should carry a time so history can show one.
- Owner acceptance of 0013 and this ADR ([CONTEXT.md](../../CONTEXT.md)).
