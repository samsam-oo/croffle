# ADR-batch25-browser — Browser view: come forward, sharper, one tab per chat

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (requests and the choices marked owner-decided);
  details drafted

The number is given when the branches of this batch are merged.

## Context

The owner reported on 2026-12-31 that the screen view does not open while it
is open already. While a view was live, "Screen" in the chat header only
changed its pin ([0082](0082-one-screen-for-computer-and-browser.md) item 6):
nothing visible happened, and a second press let go of the pin, so the view
closed 30 seconds after the work. A bot's approved `open_screen` or
`open_browser` for the view already shown changed nothing either, because its
address was the same.

## Decision

1. **"Screen" always shows its effect.** While a small view is live, a press
   makes it large and pins it; while it is large, a press makes it small and
   leaves the pin. An inactive view connects again. A view that waits for a
   screen that cannot be shown leads to standby, which offers another one.
   This replaces "A view is open" in 0082 item 6; the pin is changed in the
   view's menu. The connection stays the same.
2. **Asking for the view that is open brings it forward** in the same way, for
   `open_screen` and `open_browser`. Another target still replaces it in place.
3. **The page is as wide as the browser says.** A `frame` or `page` message may
   name the `width` of the picture at 100 %. Without a valid one the app takes
   1280, so older nodes and engines keep working. The zoom shown is read from
   it; a click still names a pixel of the picture. This amends
   [0296](0296-zoom-in-the-live-browser-view.md), whose page is always 1280
   pixels wide.
4. **A tab says which chat has it** (owner-chosen picture). It shows the bot's
   face, the chat's title, and a dot while the bot works in it. The engine
   sends only the chat's ID; the app looks the title up in its own list and
   shows the bot's name if the chat is not there. The status names the bot, the
   chat and "Working", also when the work is for another chat. A tab without a
   chat looks as before.
   - The view shows the tab of its own chat first. A tab the user chose stays
     until they go back to that one or make the view small. Control goes before
     both; after it the view returns to the chat's tab.
   - This amends [0367](0367-a-new-browser-view.md) items 2 and 3.
5. **The window changes size as one.** The window, its page, the picture and
   the chat beside it move over the same 380 ms and curve. The new layout is
   applied once and only transforms and opacity move. The window has no shadow
   on the way, and its buttons come in at the end. Pictures that arrive
   meanwhile wait: only the latest is drawn, and the engine is told about all
   of them. Turned around halfway, it goes on from where it is. With reduced
   motion the size changes at once. This amends
   [0082](0082-one-screen-for-computer-and-browser.md) item 10.
6. **A button's background stays inside what it lies on.** This covers the
   status, the tab cards, the round browser buttons and the menu of the view.
   Touch targets stay at least 44 px.
7. **Website logins work over plain HTTP as over HTTPS** (owner-decided: no
   separate permission; the existing logic and safeguards are enough). Secure
   fill, `login`, the private POST, saved items, live logins, trusted sites
   and the website of an edited 1Password item accept `http://` origins. There
   is no HTTP-specific warning, setting or approval. Drafted:
   - Scheme, host and port must all match. A login saved for `https://` is
     never found or used by itself on `http://`, or the reverse. Only a paired
     user can choose it there, as for any other site
     ([0259](0259-one-time-login-for-another-site.md),
     [0260](0260-trusted-sites-for-secure-input.md)). `:80` and `:443` equal no
     port only for `http` and `https` respectively.
   - A website saved without a scheme still matches nothing
     ([0245](0245-live-dashlane-logins.md)).
   - The browser submits only to the page's own origin, scheme included. An
     HTTPS page never fills an HTTP frame, nor an HTTP page an HTTPS one.
   - Bot grants, approvals, Auto and Manual, the Vault lock, masking and
     blocked internal addresses are unchanged. MCP calls still need HTTPS
     ([0380](0380-saved-secrets-in-commands-and-mcp.md),
     [0387](0387-live-mcp-logins-follow-permission.md)).

   This amends [0237](0237-vault-and-secure-forms.md) items 2 and 6,
   [0258](0258-direct-secure-fill.md) items 1 and 3, and the HTTPS-only wording
   of 0244, 0245, [0246](0246-vault-over-local-http.md), 0259, 0260 and
   [0284](0284-secure-fill-in-sign-in-frames.md).
8. **A larger, sharper page** (owner-decided: 1536x864, JPEG quality 80). The
   browser window is 1536x864 and every picture for the viewer and the AI has
   quality 80. A pixel of the picture is still a pixel of the page.
9. **Every chat of a bot has a tab of its own** (requested by the owner; rules
   drafted). The engine remembers in memory which chat has which tab.
   - Each action goes to its chat's tab; the node switches and acts in one
     step. A chat's first `open` takes a new tab, or an empty or matching one
     that nobody has. A popup belongs to the chat whose page opened it.
   - A tab's number means the list the chat was last given. A chat can't act in
     or close another one's tab, and is told so.
   - Chats take turns: one waits up to 10 seconds, then gets `limited`. It
     holds no database lock meanwhile. A user who takes control, a cancelled or
     ended turn and a Vault lock end the wait.
   - A secure form is filled in the tab that was reviewed, after the same
     checks of origin and document as before.
   - A dialog left open in a chat's tab is dismissed, never accepted, when
     another chat goes on.
   - Tabs of ended chats stay open and become free. The engine remembers at
     most 64 chats per bot and browser.
   - An older node is sent no new field: a second chat's `open` becomes a new
     tab and actions in another chat's tab are refused, but a tab's number can
     still shift there.

## Alternatives considered

- Keep the button as the pin and only never unpin with it: a press on a small
  view would still show nothing.
- Close the view with a second press: the `×` does that, and it would end a
  view the user meant to open.

## Consequences

- The header no longer unpins a view; "Pin screen" in the menu does.
- Plain HTTP is not encrypted. Anyone on the network path can read the
  password, code and session, or change the page so that croffle fills a form
  of their own. An automatic grant for an `http://` site accepts that risk
  ([limits](../security.md#sign-in-over-http)).
- A form on an HTTP page that posts to HTTPS is filled but not submitted.
- HTTP logins need a new engine and browser image, and new nodes where they
  read 1Password or Dashlane. **Update the engine first:** an older one refuses
  a newer node's whole login list if any login in it has an HTTP website.
- Titles and the chat's own tab need the new engine. Sharper pictures also need
  the new browser image, and an updated desktop app for connected computers.
- The changes of size were not measured on a phone or tried with a real
  computer's screen.
- Pictures have about 1.5 times the pixels, so more traffic, and an AI may
  count more tokens for a screenshot.
- Switching tabs clears agent-browser's element numbers. The bot looks again
  before it acts, so chats that alternate are slower.
- A dialog in a background tab can still hold up agent-browser 0.45.0 for up to
  25 seconds. The unchanged image did the same.
- `/secrets` with two chats was not run from the engine to a real site.
- Not verified on real devices or with real provider accounts.

## Open questions

None yet.
