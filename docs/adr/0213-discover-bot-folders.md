# 0213 — Discover bot folders on this device or a node

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Amended by [0233](0233-node-home-and-bot-import.md) (proposed):
  named nodes also check three specific hidden home folders.
- Owner direction: offer Local and connected nodes by name in one
  Source list and find bots automatically after selection.
- Extends [0206](0206-import-chat-history-and-read-from-a-node.md) items 1 and 2.

## Context

Someone moving a bot may know which computer it lives on but not the
layout of its export. Looking for it can expose other people's folder
names or transfer private conversations before the user chooses a bot.

## Decision

- **Local** opens the browser's folder picker. Look for bot files only
  in the selection. Keep individual file selection as a fallback.
- List online nodes with Files access alongside **Local** in **Source**.
  Search only the node the user chooses. Look for recognizable layouts
  at its shared root and up to two levels below it, subject to the same
  file protections as preview. Return at most 128 matching relative
  folders and whether the search was cut short, not a directory listing.
- Let the user choose among matches or enter a node folder by hand.
  Even a single match doesn't start a node download. Keep **Load from
  node**, optional history, review and creation separate.

## Alternatives considered

Listing the shared tree would disclose unrelated names. Downloading files
from each candidate to check their contents would expose raw data through
the engine even for bots the user never selects.

## Consequences

A folder name alone can reveal a project. A matching layout doesn't prove
which agent wrote it or that the files can be imported. Limits, protected
folders and older nodes can prevent discovery. See the
[import guide](../documents.md#import-a-bot) and
[security boundaries](../security.md#bot-import).

## Open questions

None yet.
