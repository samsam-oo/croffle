# 0219 — Import only detected bots from a node

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: never ask for a node folder path.
- Amends [0206](0206-import-chat-history-and-read-from-a-node.md) item 2
  and [0213](0213-discover-bot-folders.md) for node selection only.

## Context

Someone moving a bot may know its name and computer but not its path
relative to the node's shared folder.

## Decision

Search the chosen node. Select a single match automatically, including
at the shared root. For multiple matches, offer **Detected bot** by name.
Use the selected result's exact validated path, never typed text. Without
a match, show the search status and **Search again** instead of load or
history controls. Only **Load from node** transfers files. History starts off.

## Alternatives considered

An optional path field still asks users to understand the node's layout.

## Consequences

Older nodes may need an update. An export outside the search may need to
be copied into reach. See the [import guide](../documents.md#import-a-bot).
No routes, wire formats or [access rules](../security.md#bot-import) change.

## Open questions

None yet.
