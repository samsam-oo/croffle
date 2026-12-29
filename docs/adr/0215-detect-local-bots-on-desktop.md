# 0215 — Detect local bots on desktop

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- [0233](0233-node-home-and-bot-import.md) (proposed) changes the
  named-node alternative below, not Local detection or confirmation.
- Amended by [0249](0249-large-hermes-history.md) (proposed) for large
  Hermes databases after confirmation.
- Amended by [0281](0281-import-from-openmausbot.md) (proposed): also
  checks two OpenMausBot data folders, and the engine's page can request
  the names of the bots in them without confirmation.
- Owner direction: show detected bots instead of requiring a folder on desktop.
- Amends [0213](0213-discover-bot-folders.md) for Local on desktop and
  [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6 for native access.

## Context

Someone moving a bot may recognize its name but not know where it stores
its files. Standard installations often use hidden folders.

## Decision

Selecting **Local** in the macOS, Windows or Linux app checks only `.hermes`,
`.openclaw`, `OpenManus` and `.openmanus` in the user's home folder.
Show detected bots. Offer manual selection if detection fails, is unavailable
or finds nothing, or the user asks for another location. Browsers, mobile
apps and older desktop apps without detection keep the picker. Local detection
doesn't require a node. Named nodes keep their existing search and access rules.

The engine's page can request installation identifiers without confirmation,
not paths or file contents. Require confirmation in the desktop app for each
load of one bot. History starts off. Neither operation accepts a path.

## Alternatives considered

Searching the entire device could reveal unrelated projects. Using a named
node would require Files access and still exclude protected hidden folders.

## Consequences

Custom installations may need manual selection. After approval the page
receives matching files before the user chooses what to import, potentially
including a whole chat database. See [Bot import](../security.md#bot-import).

## Open questions

None yet.
