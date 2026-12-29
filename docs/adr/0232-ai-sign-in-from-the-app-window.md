# 0232 — AI sign-in from the app window

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner
- Amends [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6.
- Amended in part by: [0293](0293-links-that-open-from-the-app.md)
  (proposed): ordinary links open from the app too. The command here and its
  checks are unchanged.

## Context

The Mac app refuses new windows, so the browser's new-tab link in the
ChatGPT and Claude dialog opens nothing. All native shells share this
restriction.

## Decision

Only a click on “Open sign-in page” in a native app calls
`open_ai_sign_in` with `{"url"}`. As in [0095](0095-composio-pages-from-the-app-window.md),
only the `main` webview in the `main` window at the configured engine
origin may call it. The shell independently checks the exact HTTPS host,
path and query against the [Codex device and Claude authorization link
rules](../security.md#m6-ai-clis-and-accounts) before handing the URL to
the system browser. No code is passed separately. The command logs no
link, code or system error and reports failures only as fixed codes.

The original dialog keeps checking progress. Enter its ChatGPT code on
the page or paste Claude's code back into the dialog. Ordinary browser
links still open a new tab.

## Alternatives considered

Allowing popups, external navigation or a general opener would let
changed engine script send users to arbitrary destinations.

## Consequences

One-click opening needs a rebuilt app. On older versions or if nothing
opens, copy “Sign-in link” into a browser without closing the dialog.
The shell cannot prove a click occurred: changed script could open an
allowed URL unasked. Browser history and local process listings may
expose the URL. No real account sign-in was verified.

## Open questions

Owner acceptance and a run in an installed app remain open
([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
