# 0284 — Secure fill in sign-in frames

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29 (summarized from Korean): the
  sign-in at Apple ends with `no_fields` before any account is chosen, because
  the email and password fields are in a separate frame. Fix this too.

  Everything else below is drafted, not decided.
- Amends in part (all proposed):
  - [0258](0258-direct-secure-fill.md) item 1: only fields of the top document
    could be filled;
  - [0269](0269-one-call-sign-in-and-no-automation-flag.md) items 2, 3 and 6,
    the card's title in item 4, and `moved` and `no_fields` in item 7: the
    same for `login`.

## Context

Some sites show their sign-in in a frame from another address.
`www.icloud.com` and `account.apple.com` both embed `idmsa.apple.com`. The
browser service looked for fields only in the top document, so `login`
answered `no_fields` and a snapshot listed nothing to fill.

A frame has an origin of its own. Page scripts of another origin can't read
what is typed into it, and a login belongs to the frame's site, not to the
page around it.

## Decision

1. **When frames count.** Only if the top document offers no field with a
   role (`username`, `password` or `otp`), the browser service looks into the
   page's visible HTTPS frames: at most 8, nested up to 3 deep.
2. **Exactly one.** It takes a frame only if that is the only one that offers
   a field with a role. With two or more nothing in a frame is offered.
3. **The frame's origin decides.** Search, matching, trust, grants, the card
   and Vault activity go by the frame's exact HTTPS origin. The page around it
   has no say and gets no value from croffle. Where the two hosts differ, the
   card is titled `Sign in to idmsa.apple.com on www.icloud.com`.
4. **Binding.** A request is bound to the tab, the top document and this very
   frame with its document, address and origin. All are checked again before a
   value is released. After any change nothing is filled.
5. **Submitting.** Until the service answers, the native form may send only a
   POST over HTTPS to the frame's own origin and only inside that frame. A
   form that targets the whole page or another tab is blocked. Scripts of the
   frame aren't limited, as after any fill.
6. **`login`.** `moved` means that the page itself went to another origin, or
   that the next fields are in a frame of another origin. A frame that is gone
   while the page stays isn't `moved`: after a username step the engine still
   waits for the next fields, otherwise the answer is `advanced`.
7. **`request`.** Where the origins differ, the snapshot says
   `Secure fill origin: https://idmsa.apple.com` before the targets. The bot
   uses that origin in `search` and `request`.
8. **Unchanged.** The separate POST (`Secure form targets`) still refuses
   pages with frames and is never offered for a frame. Consent, the profile
   protection, the Vault lock and the
   [masking of filled passwords](0272-masked-secrets-and-one-time-codes-in-chat.md)
   apply as before.

## Alternatives considered

- **Open the frame's address in a tab of its own.** Such pages often work only
  inside the page that embeds them.
- **Match logins by the page around the frame.** Any page could then embed a
  frame of its own choice and get a login meant for another site.
- **Let the bot pick one of several frames.** The bot can be misled by the
  page. The user can take control instead.

## Consequences

- `login` can sign in where the fields are in one frame, also with the user
  name and the password in separate steps.
- **A login saved for another host than the frame's isn't used by itself.** One
  saved for `apple.com` doesn't match `idmsa.apple.com`. The user has to pick
  it on the card, [once](0259-one-time-login-for-another-site.md), or
  [trust it](0260-trusted-sites-for-secure-input.md) for that site.
- **Not filled:** two or more sign-in frames on one page, frames that aren't
  HTTPS or not visible, and fields in closed shadow roots. A frame without a
  field that has a clear role isn't filled either, also not with `request`.
  There the user takes control.
- **An embedded frame can be hostile,** for example an advertisement that
  imitates a sign-in. A saved login matches only the frame's real origin, but
  a user can still type into the form or choose a login by hand. The card
  names the frame's site, which is the one to check.
- The reverse is possible too: a hostile page can embed a real sign-in. It
  can't read the values, but the bot's browser may end up signed in there.
- The engine and the browser service image must be updated together. An older
  service finds no fields in frames. The image pinned in the
  [Dokploy template](../../deploy/dokploy/compose.yaml) predates this.
- This record states the contract. It doesn't say that the contract is
  tested. **Real Apple pages were not tested**, nor any other real site.
  Whether Apple accepts a sign-in in this browser is unknown.

See [setup](../../README.md#sign-in-frames), the
[tool contract](../documents.md#agent-tool-secrets) and the
[security limits](../security.md#sign-in-frames).

## Open questions

- Whether Apple accepts a sign-in in this browser at all.
