# 0124 — Open the saved server directly

- Status: proposed
- Date: 2026-12-23
- Deciders: project owner
- Superseded in part by [0207](0207-mobile-activity-dots.md) (proposed):
  the mobile strip in item 3 only.
- For server choice and pairing on Windows see the proposed
  [0179](0179-windows-app.md).
- The user asked to open the app without a loading screen on every launch.
  The approach below is a proposal.
- Amends [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md) items
  2 and 4 only for launches with a saved server and no run-time override.

## Context

Even for a server that opened before, the iPhone and Mac app first loads
its setup page, checks `/healthz`, and requests `/` before the webview
requests `/` again. The web page then shows a centered loading screen.

## Decision

1. On iOS and macOS, if the saved address passes the existing origin rules
   and there is no run-time override, open that exact origin as the first
   page. Skip the setup page and both preliminary requests. Keep both checks
   for first setup, a change, an explicit retry, and a Mac run-time
   `CROFFLE_ENGINE_ORIGIN`, which still applies to that launch only.
2. If the page does not call `server_ready` within 12 seconds, return to
   setup with the saved address intact. Keep the same rules for saving an
   address, trusting one origin at a time, and keeping a key per origin.
3. In browsers and native apps, show a thin progress strip at the top while
   the web app starts, like the [connection strip](0028-quiet-connection-and-status.md),
   instead of the centered loading screen. Still offer a reload on a slow
   or failed start.

## Alternatives considered

Hiding the loading screen alone would leave both requests ahead of the
page the user wants to open.

## Consequences

A saved launch no longer waits for two extra requests, but still needs the
server to deliver the page. An unrelated service that takes over the same
scheme, host, and port can now show a page even if it would fail the checks.
That page can use the native commands for that origin, including reading its
device key. Neither the checks nor `server_ready` prove the engine's identity.
See [App and device keys](../security.md#m4-app-and-device-keys).

## Open questions

Whether this proposal is accepted
([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
