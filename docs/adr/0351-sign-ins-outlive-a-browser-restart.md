# 0351 — Sign-ins outlive a browser restart

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-30 (summarized from Korean): opening a new
  tab from a website in the browser loses the sign-in.
- Drafted, not approved individually: everything below, including that this is
  what the owner saw.
- Amends in part [0079](0079-browser-for-bots-on-a-node.md) (proposed), item 2:
  the profile that stays now includes session cookies.

## Context

Tried in the browser image, as built before this change, with its real
Chromium and agent-browser 0.45.0, against a local HTTPS site with seven
cookies: session cookies (`HttpOnly`, `Lax`, `Strict`, `None`, `__Host-`,
partitioned) and one with a lifetime.

**While Chromium runs, a new tab keeps the sign-in.** All tabs are in one
browser context, and all seven cookies and `localStorage` arrived in each:

| New tab from | Cookies, `localStorage` | `sessionStorage` | `opener` |
|---|---|---|---|
| Link, `target="_blank"`, also `noreferrer` | yes | no | no |
| Link with `rel="opener"` | yes | yes | yes |
| `window.open`, also a small window or a blank page first | yes | yes | yes |
| `window.open` with `noopener` | yes | no | no |
| Form with `target="_blank"` (the POST body arrives) | yes | no | no |
| Middle click, Ctrl+click, Shift+click | yes | no | no |
| `new_tab` | yes | no | no |

It is the same with the live view open. The gaps in `sessionStorage` are the
rule of the web for a tab without an opener, in a desktop browser too.

**After Chromium was closed, all session cookies were gone**, while the cookie
with a lifetime was still there. agent-browser closes Chromium after 10
minutes without a command. The next page, often one opened from the app's empty
"New tab", then found the user signed out of every site that signs in with a
session cookie. Chromium writes these cookies to the profile, but deletes them
at the next start unless it also restores the last session.

## Decision

1. **Session cookies stay.** Every bot's Chrome, in the default browser and on a
   node, starts with Chromium's own `--restore-last-session`.
2. **The old tabs don't come back.** Before Chrome starts, its record of the
   last tabs (`Default/Sessions` in the profile) is removed. A running Chrome,
   known by the lock in its profile, keeps it.
3. **Nothing else changes.** One profile per bot, the Vault's lock, approvals,
   control and the 10 minutes are as before.

## Alternatives considered

- **Restoring the tabs too.** Not chosen: old pages would load by themselves,
  with their requests, and tabs that a bot never closes would add up.
- **Never closing Chrome, or later.** Not chosen: it needs memory for every bot,
  and a restart of the service or node would still sign out.
- **The policy `RestoreOnStartup`.** Not chosen: only the image has policies, a
  node's own Chrome doesn't.
- **Copying `sessionStorage` into tabs without an opener.** Not chosen: sites
  rely on it being apart.

## Consequences

- A sign-in lasts until the site ends it, the user signs out, or the profile is
  deleted. **Closing the browser no longer signs out**, also not of a site that
  promises so. The profile held these cookies before; now they also stay valid
  after a start.
- A sign-in kept only in `sessionStorage` still ends with its tab.
- Chromium writes cookies to disk about every 30 seconds. If it is killed, the
  newest ones can be missing, with a lifetime or not.
- The default browser needs a new browser image, a node a new `croffle-node`.
  Engine and app don't change. Sign-ins already lost need one more sign-in.
- **Found, not changed:** in a tab opened by a link without an opener, the first
  request has empty detailed client hints (processor, full version) for sites
  that ask for them, with `linux` too. It is the gap that
  [0262](0262-one-desktop-identity-for-the-browser.md) (proposed) describes for
  the platform of `windows` and `macos`, and closing it is its open question:
  it means intercepting that request with the form data in it. No cookie is
  missing there, and no site was seen to sign out because of it.
- Not tried: the owner's site, which the report doesn't name, a node's browser
  on macOS, and `linux/arm64`.

## Open questions

- Whether this is what the owner saw. If a site still signs out in a new tab
  while the other tab stays signed in, its address is needed.
- Whether some sites or bots should sign out when the browser closes.
