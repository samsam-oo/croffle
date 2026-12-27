# 0028 — Quiet connection and status indicators

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Superseded in part by [0207](0207-mobile-activity-dots.md) (proposed):
  the mobile strip in item 2 only.
- Supersedes, in part: [0027](0027-conversation-first-workspace.md)
  item 2, where the rail holds the connection state at its top and a
  connection problem shows as a strip across the workspace. The rest of
  0027 stands.
- Builds on: [0024](0024-tonal-chat-app-design.md) (tonal direction) and
  [0025](0025-m7-ai-sign-in-from-chat.md) (the always-visible AI status,
  which is not changed).
- Note: on 2026-12-20 the project owner asked to remove the redundant
  "Online" indicators and suggested a loading bar at the top while the
  app is not connected (summarized; owner-directed, not drafted defaults).
- These directions do not accept this ADR as a whole. The strip, the
  states it covers, and the scrolling rules are implementation defaults
  drafted for this change.

## Context

A healthy app repeated that it was fine: an "Online" badge at the top of
the rail, "Online" on every node row, and "Idle" in the chat header.
Separately, reading to the end of a long conversation could move the
whole workspace, taking the rail header and composer out of place.

## Decision

1. **Quiet healthy states (owner-directed).** Nothing says that things are
   normal: no connection badge while connected, no "Online" on node rows,
   and no status in the chat header while the bot is idle. The rail
   header holds only the brand.
2. **Connection strip (owner-suggested; details drafted).** While the
   device connects, or reconnects after losing the engine, a thin
   indeterminate progress strip runs across the top of the workspace,
   named for assistive technology, and disappears once connected. It
   replaces the connection state and problem strip of 0027 item 2.
3. **What still shows (drafted).** Unavailable nodes stay marked
   ("Offline"), bots that are replying, running, or need approval keep
   their status, and errors or questions with an action (a pairing link
   to confirm, a failure with a retry) stay as notices. Controls that
   need the engine stay disabled with their reason while disconnected.
4. **Panes scroll on their own (drafted).** The page never scrolls; the
   rail, the message log, and the screen panel each scroll inside
   themselves, so reading a long conversation never moves the rest of the
   workspace.

## Alternatives considered

- Keep a dot without the word "Online": not chosen; it still reports a
  healthy state.
- Show disconnection only as a notice: not chosen; the owner suggested a
  loading bar, and a strip does not take space from the conversation.
- Only stop the page from scrolling: not chosen; it hides the symptom
  instead of keeping each pane's scrolling inside that pane.

## Consequences

- A connected app shows no connection state at all; its absence, and
  enabled controls, mean it is connected.
- The end-to-end demo checks that a long chat scrolls only inside the
  message log ([docs/quality.md](../quality.md)).
- No engine, wire, or API change; 0027 and this ADR stay proposed.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether a long outage should add an explanation or a retry beside the
  strip.
