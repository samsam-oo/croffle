# 0299 — The default browser says Linux everywhere

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (pending review)
- The owner reported on 2026-12-29 (summarized from Korean) that
  Cloudflare's check in a bot's browser kept saying there is a problem even
  when they took control and did it themselves. The details below were drafted
  by an agent and are not approved individually.
- Supersedes in part [0262](0262-one-desktop-identity-for-the-browser.md)
  (proposed), item 2: only that Dokploy keeps `windows`.
- Amends in part [0236](0236-dokploy-browser-sandbox.md) (proposed), item 3:
  only the Dokploy default.
- Keeps [0269](0269-one-call-sign-in-and-no-automation-flag.md) (proposed)
  item 1: nothing beyond `navigator.webdriver` is disguised, and a bot still
  hands every check to the user.

## Context

The Dokploy template made the browser say it runs on Windows. It is Chromium
on Linux, and some places can't be changed. Read in the built image
(`linux/amd64`, Debian's Chromium 156), in a page, a frame of another site,
dedicated, shared and service workers, and request headers:

| Value | `windows` | `linux` |
|---|---|---|
| User agent, client hints, headers | Windows, everywhere | Linux, everywhere |
| `navigator.platform`, page and frame | `Win32` | `Linux x86_64` |
| `navigator.platform`, every worker | **`Linux x86_64`** | `Linux x86_64` |
| WebGL renderer | **SwiftShader on Vulkan** | SwiftShader on Vulkan |
| Windows fonts such as Segoe UI | **none** | none |
| Screen and window | **800×600 and 1280×720** | **800×600 and 1280×720** |
| Font of `system-ui` | **monospace** | **monospace** |

Bold values contradict something else. The last two rows were our faults with
any setting: headless Chromium assumes a small screen, and without DejaVu
fontconfig answers `system-ui` with Liberation Mono. That is the typeface of
Cloudflare's dialog in the report.

Cloudflare's own [Turnstile Troubleshooter](https://debug.challenges.cloudflare.com/)
runs a real check. It was opened from one machine with a new profile each
time, and its checkbox was clicked once by hand-chosen coordinates, in our
setup with the viewer's `pointer` action:

| Browser | Passed |
|---|---|
| Our image before this change, `linux` | 3 of 3 |
| Our image before this change, `windows` | 0 of 3 |
| The same with only the fonts fixed, `windows` | 0 of 1 |
| Debian's Chromium in a window, no debugger | 2 of 2 |
| The same, only its user agent changed to Windows | 0 of 1 |
| Our image after this change, `linux` | 3 of 3 |
| Our image after this change, `windows` | 0 of 1 |
| Our image after this change, `macos` | 0 of 1 |

So the false desktop alone was enough to fail, even with no debugger
attached. The samples are small, and the machine's address is not that of
the reported server.

Cloudflare says its challenges don't support
[changed user agents](https://developers.cloudflare.com/cloudflare-challenges/concepts/how-challenges-work/#limitations)
or [automated browsers](https://developers.cloudflare.com/cloudflare-challenges/reference/supported-browsers/),
and names the network among the
[causes of repeated challenges](https://developers.cloudflare.com/cloudflare-challenges/troubleshooting/challenge-solve-issues/).

## Decision

1. **Linux by default, also on Dokploy.** `CROFFLE_BROWSER_PLATFORM` is
   `linux` wherever it isn't set. `windows` and `macos` stay for sites that
   turn Linux away, with the warning that human checks can fail then.
2. **Fonts.** The image includes `fonts-dejavu-core`, Debian's usual default.
3. **Screen.** Chrome starts with `--screen-info={1920x1080}`, so its window
   fits on its screen. Headless Chromium has no real one either way.
4. **When a check still fails.** The fixed notice for a human check and the
   built-in browser skill tell the bot not to ask again, but to say that the
   site refuses this browser and to offer a connected app or API, or the
   user's own browser on a node's desktop.
5. **What stays out.** No solving of checks, solver services, stealth
   patches, invented graphics or fonts, or other network addresses.

## Alternatives considered

- **Making Windows consistent.** Chromium has no override for
  `navigator.platform` in workers. Graphics and fonts would have to be
  invented, which 0262 and 0269 rule out.
- **Removing `windows` and `macos`.** The owner asked for them for desktop
  sites. Left open below.
- **Chromium in a window on a virtual display.** With `linux` it passed no
  more often than headless here, and needs more memory and packages.
- **An alias from `system-ui` to Liberation Sans.** Also works, but would be
  a font configuration of our own to maintain.

## Consequences

- **The setting works at once** with the image the Dokploy template already
  pins: set `CROFFLE_BROWSER_PLATFORM=linux`, or paste the new Raw file
  without that variable, and redeploy. A value that is set explicitly wins
  over the new default.
- **Fonts and screen need a new browser image**, and the bot's new wording a
  new engine image. Neither depends on the other. The template's pinned image
  predates them.
- Sites that served Windows pages now see Linux. Some offer Linux downloads
  or none.
- Passing this check promises nothing for another site: each sets its own
  rules, and a server's address can be enough for a refusal. Then only
  another way in helps: an integration or API, a computer's own browser, or a
  browser on a node in another network.
- Zoomed out to 50 % ([0296](0296-zoom-in-the-live-browser-view.md)) the
  window is still larger than the screen.
- Chromium still reports no mouse to style sheets (`hover: none`) and presses
  without pressure. Neither kept `linux` from passing, so both stay as they
  are.
- Not tried: the reported server and site, a full challenge page, a profile
  that was refused before, the image under Dokploy, `linux/arm64`, and a
  browser on a node.

## Open questions

- Whether `windows` and `macos` should go, since they can break checks.
