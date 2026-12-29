# 0262 — One desktop identity for the browser

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Owner direction: support Windows or Mac desktop sites
  ([0236](0236-dokploy-browser-sandbox.md)) and, on 2026-12-28 in chat,
  improve the bots' browsing. That accepts neither this record nor its
  details.
- Amends only item 3 of [0236](0236-dokploy-browser-sandbox.md) (proposed):
  what `CROFFLE_BROWSER_PLATFORM` changes, and its value outside Dokploy.
- Superseded in part by [0269](0269-one-call-sign-in-and-no-automation-flag.md) (proposed):
  only that `navigator.webdriver` stays `true` in item 4.
- Superseded in part by [0299](0299-the-default-browser-says-linux-everywhere.md) (proposed):
  only that Dokploy defaults to `windows` in item 2.
- Amended in part by [0305](0305-real-time-live-browser-view.md) (proposed),
  item 3: while somebody watches, one more connection captures the page.

## Context

`CROFFLE_BROWSER_PLATFORM` changed only the user agent. With `windows` or
`macos`, a site then read that name beside a `navigator.platform` and
client hints that said Linux, and hints for the processor and versions that
were empty. With `linux` the user agent said `HeadlessChrome`. Sites that
compare these values can serve the wrong page or none.

## Decision

1. For the image of the default browser, `CROFFLE_BROWSER_PLATFORM` names
   one desktop, `linux`, `windows` or `macos`, and each value the image can
   set agrees with it: the user agent, `navigator.platform` and the client
   hints, in the page and in request headers. Brands and version are those of
   the installed Chromium. The Windows and macOS versions in the hints are
   fixed. None says "Headless".
2. The image, ordinary Compose and `pnpm dev` default to `linux`. Dokploy
   keeps `windows`. With any other value Chromium doesn't start. A node with
   its own Chrome keeps what that Chrome says as long as the variable isn't
   set there.
3. A start option sets the user agent, so the first request has it too. For
   the rest, the browser service keeps one more debugging connection to each
   bot's own Chromium, on loopback only. New pages, frames and workers wait
   for their values and are released right after. The connection asks for
   nothing about the bot's pages and logs nothing. If it can't be made
   within about 3 s, the action goes on without it, and the next attempt
   comes a minute later at the earliest.
4. **Not hidden, on purpose:** `navigator.webdriver` stays `true`. Rendering,
   graphics, fonts, media, time zone and IP address stay those of the
   container and its network. The setting is for compatibility with desktop
   sites, not for passing bot checks. On a CAPTCHA or a block page the bot is
   told to stop and ask the user to take control.

## Alternatives considered

- Only the user agent, as in 0236: it contradicts the other values.
- Intercepting requests to correct the last header (see Consequences): it
  worked in a probe, but would pass those requests, with any form data in
  them, through the browser service.
- Hiding automation or imitating the graphics and fonts of another computer:
  it would deceive sites that decide to refuse bots.
- A real Windows or macOS browser: a node can offer one on a Mac, not
  the container. Not evaluated further.

## Consequences

- Sites that choose a page by these values get a consistent answer. **They
  can still tell** that this is an automated Chromium on Linux, and may
  refuse it.
- With `windows` and `macos`, Chromium keeps saying Linux in two places:
  `navigator.platform` inside workers, and the `Sec-CH-UA-Platform` header
  of the first request of a tab opened by a link without an opener, the
  default for links that open a new tab. After a secure fill or POST,
  `navigator.platform` can also say Linux until the next action.
- The fixed system versions age and need an update now and then.
- The browser image pinned in the
  [Dokploy template](../../deploy/dokploy/compose.yaml) includes this change
  since `preview-edc130781f`; an earlier image sets only the user agent. The
  engine isn't involved.
- The values were read in a real Chromium in the built image, for all three
  presets, in pages, a cross-site frame, workers and the headers an echo
  service received. Not tried: `linux/arm64`, and the Dokploy start of the
  new image.

## Open questions

- Whether the first request of such a new tab is worth intercepting.
