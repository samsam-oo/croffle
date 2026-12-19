# 0008 — Screen control and viewing

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner

## Context

Seeing each bot's browser or screen inside the app is croffle's core feature ([0001](0001-product-scope-and-architecture.md)). Two separate capabilities are needed: controlling a node's screen (Computer Use actions such as clicks and keystrokes) and showing that screen live to the user. Nodes may run on Linux (including the OLLO Linux VM image), macOS or Windows, and screen tooling differs greatly between them.

## Decision

- Screen control uses cua-driver. The node exposes these actions through its Computer Use MCP server.
- cua-driver is used for actions only, not as a live video stream.
- Live viewing in the OLLO Linux VM image uses VNC, shown in the app through a noVNC client.
- macOS and Windows nodes start in command/file-only mode when no screen capability is available. Screen features are added there once a working control and viewing path exists.

## Alternatives considered

- Implementing native screen capture and input ourselves on every platform: rejected as too large in scope for the project at this stage.
- Using cua-driver output as the viewing stream: rejected; it is designed for actions, not continuous video.

## Consequences

- The OLLO Linux VM image is the first environment where both control and viewing are expected to work.
- cua-driver's Linux support is in BETA, so breakage and API changes are likely and must be absorbed in the node.
- Control and viewing are separate paths (cua-driver and VNC); they must agree on the same display.
- The VNC stream must sit behind the engine's authentication ([0007](0007-pairing-and-authentication.md)); it must not be exposed on its own port.
- The node's `screen` scope ([0007](0007-pairing-and-authentication.md)) gates both control and viewing.

## Open questions

- Whether cua-driver supports Windows, and whether its license permits our use there; both are unverified.
- Viewing approach for macOS and Windows nodes.
- Track cua-driver's Linux BETA status before relying on it for a release.
