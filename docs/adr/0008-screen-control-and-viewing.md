# 0008 — Screen control and viewing

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner
- Superseded in part by: [0051](0051-built-in-screen-on-macos-nodes.md)
  (proposed; direction owner-approved 2026-12-20), for macOS nodes only:
  the node captures the screen with ScreenCaptureKit and posts the user's
  takeover input with `CGEvent` itself, without a VNC server, which
  answers the open question on macOS viewing and lifts the rejected
  alternative of native capture and input there. Cua Driver for the
  agent's actions, VNC for the OLLO Linux VM image, and the rest of this
  ADR stand.
- Superseded in part by [0212](0212-windows-desktop-and-screen.md)
  (proposed) for viewing and takeover on Windows, not AI control.

## Context

Seeing each bot's browser or screen inside the app is croffle's core feature ([0001](0001-product-scope-and-architecture.md)). Two separate capabilities are needed: controlling a node's screen (Computer Use actions such as clicks and keystrokes) and showing that screen live to the user. Nodes may run on Linux (including the OLLO Linux VM image), macOS or Windows, and screen tooling differs greatly between them.

## Decision

- Screen control uses cua-driver. The node exposes these actions through its Computer Use MCP server.
- cua-driver is used for actions only, not as a live video stream.
- Live viewing in the OLLO Linux VM image uses VNC, shown in the app through a noVNC client.
- macOS and Windows nodes start in command/file-only mode when no screen capability is available.

## Alternatives considered

- Implementing native screen capture and input ourselves on every platform: rejected as too large in scope for the project at this stage.
- Using cua-driver output as the viewing stream: rejected; it is designed for actions, not continuous video.

## Consequences

- The OLLO Linux VM image is currently the only environment with a decided viewing path. Whether it ships first is part of the open first-release scope question ([0001](0001-product-scope-and-architecture.md)).
- cua-driver's Linux support is in BETA, so breakage and API changes are likely. Likely implication (not decided): the node isolates the rest of croffle from those changes.
- Control and viewing are separate paths (cua-driver and VNC) that both act on the node's display.
- How the VNC stream reaches the app is not decided; see Open questions.

## Open questions

- Whether cua-driver supports Windows, and whether its license permits our use there; both are unverified.
- Viewing approach for macOS and Windows nodes.
- Track cua-driver's Linux BETA status before relying on it for a release.
- How the VNC stream reaches the app. A candidate consistent with the single exposed engine port ([0001](0001-product-scope-and-architecture.md)) is relaying it through the engine behind device authentication ([0007](0007-pairing-and-authentication.md)) rather than exposing VNC on its own port.
- Which scope gates viewing: whether the node's `screen` scope ([0007](0007-pairing-and-authentication.md)) covers both control and viewing, or viewing is permitted separately.
- If and when screen features are added to macOS and Windows nodes.
