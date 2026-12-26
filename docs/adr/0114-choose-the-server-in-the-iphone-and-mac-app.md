# 0114 — Choose the server in the iPhone and Mac app

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- For server choice and pairing on Windows see the proposed
  [0179](0179-windows-app.md).
- Owner direction, 2026-12-22 (summarized from Korean), for the iOS and
  macOS app:
  - the app asks for the server's address the first time it opens, checks
    the connection, and then goes on to pairing;
  - Settings → Server changes the address later;
  - what the app stores to sign in is kept apart for each server;
  - when the server cannot be reached, the address can still be changed;
  - ordinary domain names stay on HTTPS.
- Drafted for this change and not approved by the owner: everything else
  below, namely how the setup screen is delivered, the native commands and
  who may call them, the check, the time limit, what is saved, and wording.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Amends, in part:
  - [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6: on
    iOS and macOS the one engine origin is chosen in the app instead of
    being fixed by `CROFFLE_ENGINE_ORIGIN`, and the shell has one page of
    its own. Its rules for an origin, and one trusted origin at a time,
    stay;
  - [0026](0026-settings-window-and-autosave.md) item 1: the Connections
    group gains "Server", in that app only;
  - [0107](0107-phone-notifications-without-an-account.md): a phone can
    change its engine without a new build. One gateway per build stays.
- The texts of these ADRs are not rewritten beyond a note.
- Note (2026-12-23): the proposed
  [0124](0124-open-the-saved-server-directly.md) amends items 2 and 4
  only for a launch with a saved server and no run-time override. The app
  opens that origin directly, without the setup page or the two requests
  before opening it. The 12-second limit in item 5 stays. The text below
  is unchanged.
- Note (2026-12-23): the proposed
  [0127](0127-notifications-on-mac-iphone-and-web.md) extends item 9 to
  the Mac app.
- Note (2026-12-24): the proposed
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md)
  supersedes item 8 on the Mac only in where the key of each server is kept: in
  a private file, not in the Keychain. The text below is unchanged.
- Note (2026-12-24): the proposed
  [0152](0152-pair-with-the-server-address.md) amends items 3, 5, 6, and 8 to
  10: the address field also takes the full pairing link, which chooses the
  server and pairs in one step, and there is no separate step for a token. An
  address alone works for a server the app is paired with, and a new server is
  saved only once the app is paired with it. The text below is unchanged.

## Context

The native shell opens one engine origin
([0018](0018-m4-app-client-shell-and-device-credentials.md) item 6). On iOS
it was fixed when the app was built, so another address meant building and
installing the app again. A Mac could change it only through an environment
variable. With a wrong address, or an engine that is off, the window stayed
empty.

Forces:

- The engine serves the web app, so nothing in it helps while the engine
  cannot be reached. A screen that has to work then must be in the app.
- The shell trusts exactly one origin with the device key and the other
  native commands. Over plain HTTP someone on the network can change that
  origin's page, so the page must not be able to choose whom the shell
  trusts next.
- The device key and the phone's notifications belong to one engine and
  must not reach another.

## Decision

1. **A setup screen inside the app (owner-directed).** The iOS and macOS app
   contains a small page of its own (`native/launcher/`) that asks for the
   server's address. It shows when no server is saved, when the user
   changes the server, and when the server cannot be opened. It is
   shown in the one main window, in place of the engine's page. It loads
   nothing from the network and has a content security policy of its own.

2. **After the first time, the app opens the saved server.** The app keeps
   one address, only as an origin (scheme, host, and port), for this
   installation. `CROFFLE_ENGINE_ORIGIN` at build time only fills in the
   address field as a suggestion on these two platforms; without it the
   field is empty. On a Mac the same variable at run time names the server
   for that start only and leaves the saved one alone, unless the user
   chooses another on the setup screen. An app that was already paired with
   the address it was built for asks once to confirm that address and is
   then still paired. An invalid value of the variable stops the app, as
   before.

3. **What counts as an address.** The rules of 0018 stay: a bare
   `http(s)://host[:port]`, and plain `http` only for `localhost` and
   loopback, private, link-local, or unique-local IP addresses. An address
   typed without a scheme gets `https`, an IP address and `localhost` too.
   Plain HTTP needs `http://` typed out, so that nobody ends up there
   unknowingly. A pairing link is not an address and is refused.

4. **Checked before it is trusted.** The app itself, not a page, asks the
   address for `GET /healthz`, which must answer `200` with
   `{"status":"ok"}`, and for the web app at `/`, which must be an HTML page.
   The requests carry no key or token, follow no redirect, use no HTTP proxy,
   and end after 10 seconds. Only then does the app open the address. When
   the check fails, the field can be corrected. The check finds typing
   mistakes and engines that are off; it does not prove whose engine it is.
   For that there is only HTTPS.

5. **Saved once it really opened.** The engine's page tells the shell once
   that it is running, and only then does the app save the address. If that
   does not happen within 12 seconds, the app shows the setup screen again
   instead of an empty window. After any failure the server saved before
   stays saved, and the next start opens it. An engine that goes away later
   does not end the page: that page then offers changing the server too.

6. **Four commands, each for one side only.** They exist on iOS and macOS:

   | Command | Who may call it | Does |
   |---|---|---|
   | `server_info` | the setup page | answers `{"address","mode","saved"}`; `mode` is `setup`, `resume`, `edit`, or `failed` |
   | `connect_server` `{"address"}` | the setup page | checks the address and opens it; else `invalid`, `insecure`, `unreachable`, `not_engine`, or `unavailable` |
   | `show_server_setup` | the page of the active server | opens the setup screen |
   | `server_ready` | the page of the active server | says that the page is running, which saves the address |

   The last two take no arguments. The engine's page can therefore ask for
   the setup screen, but cannot suggest an address, read which servers were
   used, or make the shell trust another one. A person types and confirms
   it on the app's own screen. The setup page in turn cannot use the
   device key or any other native command, except to drag and zoom the
   window on a Mac.

7. **One trusted server at a time.** The native commands work only for the
   exact origin of the open server, and the window shows only that server,
   or the setup screen while none is open. Going back in the page's history
   leads to neither an earlier server nor the setup screen. A call that
   began on one server never acts on another, and no key or send token is
   handed out once the app has left that server.

8. **Each server keeps its own key (owner-directed).** The keychain entry is
   named after the exact origin, as before. Changing the server neither
   copies, deletes, nor revokes a key. A new server is paired in the usual
   way; on going back, the app is still paired there unless it was revoked.
   `https://engine.example.com` and an IP address of the same engine are
   two servers for the app.

9. **The earlier server stops notifying.** A phone has one registration at
   the gateway ([0107](0107-phone-notifications-without-an-account.md) item
   3). When another server has opened and is saved, the app itself stops
   notifications on the phone and deletes the registration at the gateway,
   later if that cannot be reached. A failed change or a restart with the
   same server leaves it alone. Notifications have to be turned on again for
   the new server, and also after going back.

10. **Where to change it.** Settings → Server shows the address in use and
    "Change server…". The pairing page offers the same, and so does a notice
    in the chat list after 10 seconds without a connection. All of them show
    only in an app that has the setup screen, which marks the page with
    `data-croffle-server`; a browser and an older app show nothing new.

11. **A person changes the server.** The AI has no `/manage` operation for it
    ([0104](0104-the-ai-manages-croffle-itself.md)): it would take the app
    away from the engine that the AI runs on.

12. **Other platforms stay as they are.** On Linux, Windows, and Android the
    shell opens `CROFFLE_ENGINE_ORIGIN` or its default as before, without
    the setup screen or its commands.

## Alternatives considered

- Address fixed in the build: replaced by the owner.
- An address field in the engine's own page: not chosen; it is missing
  exactly when the engine cannot be reached, and script on that page could
  then choose whom the shell trusts.
- Letting the page pass the new address to the setup screen: not chosen;
  changed script could fill in its own server and hope for a tap on
  "Connect".
- A list of servers to switch between: not chosen; one engine serves one
  user, and the keys of earlier servers are kept anyway.
- Moving the device key along with a new address of the same engine: not
  chosen; the app cannot tell that it is the same engine, and would hand
  the key to a stranger.
- Falling back from `https` to `http`: not chosen; someone on the network
  could force it.
- Finding engines on the local network (Bonjour): not evaluated in depth.

## Consequences

- One build of the app works for any engine. Notifications still need the
  gateway the app was built for ([0107](0107-phone-notifications-without-an-account.md)
  item 4).
- The address is a small file in the app's configuration directory, not a
  secret. A missing, unreadable, or changed file that is no valid address
  counts as no saved server.
- The shell contains a page of its own, which is a second trusted origin
  inside the app, with commands of its own.
- Script on the engine's page can open the setup screen unasked. That is a
  nuisance and changes no server.
- Someone who gets the user to enter a foreign address gets that server's
  page shown in the app, with the app's native commands for that origin
  only. The keys of other servers stay out of its reach.
- Keys of servers no longer in use stay in the keychain, and the device
  stays in the list of that engine, until it is disconnected or revoked
  there.
- The check needs an engine whose `/healthz` and web app are both reachable.
  An engine without the web app, or one that is reached only through an HTTP
  proxy, cannot be chosen.
- An engine whose web app is older than this change never reports that it is
  running, so the app takes it for one that did not open. Engine and app
  have to be updated together.

## Open questions

- Whether this ADR is accepted.
- Whether Linux and Windows should get the setup screen, and Android once it
  has a key store
  ([0018](0018-m4-app-client-shell-and-device-credentials.md)).
- Whether the app should list the servers it has keys for, and offer to
  forget one.
- See also [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
