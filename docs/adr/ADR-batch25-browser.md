# ADR-batch25-browser — Browser view: come forward, sharper, one tab per chat

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (requests and the choices marked owner-decided);
  details drafted

The number is given when the branches of this batch are merged.

## Context

The owner reported on 2026-12-31 that the screen view does not open while it
is open already. While a view was live, "Screen" in the chat header only
changed its pin ([0082](0082-one-screen-for-computer-and-browser.md) item 6):
nothing visible happened, and a second press let go of the pin, so the view
closed 30 seconds after the work. A bot's approved `open_screen` or
`open_browser` for the view already shown changed nothing either, because its
address was the same.

## Decision

1. **"Screen" always shows its effect.** While a small view is live, a press
   makes it large and pins it; while it is large, a press makes it small and
   leaves the pin. An inactive view connects again. A view that waits for a
   screen that cannot be shown leads to standby, which offers another one.
   This replaces "A view is open" in 0082 item 6; the pin is changed in the
   view's menu. The connection stays the same.
2. **Asking for the view that is open brings it forward** in the same way, for
   `open_screen` and `open_browser`. Another target still replaces it in place.

## Alternatives considered

- Keep the button as the pin and only never unpin with it: a press on a small
  view would still show nothing.
- Close the view with a second press: the `×` does that, and it would end a
  view the user meant to open.

## Consequences

- The header no longer unpins a view; "Pin screen" in the menu does.
- Not verified on real devices.

## Open questions

None yet.
