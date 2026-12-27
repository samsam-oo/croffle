# 0216 — Make the bot import picker optional

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Amends [0213](0213-discover-bot-folders.md) and
  [0215](0215-detect-local-bots-on-desktop.md) only for manual local import.

## Context

Opening a folder picker on **Local** makes a folder look mandatory even
when the user already has exported files.

## Decision

Selecting **Local** never opens a picker. Recognize bots in dropped files
or folders. Offer **Choose files** and a secondary **Choose folder**.
Keep desktop detection and named node discovery unchanged.

## Alternatives considered

Browsers can't silently search the device. Searching a node instead
could disclose folder names from a different computer without a choice.

## Consequences

Users without desktop detection can import files without selecting a
folder or choose a connected computer for automatic discovery. See the
[import guide](../documents.md#import-a-bot).

## Open questions

None yet.
