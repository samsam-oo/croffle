# 0152 — Pair with the server address

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- For server choice and pairing on Windows see the proposed
  [0179](0179-windows-app.md).
- Owner direction, 2026-12-24 (summarized from Korean): the iPhone and Mac app
  does not ask for a token after the server's address. Both become one screen
  with one address field.
- Drafted for this change and not approved individually: everything specific
  below, namely which text counts as an address, how the link reaches the
  page, the fixed codes between page and app, when the app returns to its
  screen, and wording.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Amends, in part (its text is not rewritten beyond a note):
  [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md)
  - item 3: a pairing link is no longer refused in the address field;
  - items 5 and 9: a newly chosen server is saved, and the notifications of the
    earlier one end, only once the app also holds a key for the new one;
  - item 6: `show_server_setup` takes one optional fixed code, and
    `server_info` and `connect_server` gain answers;
  - item 8: how a new server is paired;
  - item 10: these apps no longer show the engine's pairing page, except as
    described in item 6 below.
- Unchanged: pairing itself, its links, lifetime, limits, and
  `POST /api/pair` ([0007](0007-pairing-and-authentication.md),
  [0020](0020-pairing-request-expected-kind.md)); consent before a stored key
  is replaced ([0018](0018-m4-app-client-shell-and-device-credentials.md)
  item 3); one trusted origin at a time and a key for each; opening a saved
  server directly ([0124](0124-open-the-saved-server-directly.md)); where keys
  are kept ([0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md)).

## Context

On first use the app asked for the server's address on its own screen, and
then the engine's page asked for a pairing link or token. The link already
contains the address, so the user entered the same thing twice, on two screens
that look different.

Forces:

- Pairing must stay as strict as it is. An address alone must not let a device
  in.
- The engine's page must not choose or fill in a server
  ([0114](0114-choose-the-server-in-the-iphone-and-mac-app.md) item 6).
- The link holds a secret until it is used or expires. The saved address,
  messages, and logs must not contain it.

## Decision

1. **One field, "Server address" (owner-directed).** It is on the app's own
   setup screen. There is no second field or step for a token.

2. **It takes one of two things.**
   - The **full pairing link**, exactly as `croffle-engine pair device`
     prints it: `https://engine.example.com/#pair=<PAIRING_TOKEN>`. It chooses
     the server and pairs the app in one step.
   - The **address alone**, `https://engine.example.com`, for a server that
     this app is already paired with.

   A pairing link needs its `http://` or `https://`, and nothing but an
   optional `/` may stand between the origin and `#pair=` with the 64
   hexadecimal digits. A token alone, another path, a query, a user
   name, or any other fragment is refused before anything is contacted. The
   rules for the origin, plain HTTP included, stay those of 0114.
   `CROFFLE_ENGINE_ORIGIN` and the saved address stay a bare origin.

3. **An address alone never pairs.** The app first checks the address as
   before, so that a server that is off or is not croffle is reported as such.
   If it then has no key for that server, it stays on the same screen and asks
   for the full pairing link (`pairing_required`). A server named for one start
   by `CROFFLE_ENGINE_ORIGIN` on a Mac, and the saved one, open without this
   check; item 6 applies when the app is not paired there.

4. **The token goes to that server's page only, once.** The app checks the bare
   origin as before, without the token. Then it opens exactly that origin with
   the `#pair=` fragment. The page removes the fragment before it renders and
   redeems it through the existing pairing code. Once the page has started, the
   app lets it open no other address with `#pair=`. The app does not save the
   token, does not put it into a message or log, and does not use it again for
   a retry. The field no longer shows it once it was sent.

5. **An existing pairing is replaced only with consent.** If the app already
   holds a key for that server, the page asks first, as in a browser. Declining
   keeps the earlier pairing and leaves the link unused. If pairing fails after
   consent, the earlier pairing stays too, and the page stays open.

6. **Back to the same screen when pairing is missing or failed.** The app marks
   the page with `data-croffle-pairing-address`. A marked page without a key
   shows no form of its own. It calls `show_server_setup` with one of two fixed
   codes: when no link is waiting, for example after the device was revoked or
   disconnected, and when the engine refused the link.

   | `pairing` | `mode` of `server_info` | Meaning |
   |---|---|---|
   | `required` | `pair` | This device is not paired there. |
   | `failed` | `pair_failed` | The link is invalid, expired, used, or for a node. |

   After any other failure, such as too many attempts, no connection, or a key
   that could not be read, saved, or removed, the page stays. It shows its exact
   message, which can name something to do, and a button that leads to the
   screen with `required`.

   No other value is accepted, and the page still cannot pass an address or
   text. The app fills in the origin that was open and never the link. Without
   a code the command opens the screen for changing the server, as before. The
   engine's page keeps its own pairing form while an app's connection request
   waits there for a decision, because leaving would lose that request.

7. **A new server counts only once the app is paired with it.** The app saves
   its address, and ends the notifications of the earlier server, when the page
   has started and a key for that origin is stored, whether it was there before
   or is saved after pairing. After a refused link the earlier server therefore
   stays the saved one and keeps its notifications. The app cannot tell whether
   the engine has revoked a stored key, so such a key counts too. A server named
   for one start by `CROFFLE_ENGINE_ORIGIN` is still never saved.

8. **Everything else keeps its pairing page.** Browsers, and the app on Linux
   and Windows with its configured server, take the link or token there as
   before. Android still refuses to pair. Nothing changes for an iPhone or
   Mac app built before this either; it does not set the mark. A new app
   with an older engine still pairs from the link, but shows that engine's own
   form when pairing is missing or fails.

## Alternatives considered

- **Address and token as two fields on one screen.** Not chosen: the owner
  asked for the address alone, and the link already contains both.
- **Let the address alone pair a device.** Not chosen: anyone who can reach the
  engine could then join it.
- **Let the app redeem the token itself.** Not chosen: the page already checks
  the key store, asks for consent, and revokes a device whose key could not be
  saved. A second copy of that could come to differ.
- **Accept a token alone for the server entered before.** Not chosen: it would
  bring back the second step.
- **Scan a QR code, or open the link in the app from elsewhere.** Not evaluated
  in depth.

## Consequences

- A new device needs one paste. The operator still creates the link, for
  exactly the address that the device uses.
- **One paste now decides whom the app trusts and pairs it there.** A link from
  someone else opens that person's server. Keys of other servers stay out of
  its reach, but only links from one's own engine should be used.
- The page of the chosen origin gets the token, as when it was pasted there.
  Over plain HTTP, someone on the network can read it.
- The clipboard can still hold the link. It works once and for five minutes.
- The checks before opening do not prove whose engine it is, as in 0114.
- A failed attempt may have used up the link, so a new one can be needed.
- No engine, API, or database change.
- Not verified on a real iPhone or Mac.

## Open questions

- Whether the drafted details are accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether Linux, Windows, and Android should get this screen, as in
  [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md).
