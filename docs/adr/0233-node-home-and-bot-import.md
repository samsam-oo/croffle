# 0233 — Use the node user's home folder and find installed bots

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending)
- Owner direction: remove the standalone working folder setting and use
  the user's home. Named nodes should find installed bots such as Hermes.
- Supersedes the configurable root in [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
  item 6 and [0022](0022-node-onboarding.md) item 4, and the standalone
  exception in [0146](0146-desktop-node-uses-the-home-folder-and-the-web-ui.md).
  This also changes the start line in [0069](0069-cua-driver-bundled-with-the-macos-node.md)
  item 6 and the starting directory in [0102](0102-stdio-commands-entered-in-the-app.md)
  item 6.
- Amends [0206](0206-import-chat-history-and-read-from-a-node.md) item 2
  and [0213](0213-discover-bot-folders.md) for named nodes only. The
  [Local desktop flow](0215-detect-local-bots-on-desktop.md) is separate.
- Amended by [0249](0249-large-hermes-history.md) (proposed): item 3
  also supports a snapshot request for large Hermes databases.
- Amended by [0281](0281-import-from-openmausbot.md) (proposed): items 2
  and 3 also cover selected files of single OpenMausBot bots.

## Context

A node pointed at an empty working folder can't discover a bot installed
in the user's home. The desktop node already works there but ordinary
file operations exclude hidden folders, including standard bot locations.

## Decision

1. `croffle node run` uses the home folder of the OS user running the
   node, with the same file protections as the desktop node. Refuse an
   unusable home rather than substituting the launch directory. Keep the
   pairing file protected, including a custom state path. Shell and stdio
   MCP commands start in the home folder but are not confined to it.
2. With effective Files access, search for ordinary exports as before,
   including `OpenManus`. Also check exactly `.hermes`, `.openclaw` and
   `.openmanus` directly under the home folder. Return matching relative
   folders, not file contents. Keep [selection by name](0219-import-detected-node-bots.md),
   explicit loading and history off by default.
3. Allow [recognized import files](../documents.md#files-to-choose) in
   those three hidden installations only through bot import. The engine
   and node both check the exact folder, relative path and history choice.
   Use a [separate read operation](../security.md#bot-import) for those
   files. No general hidden reads, writes or directory browsing. Keep the
   HTTP requests, scope checks, link restrictions and transfer limits.

## Alternatives considered

- Copy every installation to a visible export: still useful for a curated
  selection, but unnecessary for standard installations.
- Relax ordinary Files checks: exposes unrelated secrets and allows writes.

## Consequences

[Review access before upgrading](../../README.md#self-hosted-nodes).
The same Files grant can now expose personal documents outside a former
working folder. A paired device can also request matching installation
files without confirmation on the node. Raw files pass through the engine
before review, potentially a whole database with history on. Update the
engine and restart the updated node; no new pairing is needed.

## Open questions

None yet.
