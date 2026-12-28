# 0189 — One CLI for node and channel

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Superseded in part by
  [0264](0264-direct-node-commands-and-background-service.md) (proposed):
  only the `croffle node` command names in items 1 and 4 and in the
  consequences. They are now `croffle pair`, `croffle run` and
  `croffle managed`.
- Owner direction: combine only node and channel commands under `croffle`.
  Keep `croffle-engine` and its operator commands separate.
- Supersedes only the command and executable names in
  [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) items 4 and 9,
  [0022](0022-node-onboarding.md), [0023](0023-agent-channel-tools.md) items 3
  and 6, [0069](0069-cua-driver-bundled-with-the-macos-node.md),
  [0080](0080-ready-to-run-mac-bundle-with-cua-driver.md) and
  [0138](0138-desktop-menu-and-linked-node.md).

## Context

The standalone node used to install as `croffle-node`. The engine already
provided `croffle channel` to AI turns. Giving the engine the full CLI
would also put node commands on the agent's path. Linking the engine's
code into the node would cross the [licensing boundary](0010-licensing-and-contributions.md).

## Decision

The following implementation details are proposed:

1. The Apache-2.0 Cargo package `croffle-node` builds `croffle` by default.
   Use `croffle node pair`, `croffle node run` (on macOS optionally with
   `--computer-use`) and `croffle channel say`, `react` or `recent`. There
   is no old command alias and no engine subcommand. The optional
   `croffle-browser` service stays separate.
2. The standalone CLI and the engine's channel-only binary share an
   independently written Apache-2.0 client, `croffle-channel` in
   `node/channel/`. The node links no engine or other root-licensed code.
   The engine package builds its helper as `croffle-channel`, not
   `croffle`, so both packages can build in the same workspace.
3. Only that restricted helper is exposed as `croffle` on the turn's
   private `PATH` and in the engine image. Both clients need the same
   [per-attempt socket and credential](../ai-engines.md#channel-tools).
   Installing the CLI grants no channel access. Room binding, approvals
   and the engine's `croffle` tool are unchanged.
4. The [standalone Mac bundle](../../README.md#self-hosted-nodes) keeps its
   archive and folder names but contains `./croffle`. The desktop app
   stages its own copy as `croffle-node` to avoid a name conflict with
   the app, passing `node managed` over the command line. This mode stays
   out of help; secrets still travel over private pipes.

## Alternatives considered

- Installing two public names for the same CLI would leave two ways to
  start the node and keep old scripts dependent on the former name.
- Using the full CLI as the turn helper would expose node commands where
  only channel commands belong.

## Consequences

Update scripts and service commands to use `croffle node`. Paired nodes
keep their state paths, keys, grants and wire protocol; do not pair again
just for this change. When deploying the engine outside Docker, build and
keep its channel-only helper beside it. `croffle-engine pair node` still
issues the link; `croffle node pair` still reads it from stdin.

## Open questions

None yet.
