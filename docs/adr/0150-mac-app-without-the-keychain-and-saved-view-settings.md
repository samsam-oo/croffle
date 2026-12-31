# 0150 — The Mac app without the Keychain, and view settings kept in the desktop apps

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- [0212](0212-windows-desktop-and-screen.md) (proposed) amends item 5
  on Windows only: System is a third theme choice and the default.
- [0297](0297-light-dark-and-system-on-every-device.md) (proposed) amends
  item 5 and its open question: the apps on iPhone, Android and Linux keep the
  three settings too, and System is a choice and the default everywhere.
- [0392](0392-zoom-the-desktop-app.md) (proposed, 2026-12-31) amends item 5: one size of the page for all servers.
- Owner direction, 2026-12-24 (summarized from Korean):
  - the Mac app does not use the Keychain at all, not even once to move or
    delete what is there. Pairing and the node are set up again by hand;
  - its credentials are private files of the user instead: folder `0700`, files
    `0600`. The owner chose this after being told that other programs of the
    same account can read them;
  - UI settings, which were reset every time the app was closed and opened, are
    kept.
- Drafted for this change and not approved individually: everything else below,
  namely paths, names, and checks, the shared file for notification previews,
  which three settings are kept and that they are kept per server, the two
  commands, and leaving the other platforms as they are.
- Implementation: see [Implementation status](#implementation-status).
- Supersedes, in part and **on macOS only** (their texts are not changed beyond
  a note):
  - [0007](0007-pairing-and-authentication.md), clarification of 2026-12-19,
    "Native app", and [0018](0018-m4-app-client-shell-and-device-credentials.md)
    item 4: the device key in the Keychain. No fallback to web storage stands;
  - [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md) item 8 and
    [0121](0121-send-tokens-that-carry-the-phones-address.md) item 2: where the
    key per server and the revoke token are;
  - [0130](0130-notification-previews-and-opening-the-chat.md) item 5: the
    preview key in a shared Keychain group;
  - [0138](0138-desktop-menu-and-linked-node.md) item 5: the linked node's key
    in the system's credential store and in no file.
- Amends, in the Mac and Windows apps only, where three choices are kept:
  [0033](0033-remember-theme-on-this-device.md) item 2,
  [0043](0043-resizable-workspace-panes.md) item 4, and
  [0103](0103-compact-mode-for-the-chat-list.md) item 4.
- Unchanged: the credential stores of iPhone, Windows, and Linux, no pairing on
  Android, what browsers store, all encryption and its formats, `croffle-node`
  on its own, and when the linked node starts
  ([0149](0149-desktop-node-starts-again-with-the-app.md)).

## Context

The Mac app kept three secrets in the Keychain: the device key, the linked
node's key, and the notification registration. With push notifications a fourth
one, the preview key, was shared there with the notification extension. The
owner does not want the app to use the Keychain.

Separately, the app's webview is private: it writes nothing to disk, so that no
chat is left behind. The theme, Compact Mode, and the width of the chat list
are in web storage, and so they were lost whenever the app ended.

## Decision

### 1. No Keychain in the Mac app (owner direction)

The app and its notification extension neither read, write, nor delete anything
in the Keychain. If the files below cannot be used, the app reports an error.
It does not fall back to the Keychain or to web storage.

### 2. Private files (owner direction; details drafted)

- Folder: `~/Library/Application Support/dev.croffle.client/credentials`, with
  mode `0700`. Builds with either bundle identifier use the same one.
- One file with mode `0600` per secret: the device key and the linked node's
  record for each server, and one notification registration. **The files are
  not encrypted.**
- The app uses the folder and reads a file only if they belong to the user and
  have exactly these modes, and it follows no links. Otherwise it reports an
  error and does not repair the permissions.
- A save replaces the file as a whole. "Disconnect" removes the device key and
  the node's record of that server only.
- File actions of the linked node cannot reach the folder. Shell can.

### 3. The preview key (drafted)

Only the notification extension needs this key besides the app, and it runs in
a sandbox. Both share it as a file with the same modes in an App Group container,
`<TEAM_ID>.app.croffle.client.notifications`. A build without that group in its
signature gets no key and shows Apple push without a preview, as before. The key
and the encryption do not change.

### 4. No migration (owner direction)

After the update the Mac app is unpaired. The user pairs it again, sets the node
up again, and turns notifications on again. The server cannot tell that the new
device is the same Mac:

- the earlier device and its linked node stay on the server, and the earlier
  keys stay valid **until the user revokes that device**. This also removes its
  node and ends its notifications;
- the old Keychain entries stay where they are. The app does not mention them
  or offer to remove them.

### 5. Three view settings are kept (owner direction; details drafted)

- The Mac and Windows apps keep the **theme**, **Compact Mode**, and the
  **width of the chat list** for each server, in `preferences.json` in the
  app's configuration folder. Nothing else is accepted: no chat, drafts, keys,
  or other web storage.
- The webview stays private.
- The page asks the app with `load_preferences` before it first renders, and
  hands over a change with `save_preferences`. The app itself decides which
  server the values belong to.
- Without saved values, or if they are damaged, the defaults apply: light,
  Compact Mode on, and the standard width. A failure to load or save does not
  keep the page from working.
- "Disconnect" keeps the settings, as in the browser.
- Choices made before this were never on disk and are made once more.

## Alternatives considered

- **Move the entries once, or delete them.** Not chosen: the owner wants no
  access at all, and even one access can make macOS ask.
- **Encrypt the files.** Not chosen: without the Keychain, the key for that
  would be in another file of the same account. It would look safer than it is.
- **Pair at every start.** Not chosen: a pairing has to survive a restart
  ([0007](0007-pairing-and-authentication.md)).
- **Give up previews on the Mac**, or let the extension read the app's folder.
  Not chosen: the first removes a feature, and the sandbox prevents the second.
- **Make the webview's storage permanent.** Not chosen: more than three
  settings would then stay on disk.
- **Keep the settings on the server.** Not chosen: they belong to one device.

## Consequences

- The Mac app causes no Keychain prompt any more. Signing a build on a Mac still
  uses the signing identity in that Mac's Keychain.
- **Any program of the same account can read the credentials**, without a
  prompt. With the device key it can do everything that a paired device can.
  That includes a bot with Shell on this Mac, and so also approving its own
  requests. Whoever does not want that turns Shell off for the node.
- At rest, only the account's permissions and, if it is on, FileVault protect
  the files. Backups such as Time Machine contain the credentials. Who gets hold
  of a copy can use them until the device is revoked.
- Removing the app leaves its files. "Disconnect" first, and revoke the device.
- Settings are kept only if both the app and the web page of the engine have
  this change. With an older one of either they are reset as before.

## Implementation status

As of 2026-12-24 this is being put into the code of the native app, its
notification extension, and the web page. The engine, its routes, and
`croffle-node` need no change, and there is no migration. This record does not
say that a check has passed, and nothing of it has been verified on real macOS
or Windows. Details are in the
[security notes](../security.md#m4-app-and-device-keys).

## Open questions

- Whether the drafted details are accepted.
- Whether the iPhone app should keep the three settings too. Its webview is
  private as well, and it is left as it is here. The same holds for the Linux
  build.
