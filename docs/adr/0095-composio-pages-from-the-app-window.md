# 0095 — Open Composio's pages from the app window

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized): the message "This app window
  cannot open the sign-in pages. Open croffle in a web browser to add a
  key or connect an app." goes away, and integrations work in the app
  window itself, also in app windows that are already installed.
- Drafted for this change and not approved by the owner: everything else
  below, namely the native command, the exact addresses it takes, the
  address to open by hand, and the wording.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Amends, in part:
  - [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6: the
    shell gets one more command, `open_composio`, beside the three
    keychain commands. What it refuses (other origins, new windows,
    downloads, web permissions) does not change;
  - [0070](0070-optional-integration-providers.md) items 6 and 9: in the
    app window the provider's page opens in the system's browser instead
    of a new tab. The note under "Implementation status" that the desktop
    app cannot enter a key or sign in no longer holds.
- [0091](0091-use-existing-composio-connections.md) and
  [0094](0094-composio-for-you-connections.md) apply in the app window as
  they do in a browser; their contracts do not change.
- The texts of these ADRs are not rewritten beyond a note.
- Note (2026-12-24): the proposed
  [0134](0134-mcp-sign-in-from-the-app-window.md) lets the app window sign in
  to MCP servers with commands of its own, so the consequence and the open
  question on them no longer hold. `open_composio` does not change, and
  neither does the text below.

## Context

The native shell shows the web app of one engine and refuses every other
page and every new window
([0018](0018-m4-app-client-shell-and-device-credentials.md) item 6). A
link to Composio therefore did nothing there, and the Integrations page
turned everything off with a message, although only the links were
affected. Entering a key, listing and adding existing connections, and
assigning bots need no outside page.

Forces:

- The engine serves the web app, so an installed shell shows the new
  Integrations page at once, but gets a new native command only when it is
  rebuilt and installed again.
- The shell trusts the engine's page with little on purpose. Over plain
  HTTP someone on the network can change that page, so whatever the page
  can ask of the shell, an attacker can ask too.
- A sign-in link decides which app account is attached (0070 item 9). It
  must not end up in a log or an error message.
- The clipboard is not available to a page on a plain HTTP LAN address.

## Decision

1. **Integrations work in the app window.** Adding and replacing a key of
   either kind, viewing and adding existing connections, choosing bots,
   connecting a new app, and reconnecting are offered as in a browser. The
   message is gone. Two things stay: integrations are off while the engine
   has no key to encrypt with, and the note about plain HTTP
   ([0084](0084-integration-and-channel-credentials-over-http.md)).

2. **Composio's pages open in the system's browser, on a click.** The app
   window never shows them and never opens one by itself. The sign-in is
   finished in the browser, while the app window goes on asking the engine
   for the result, as before. In a web browser nothing changes: the links
   are ordinary links that open a new tab.

3. **One narrow native command.** `open_composio` takes `{"url"}` and
   hands the address to the system only if it is one of these:

   | Address | For |
   |---|---|
   | `https://dashboard.composio.dev/~/project/settings/api-keys` | Getting a project API key |
   | `https://docs.composio.dev/reference/authenticating-to-composio#user-api-key` | How to get a user API key |
   | `https://connect.composio.dev/link/…` or `https://app.composio.dev/link/…` | A sign-in link |

   The first two must match exactly. A sign-in link needs something after
   `/link/` and may have a query, but no user name, password, port other
   than the default, or fragment. These are the engine's own rules for a
   link it accepts from Composio; the app applies them as well. Anything
   else is refused. The command answers nothing on success and only a
   fixed code on failure: `forbidden` (not the engine's page), `invalid`
   (another address), or `unavailable` (the system did not open it). It
   never returns or logs the address or the system's error text.

4. **The same guard as the keychain commands.** Only the main window
   showing the configured engine origin may call it (0018 item 6). It is
   no general way to open links: the shell uses `tauri-plugin-opener` from
   its own code only, the page gets none of that plugin's commands, and
   navigation, new windows, and links elsewhere in the app, those of MCP
   servers and AI sign-ins included, are handled as before.

5. **An address to open by hand.** When a click could not open the
   browser, because the shell has no such command yet or the system
   refused, the app says so and offers "Show link". It offers the same
   after a click that seemed to work, in case nothing opened. Only when
   the user asks does the address appear, as text to select and copy into
   a browser. croffle does not copy it by itself, store it, or log it. The
   address of a sign-in goes away when that sign-in ends. A failure to
   open does not cancel the sign-in.

## Alternatives considered

- Keeping the message and pointing to a browser: rejected by the owner.
- Allowing the app window to go to Composio's pages, or to open them in a
  second window: not chosen; the shell would show pages of another origin,
  with no address bar to check before signing in, and the sign-in pages of
  Google and others often refuse embedded web views.
- Letting the page open any `https` address in the browser, or giving it a
  general opener permission: not chosen; it would let changed script on
  the engine's page send the user anywhere.
- Having the engine open the page: not possible; it usually runs on
  another computer or in a container.
- Always showing the address, or copying it automatically: not chosen; a
  sign-in link is worth protecting, and it would stay visible or in the
  clipboard for no reason where opening works.
- Requiring everyone to install a new shell first: not chosen; the owner
  asked for installed app windows to work too.

## Consequences

- Keys, existing connections, and bots work in installed app windows
  without an update. Opening a page with one click needs a rebuilt shell;
  until then the address is opened by hand.
- The shell has one more thing that script on the engine's page can
  trigger, and it cannot tell a click from a script. Changed script could
  open Composio's pages unasked, a sign-in link made by someone else
  included. It cannot open anything else or read a result. The advice
  stays: check the page and the identity shown before finishing.
- The address leaves croffle when the browser opens it. The browser keeps
  it in its history, and on Linux and macOS it is an argument of the
  system's opener, briefly visible in the local process list.
- That the system accepted an address does not prove that a page opened;
  on iOS a failure is not reported at all.
- The shell gets its first plugin, `tauri-plugin-opener` (Apache-2.0 or
  MIT), which adds 33 packages to `Cargo.lock`.
- The list of addresses is in the native shell as well as in the engine
  and the app. If Composio moves its pages, all three need a change, and
  installed shells fall back to the address by hand.
- Signing in to an MCP server still needs a web browser
  ([0068](0068-oauth-sign-in-for-mcp-servers.md)).
- Not run against a real Composio account, nor in an installed app window
  on macOS, Windows, or iOS.

## Open questions

- Whether this ADR is accepted.
- Whether the sign-in pages of MCP servers should open from the app window
  in a similar way; their addresses are not known in advance.
- Whether the first real run on each platform opens the browser as
  expected.
- See also [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
