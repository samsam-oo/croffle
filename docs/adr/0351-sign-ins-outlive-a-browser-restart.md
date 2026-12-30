# 0351 — Sign-ins outlive a browser restart

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending review)
- **Not what the owner reported.** On 2026-12-30 (summarized from Korean) the
  owner reported that a sign-in is lost when a page in tab 1 opens tab 2, later
  that it happens in one site's console, and that a restart of the browser is
  not the cause. This record fixes a separate defect found while looking for
  that one; see "The reported sign-out".
- Drafted, not approved individually: everything below.
- Amends in part [0079](0079-browser-for-bots-on-a-node.md) (proposed), item 2:
  the profile that stays now includes session cookies.

## Context

Tried in the browser image, as built before this change, with its real
Chromium and agent-browser 0.45.0, against a local HTTPS site with seven
cookies: session cookies (`HttpOnly`, `Lax`, `Strict`, `None`, `__Host-`,
partitioned) and one with a lifetime.

**While Chromium runs, a new tab has the same cookies.** All tabs are in one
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
minutes without a command. The next page then found the user signed out of every
site that signs in with a session cookie. Chromium writes these cookies to the
profile, but deletes them at the next start unless it also restores the last
session.

## Decision

1. **Session cookies stay.** Every bot's Chrome, in the default browser and on a
   node, starts with Chromium's own `--restore-last-session`.
2. **The old tabs don't come back.** Before Chrome starts, its record of the
   last tabs (`Default/Sessions` in the profile) is removed, also after a kill or
   crash. A running Chrome, known by the process that the lock in its profile
   names, keeps it.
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
- On macOS a killed Chrome's lock stays until the next start. If another
  process has got its number by then, the old tabs load again once.
- Not tried: a node's browser on macOS, and `linux/arm64`.

## The reported sign-out

**It comes from the network address, not from the new tab.** Seen on 2026-12-30
in a signed-in bot browser: the console asks an API of the site for a token,
that request fails, and the console then goes to its sign-in page. Without a
sign-in, every request to that API from the network address of the browser's
server was answered `520`, while another network got ordinary answers. Whether
the site blocks the address on purpose, and how the failure leads to the
sign-out, is not known. Nothing in croffle was changed for it: a browser on a node
in another network, or the site allowing the address, would be the ways around.

What was compared before that, on 2026-12-30, with an ordinary Chromium of the same version in
a window, without agent-browser, at local sites:

- **A sign-in bound to the client hints ends in the first request of a tab
  without an opener**, only in our image. With `linux` it takes a site that asks
  for detailed hints (`Accept-CH`), which are then empty. With `windows` and
  `macos` any HTTPS site gets `Sec-CH-UA-Platform: "Linux"`. A node's own Chrome
  without `CROFFLE_BROWSER_PLATFORM` is not affected. This is the gap that
  [0262](0262-one-desktop-identity-for-the-browser.md) (proposed) leaves open.
- That gap doesn't explain the report: none of the site's public pages asked for
  such hints with `linux`. Its way of keeping the session and opening tabs, read
  from its public scripts and copied to a local site, behaved the same in both
  browsers.
- A site that keeps its token only in `sessionStorage`, and signs out where it is
  missing, ends the session in both browsers.

Ways to close that gap of the first request, still open, tried and not adopted:

- An override on the waiting tab, for its session, its tab or the whole browser
  comes too late or doesn't exist.
- `Network.setExtraHTTPHeaders`, set while the tab waits and removed right after,
  corrects the platform of that one request. It needs the network events at that
  moment, and a form's content then reaches this service, which 0262 rules out.
  It can't know whether a site asked for the detailed hints.
- Without our `--user-agent`, Chromium fills in every hint, but requests for
  service worker scripts say "HeadlessChrome".
- **For `linux`, starting Chromium without headless mode**
  (`--ozone-platform=headless`) and without our `--user-agent` gave the first
  request the right values. `window.print()` then blocks the page for good, unless
  the image's policy sets `PrintingEnabled` to `false`. With that, one run each
  showed no difference from today in printing, permission requests, file
  choosers, full screen, zoom, dialogs, HTTP sign-in, downloads, tabs, the live
  view and screenshots. Not tried that way: human checks such as Cloudflare's,
  all kinds of tabs through the service, and `linux/arm64`. It is the likeliest
  fix, but changes how every bot's default browser starts.

## Open questions

- Whether the default browser should start without headless mode for `linux`.
- Whether a form's content may pass through the service for `windows` and
  `macos`, or whether those two should go
  ([0299](0299-the-default-browser-says-linux-everywhere.md), proposed).
- Whether some sites or bots should sign out when the browser closes.
