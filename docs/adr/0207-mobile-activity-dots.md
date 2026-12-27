# 0207 — Mobile activity dots

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (pending)
- Supersedes [0028](0028-quiet-connection-and-status.md) item 2 and
  [0124](0124-open-the-saved-server-directly.md) item 3 only for the
  appearance of the indicator on mobile.

## Context

The user pointed out that the sweeping bar at the top of the phone looks
like a browser loading a page. The app needs to signal activity, not how
much of a page has loaded.

## Decision

1. In the mobile layout, show three small dots centered just below the
   top safe-area inset, without a track. Use the same signal while the
   web app starts, pairs a device, connects or reconnects.
2. Pulse the dots gently in sequence. Keep them still when the user
   prefers reduced motion. Keep the accessible description of the activity.
3. Keep the thin strip on wide screens. In both layouts the indicator
   disappears once connected. Do not replace it with an online badge.

## Alternatives considered

A shorter strip would still look like page progress. Showing nothing
could make a slow start look like a frozen app.

## Consequences

The signal takes less space across the top of a phone and may be easier
to miss. Pairing prompts, connection warnings and the option to reload
after a slow or failed start remain separate.

## Open questions

Whether the project owner accepts the dots as the mobile indicator
([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
