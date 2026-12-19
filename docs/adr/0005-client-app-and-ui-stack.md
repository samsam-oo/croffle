# 0005 — Client app and UI stack

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner

## Context

Users interact with croffle through an app: chatting with the engine and
watching each bot's browser or screen live (see
[0001](0001-product-scope-and-architecture.md) and
[0008](0008-screen-control-and-viewing.md)). The app should run on desktop and
mobile and also be reachable from a plain browser served by the engine.

The UI should feel native and light, with a Liquid Glass visual style, while
staying web-optimized. The owner chose a single codebase over separate native
codebases per platform.

Nothing described here is implemented yet.

## Decision

- The app is a **Tauri v2 shell** around the **engine-served web UI**, as a
  **single codebase**.
- The UI is built with **React** and **Vite**.
- Liquid Glass is first implemented as a **CSS approximation**, not with native
  platform materials.
- The primary goal is a **very light, web-optimized** client.

This decision is accepted with an open spike (see Open questions) that has not
started. The spike may lead to a superseding ADR.

## Alternatives considered

- Fully native apps per platform: not evaluated in depth; implicitly rejected
  in favor of a single web codebase.
- Other web frameworks or build tools: not evaluated in depth.
- Native Liquid Glass materials from the start: deferred; the CSS
  approximation comes first.

## Consequences

- The same UI works inside the Tauri shell and in a browser pointed at the
  engine.
- The engine must serve the built web assets.
- The look on iOS depends on how well CSS can approximate the glass effect, and
  on WebView performance with blur effects and a live screen viewer.
- Likely implication (not decided): the "very light" goal favors a small
  bundle and few dependencies. No concrete size budget is set.

## Open questions

- **Spike (not started):** validate chat, the noVNC viewer, and the CSS glass
  effect on a real iOS device inside the Tauri shell. Tracked in
  [CONTEXT.md](../../CONTEXT.md).
