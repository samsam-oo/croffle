# Web app

**Coordinated 1.0.3 switch, owner-directed 2026-12-31:** update engine,
served web assets and installed macOS/Windows/iOS/Android apps together.
There is **no 1.0.2 compatibility, paired REST or `/ws` fallback**.
The shared `/rpc` connection carries named protobuf methods, typed
send/decision/file calls and the main resumable log; `/rpc/media` opens
bounded screen/browser/screenshot streams. See the
[active inventory](../docs/rpc.md), proposed
[ADR 0376](../docs/adr/0376-coordinated-app-rpc-cutover.md) and
[upgrade guide](../README.md#app-103-coordinated-upgrade). Reload open tabs
after the matching deployment. Retained pairing, pre-auth versions,
health, peer exchanges, external OAuth/MCP/webhooks, checked assets and
`/node` keep their existing protocols.

Older paired endpoint-shaped references below describe retired interfaces
and domain body shapes, not active URLs or HTTP Bearer/JSON instructions.
Production adapters select `RpcMethod`, never a path/verb. Development
preview/test fixtures must not create a production REST fallback or hide
real transport errors. No integrated or real-device checks are claimed here.

To work on the app against a real engine, run `pnpm dev` from the
repository root: it starts the database and the engine in Docker and
this Vite server on the host, on `0.0.0.0:5173` for a trusted LAN (see
the [README](../README.md#development-with-pnpm-dev)).

`pnpm --dir web run dev` starts this Vite server alone, on
`127.0.0.1:5173` only and without an engine, so the app cannot pair or
chat there.

For ChatGPT and Claude, "Open sign-in page" is a normal new-tab link
in a browser. Only a click in Tauri calls `open_ai_sign_in` to open the
official page in the system browser. Updating the web app alone does not
add that command. In an older shell, copy "Sign-in link" into a browser
and keep the dialog open ([ADR 0232](../docs/adr/0232-ai-sign-in-from-the-app-window.md), proposed).

[Local accounts](../README.md#local-accounts) share an origin but not
a workspace. On a fresh engine, `pnpm dev:pair` issues the first owner's
setup link. Only the latest one works. After signup this command pairs
another device to the original account, not a new person. To create a
second account, as owner or admin choose **Settings → Administration →
Members → Invite member**. Open that link in another browser profile,
not another tab. Both signup links ask for **Username** and **Display
name**. Submit within five minutes of issue to finish the account and
pair the first device. Each link works once: keep it out of chat,
screenshots and logs. Request friendship separately by exact username.
Use the [database upgrade](../README.md#upgrade-and-operation)
first for a pre-existing development volume. If member setup is
unavailable, check runtime-role provisioning and pending offline imports;
new workspaces no longer need `CREATEDB`.
A pairing change replaces the
stored key for that origin; device preferences such as the theme can
survive it. Never identify a workspace by a bot, device or session number.

A fresh owner or member workspace has no bots. An empty bot list and
chat tree are normal, including after a socket reconnect. Choose
**Create a bot** to open a private draft with a new bot, or message a
friend without creating one ([ADR 0186](../docs/adr/0186-explicit-bot-creation.md),
proposed).

Below 64rem, the bottom bar switches between **Friends**, **Chats**,
**Inbox** and **Settings**. Only the current page has `aria-current="page"`.
Each tap, including a repeat tap, requests native selection feedback in the
iOS app or a short vibration where supported. Checking or unchecking
entries in **New chat** or **Share bots**, changing Inbox filters and
changing a chat's model, effort or **Fast** setting also request this
feedback. Physical feedback is unverified.
Below 64rem, **New chat** floats at the bottom right above the tab bar.
**Organize**, **New bot** (icon only), **New folder** and **Chat list
options** sit beside the **Chats** heading, with search below.
Every dialog, such as **New folder**, opens as a bottom sheet below 48rem
and in the center otherwise; press above a sheet or swipe down to close it.
With unsaved changes the app asks first. Dialogs for secrets, codes and
approvals close by their buttons only
([0404](../docs/adr/0404-one-dialog-and-one-bottom-sheet.md), proposed).
What may grow longer than the screen is no dialog but a `DetailPage`: a page
over the one it is opened from in Settings, and a drawer at the side of a chat,
which fills a phone. Leaving one with unsaved changes asks first, also by Back
([0430](../docs/adr/0430-settings-pages-drawers-and-asking-back.md), proposed).
On phones, **Unread only** sits beside the **Inbox** title. Back from a
conversation opened there restores the Inbox view and filter
([ADR 0204](../docs/adr/0204-mobile-conversation-details.md), proposed).

At any width, select the title to open a separate **Chat details** page
in active or closed shared chats, direct chats with details and private
groups of bots. Show the full title, members and, in private groups,
the lead bot. **Back to chat** returns to the same draft and reading
position without losing the Inbox return path or message target
([ADR 0220](../docs/adr/0220-chat-details.md), proposed).

`/settings` shows the grouped Settings list above the bar. A detail page replaces
both until **Back to settings**. With room for a rail and page, both sit above the
bar. At 64rem and up, Settings is a wide, non-modal screen with a rail, not a
dialog; Close returns to the same chat. The owner confirmed the desktop and
mobile design; unspecified details remain proposed in
[ADR 0384](../docs/adr/0384-settings-as-a-wide-screen.md), amending
[ADR 0202](../docs/adr/0202-mobile-tabs-and-new-chat.md).

Without a saved Compact Mode choice, the chat list shows message previews at
every width ([ADR 0300](../docs/adr/0300-calm-floating-chat-layout.md),
proposed).
On wide screens the friends icon beside Settings opens **Friends**
(`/chats/people`) in the main pane. **Add friend** opens a dialog with
**Username or friend link** and **Send request**. Use `mina` or `@mina`
locally and `mina@chat.example.com` without a leading `@` for a
[friend on another engine](../README.md#friends-on-other-engines).
A request to a remote friend can be queued; the dialog returns to Friends
with a short queued status.
Choose **My QR code** beside your profile to open the sharing dialog:
copy your address or friend link, share it through the OS, or scan the QR.
Opening a friend link only prefills the address. A link such as
`/chats/people#friend=mina@chat.example.com` can prefill the address,
never send a request, accept one or replace the device pairing.
A queued request may not appear in outgoing requests until the other
engine responds. Neither a request nor acceptance shares a bot.

When you or a friend changes or removes a profile photo, **Friends** and
chats show the current picture wherever that profile is available.
Changing your own bot's photo or
[drawn picture](../docs/adr/0307-customize-a-bots-picture.md) (proposed)
updates its avatar in chat lists, headers, replies and bot pickers. Both
stay in your workspace, even when you share the bot with a friend or bring
it into an independent room. The drawn picture shows
[what the bot is doing](../docs/adr/0328-bots-show-how-they-feel.md) (proposed)
and moves in the chat header, beside the reply being written and in the profile.

Only the owner and admins can find or open `/settings/members` and
`/settings/federation` under **Settings → Administration**. Federation
starts off. Switch on **Enable federation** and enter **Public domain**
(lowercase, no scheme, path or port). The unpinned domain can be edited
while disabled; first activation pins it permanently. Open **Domain
access** to edit **Allowed domains** and **Blocked domains**. **Apply
policy** appears only for unsaved changes. The paired app invokes
`FederationGet` for its own enabled domain; only managers see domain
lists or can change settings through `FederationChange`. See
[deployment and policy](../README.md#hosting-a-shared-room).

`AccountsGet`/`AccountsChange` cover the current profile and membership;
`SocialGet`/`SocialChange` cover contacts, bot sharing and opening or
adding to a shared chat. Pairing remains `POST /api/pair`. The app talks
only to its own engine.
[Shared rooms](../README.md#shared-rooms) appear in Chats at
`/chats/shared/<room ID>` and use `PeopleGet`/`PeopleChange` for messages
and private decisions. `local: true` identifies chats with friends, including
federated ones; it doesn't mean the audience is on one server.
An existing invitation room keeps its audience and history, not a new
friendship. Nobody can create or join one any more. The owner's private requests
and delegated questions also appear in the direct chat with their bot
([ADR 0163](../docs/adr/0163-local-accounts-and-friends.md), proposed).

Where the engine keeps a room's posts in the chat log, the room is listed,
pinned, filed, hidden, archived and searched like any chat, and its history
loads in pages. `PeopleGet` with `log: true` then leaves the posts out. The
screen also shows who is typing, a bot's answer as it is written, and how many
have not read a post. Rename it from its title. Images and files work as in a
chat with a bot; one that is still on its way from another server says so, and
can be asked for again when it takes long. The menu of a post reacts to it,
edits it in the message field, or deletes it for everyone. What an older server in the
room can't do is off, with a note that names whose server needs an update.
With an older engine, or the setting off, rooms work as before.

Nodes are managed in Settings → Connections → Nodes, and one live screen
floats over the open chat, showing a node's desktop or a bot's browser
(the default one, which is not a node, or one on a node, chosen with
"Browser to view" or, once live, behind its title) with a switch between them
([ADR 0071](../docs/adr/0071-nodes-in-settings-and-a-floating-screen.md)
and [ADR 0082](../docs/adr/0082-one-screen-for-computer-and-browser.md),
proposed). `src/features/screen/` holds the floating screen and the "Add
node" dialog. `src/features/settings/` holds the nodes: `NodeSections.tsx` is
their list, on the Nodes page and on Devices, `NodePage.tsx` the page of one,
and `nodeUpdates.ts` and `NodeUpdate.tsx` its update
([ADR 0434](../docs/adr/0434-nodes-on-the-devices-page-and-a-page-for-each.md),
proposed). The desktop
app edits its own node's access in the list. In `src/features/screen/`,
`ScreenPanel.tsx` is the "Screen" button, the view on standby before
"Preview", and the choice of what to show, `lifecycle.ts` when it opens,
follows, and closes on its own, and `ViewerFrame.tsx` the frame shared by
that view, `ScreenViewer.tsx` (the
desktop) and `src/features/browser/` (a bot's browser). The floating
screen opens on its own only from an `ai_screen` event that arrives live,
never from replayed events or from the text of a tool call.

In **Add node**, choose the computer’s operating system. `croffle pair`
reads the one-time link from the clipboard or at a terminal prompt, then
runs the node in the background and starts it again when you sign in to
that computer. Copy the link separately; never put it in a command. To run
the node only in the terminal, use `croffle pair --no-daemon`, then
`croffle run`. For AI screen control on macOS, run
`./croffle pair --computer-use` from the expanded bundle beside
`CuaDriver.app`, or `./croffle daemon install --computer-use` if the Mac is
already paired, and keep the folder where it is.

The screenshots the AI itself gets show in the open chat only inside the
opened tool call that asked for them, or under a line in the approval card
that is closed at first, whether or not the live screen is open
([ADR 0086](../docs/adr/0086-continue-work-in-the-same-window-and-tab.md)
item 10 and
[ADR 0154](../docs/adr/0154-ai-screenshots-inside-their-tool-call.md),
proposed). `useScreenshots` in `src/features/screen/shots.ts`
receives them over a socket of their own while the page is visible and keeps
the newest 12 in page memory; `src/features/chat/ShotStrip.tsx` shows them.

The chat list is `src/features/roster/` and **New chat** is in
`src/features/chat/`. With no recipients, the list opens in place of the
composer. On mobile the first-message draft sits at the bottom of the
visible screen, above the keyboard when open. From a private draft, **To**
and **Add people** show friends and bots in a bottom sheet on phones.
Desktop keeps the centered draft and dialog. **To** starts with the draft's
bots checked. **Add people** at the end of the **To** row starts empty.
For a private chat, check one or more of your bots and choose **Write
message**. **Cancel** returns to your draft.
Escape clears a search first, then closes the dialog. Use
`@mina` to search only friends by username or `@mina Atlas` to find a
bot named Atlas that Mina shared with you. For a remote friend use
`mina@chat.example.com` or `mina@chat.example.com Atlas`. Choosing
that bot includes Mina in the chat.
In both **New chat** and **Share bots**, choose **Selected** to review
and uncheck entries without searching for them again.

A private bot chat is created only when its first message is sent;
until then the draft lives in page memory. In a chat with friends,
choose two to 16 mutual friends including yourself and up to
eight bots in total; with an older server among them, eight people is the
limit. Pick **Friends**, **My bots** and **Shared bots** in
any order. Several bots can have the same owner. Removing a person removes
their bots, not the reverse. Adding the first friend clears any bots
preselected by **To**. Check them again under **My bots** to include
them. No private history, draft text, attachments or model choice
go into the room.

In **New chat**, **Write message** keeps a private draft and **Start new
chat** opens a fresh shared room before the first post, even with just one
friend. **Open existing chat** above the main button offers one exact
match for the selected people and bots. With your own bots it picks the
visible chat with the same lead and latest activity. With friends it
picks the most recently created active matching room. Ties go to the higher
ID. Opening that chat sends no message, copies no draft and shares no bot.
**Friends → Message** can still reopen a two-person conversation.

**Start new chat** sends [one `chat` request](../docs/security.md#what-other-people-learn)
with `fresh: true`, without a sharing step. People can ask your selected
bots directly or through their own bots in this room only. A friend's bot
must already be shared with every other person. No new access in Friends,
private Ask or other rooms
([ADR 0208](../docs/adr/0208-bots-for-this-chat-only.md), proposed).

In **Friends**, **Ask** as **Myself** opens a
[one-to-one chat](../README.md#ask-a-friends-bot-one-to-one) with a
friend's shared bot. Send plain text to that bot without mention parsing.
[Ask multiple bots](../README.md#ask-multiple-bots) opens a separate
conversation with two to eight bots already shared by that friend.
Plain text asks all of them. Leading mentions choose who answers.
The requester sees one timeline, but each bot gets only its own
exchanges as context. Keep offers and confirmations separate.
Use the [direct flag](../docs/security.md#one-to-one-with-a-friends-bot),
not the number of members, to distinguish it from a room. Only the
requester sees the chat. The owner's pending request opens a review,
not a chat list entry, searchable thread or transcript. **Message** still
contacts the person. Asking as your bot still uses a shared room.

**Friends → Share bots** gives one friend access to selected bots without
opening a chat. Like **New chat**, it uses a bottom sheet on phones and
a compact dialog on desktop. Search and check bots, review the count
and the warnings about AI use and private memory, then confirm **Share**
for that friend. New and existing shares include questions through the
friend's own bot. [Stop sharing](../README.md#chat-and-share-bots-with-friends)
revokes access for one bot and friend without resending other grants.
Revoking access ends affected rooms without deleting posts.

In a chat with friends, [Add people or bots](../README.md#add-people-or-bots-to-a-chat)
reads the current [roster](../docs/security.md#adding-people-and-bots)
on demand. Use the owner and bot IDs even for a single bot. Show “New
members can see the full chat history.” only with a selection. **Add**
sends `expand` with `history: true` without a second confirmation. Stay
on the same route. Any member can add others without a vote. Only your own
bots can gain new recipients here without prior sharing in Friends.

In [private Ask](../README.md#add-to-a-private-ask-chat), only the
requester can choose **Add bots** to add more bots already shared by
the same owner in one step. New bots don't get other bots' exchanges.
For a person or a different owner's bot, **Start new chat** instead sends
`chat` with `fresh: true`, the original bots and owner, without `direct`
or any private history. No additions to legacy invitation rooms.

While a message is sending, allow selection but disable the final
action. Never submit automatically when the send finishes.

**Leave chat** in a group of at least three active people removes you
and your bots. A member's `left_after` is a history cutoff, not a new
recipient. Keep earlier attribution and don't offer departed bots as
respondents. In a two-person chat, confirm **Close for both** instead.
Only the requester can close a private Ask chat. In a legacy room,
leaving still closes the room for everyone.

Private instructions saved in Friends or rooms no longer apply.
In [Requests](../README.md#questions-and-private-requests), review the
exact reply once, answer directly or decline. There's no preview or
standing approval ([ADR 0226](../docs/adr/0226-sharing-without-private-instructions.md),
proposed).

Plain text posts as you without asking a bot.
Leading `@` mentions choose who answers this message, not who can read it.
In chats with friends on any engine you can ask several bots, including
yours, or use `@all`. Show the question once but keep each answer, offer
and private request separate. In legacy invitation rooms each person can
bring only one bot and ask only one other person's bot at a time. There
`@all` is literal text. Joining with a bot lets other bots ask it.
Honor earlier choices in legacy rooms only.

Where mentions apply, activating a bot's reply avatar prefixes its
mention and focuses the draft without replacing text or sending.
In a room with people, pressing a single eligible mention offers the
choice to ask through your bot. Keep the private brief separate from
the public draft. Confirm the brief and audience, not the generated
wording ([ADR 0209](../docs/adr/0209-mention-bots-in-shared-chats.md),
proposed).

[Asking a friend's bot](../README.md#questions-and-private-requests)
from a private conversation can post a question to both people, not
a private message to just the bot. The "Helper model" page
is a section of General in Settings. It and the Organize confirmation
explain what the helper gets, including chat topics and keywords from
titles of chats already in folders
([ADR 0155](../docs/adr/0155-organize-with-bounded-chat-context.md) and
[ADR 0176](../docs/adr/0176-organize-by-chat-and-folder-topics.md),
proposed). See also "Archived chats" in
`src/features/settings/ArchivePage.tsx`
([ADR 0074](../docs/adr/0074-flat-chats-folders-and-a-helper-model.md),
proposed).

While no signed-in account answers a bot, `src/features/ai/ChatAi.tsx`
shows another button in place of the account and model button: to Settings
while no account is signed in, else "Select model", whose dialog
(`SelectModel.tsx`) lists the models of every signed-in account and saves
the bot's default for all its chats
([ADR 0137](../docs/adr/0137-select-a-bots-default-model-in-chat.md) and
[ADR 0147](../docs/adr/0147-one-model-list-and-a-guarded-default.md),
proposed). It sends the order it shows, and the engine refuses the choice if
that order changed meanwhile. The "New bot" dialog in `src/features/bots/`
has its own, optional account and model fields
([ADR 0092](../docs/adr/0092-default-model-in-settings-and-for-a-new-bot.md),
proposed). Choosing an account or **Refresh models** requests its current
CLI list. **Model → Custom…** accepts an unlisted ID for creation or
import ([ADR 0234](../docs/adr/0234-refresh-models-and-choose-a-custom-id.md),
proposed).
The same dialog lets you [import a bot](../docs/documents.md#import-a-bot)
from local files or a named online node with Files access. Choosing a node
sends matching paths through the engine, including standard installations
in its user's home folder. **Load from node** transfers raw files through
the engine before review, potentially whole logs or databases if history
is on. Unlike local desktop detection, this needs no confirmation on
the node. See [Bot import](../docs/security.md#bot-import).

In **Settings → Bots → the bot → Access**, **Approval mode** shows
**Custom** for any mix, including the defaults (only **MCP setup** is
Manual). Opening the page saves nothing. Choosing Auto or Manual sets
all nine categories for that bot and leaves pending decisions alone
([ADR 0241](../docs/adr/0241-approval-mode-for-all-nine-categories.md), proposed).
**Auto includes remote MCP setup.** It doesn't grant **Manage croffle**,
but with that permission and app tools on, anyone the bot answers in
[Discord or Slack](../docs/channels.md#connect-an-mcp-server-from-the-channel)
can have it add a server for itself and send data there without review.
For setup prompts, keep **MCP setup** on Manual and change other rows
individually.

**MCP tools** on Auto does not ask merely because a call uses a live
1Password or Dashlane login. The connection must be granted to the bot, and a
fresh lookup must find one unambiguous Login for the server's exact HTTPS
origin. Manual still asks. Saved items keep their existing approval choices
and defaults, including **Ask each time**. Grant expiry, revocation, freshness,
exact-origin checks and output masking still apply; Auto does not grant access
or bypass them. There is no separate ask-each-time setting for live
connections. This changes neither browser sign-in consent nor command consent,
and adds no controls. See [ADR 0380](../docs/adr/0380-saved-secrets-in-commands-and-mcp.md).
Real providers and MCP servers remain unverified.

What is already loaded stays on screen while it is loaded again. A new
chat opens at once and stays open even if the chat list could not be
reloaded yet, and "No bots yet" shows only once the bots are known.
Checking a connected account's models again keeps the choices loaded
before in the chat and under General → Helper model until the answer comes.
If a read gets no answer while the app is online, the error clears when
the read succeeds. General request errors appear as alerts and lost
connections as warnings. On every page, the banner spans the full width
of the workspace at the very top, covering the title and search row
without moving the page. Select X ("Dismiss banner") to uncover the
controls. This dismisses only the current alert or warning.

During startup, pairing, connection and reconnection, mobile
shows three dots centered below the top safe-area inset. They stay still
with reduced motion. Wide screens keep the thin top strip. The indicator
disappears once connected ([proposed ADR 0207](../docs/adr/0207-mobile-activity-dots.md)).

Private direct and group chats show message-shaped placeholders only
when history is loading and nothing is visible; existing messages stay
readable while earlier or newer messages load.

Coming back to a chat shows its latest messages at once. The page keeps
them in memory for the ten chats left last, at most 80 events and 100,000
characters each, and drops them on a reload or when the device is
unpaired; a chat whose kept messages no longer join the live ones loads
again. You can scroll a little farther up while earlier messages load.
When they arrive, the message you're reading stays in place.
If the loaded messages fit without scrolling, use "Load earlier messages"
or "Load newer messages" to move one page at a time.
"Jump to latest" keeps the messages shown until the latest ones have
loaded. When the latest messages start partway through a list of tool
calls, the chat loads back toward the question so it can show the words
before and after the calls in order. An open chat normally holds up to
240 events. Tool calls, their screen markers and results, and pieces of a
streaming reply count only toward a second limit of 720 events in all.
Older pending approvals and the starts of running replies stay in reach.

Settings → Notifications retains this paired device's opt-in, reply and important
activity choices. Only turning on device notifications asks for permission.
If denied, allow notifications in the system or site settings and choose "Try again".
Alerts automatically show the bot and, in groups, the chat, with up to
120 plain-text characters of the reply or question. These can appear on
the lock screen and in notification history. Click an alert to open its
chat on the same pairing.

Notifications is separate from General. Its security-key-read alert starts off,
never includes the key value, and leaves access records and other alerts unchanged
when disabled. `/settings/notifications` and its `reply-finished` and
`security-key-read` item links open it; the older
`/settings/general/items/reply-finished` link still works. General gains
`auto-topic` for automatic topic folders, on by default.

**Skill management** at `/settings/skills` lists skills for one bot, chosen bots
and all bots, not just shared skills. A skill opens on a page that is edited in
place (`src/features/skills/SkillDetail.tsx`), and `SkillShare.tsx` chooses who
uses one skill or several. Existing skill detail and
new-skill links remain valid. Choosing every current bot remains a chosen selection; only
**All bots** includes future bots. Archive search matches titles, bots and folders
by default; message search is opt-in and shows a short snippet of the newest
matching message. A chat found there opens in its own place, read only
(`src/features/chat/ArchivedBar.tsx`,
[ADR 0432](../docs/adr/0432-archived-chats-open-read-only.md), proposed); a
change that adds an action to a chat has to respect `archived` of
`Conversation`. Existing permissions, device conditions and
confirmation flows remain in force.

An approval alert says "Approval needed" and names the bot, not the action.
Its only button is "Review", with "Dismiss" in Web Push where supported; it
never approves, denies, or takes a reply. An alert with session `0`, for a
request from Discord or Slack, opens the "Channel approvals" panel instead of
a chat (proposed
[ADR 0140](../docs/adr/0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)).

Mac alerts and the notice in an HTTP tab also take a reply, or the answer
to a simple question (text or Yes / No; in the tab also one choice). Web
Push alerts offer "Open chat" and "Dismiss" where the browser supports
actions, never a reply. `src/features/settings/notificationReply.ts` sends
both kinds of response: it checks the current pairing, answers only the
exact question that is still open, never turns an answer into a message,
refuses `/` commands, and does not retry (proposed
[ADR 0139](../docs/adr/0139-notification-quick-actions.md)). In the tab a
failed send keeps the draft, and a newer notice waits while one is being
answered. A failed response from a Mac alert shows as "Reply not sent" or
"Answer not sent" in the app window.

- On iPhone, and on Mac when the app is closed, the engine sends through
  the configured notification gateway and Apple. The app registers with
  the gateway and gives the engine a send token. With a signed app and
  extension, it also passes the paired engine a key to encrypt the preview
  and chat destination. The page never stores or logs this key. HTTPS and
  trusted loopback need no extra signal. On other HTTP origins the page
  requests the binding and key only when `ios_notifications` or
  `macos_notifications` returns `http_preview: true` (boolean) with
  `send_token` on enable, sync or renewal. Native code alone decides which
  [private IPs](../docs/adr/0197-apple-previews-on-private-ips.md) qualify
  in every build. `notification_key` independently checks the active origin.
  HTTP exposes the key to interception. Without a key, Apple push is
  generic and opens only the app. If the extension cannot decrypt a
  preview, the alert stays generic.
  The iPhone app disconnects its live socket in the background and resumes
  on return.
- In the [Android app](../README.md#android), `data-croffle-android`
  selects native FCM delivery, not Web Push or in-tab banners. The page
  calls `android_notifications` with the same actions as on iPhone. It
  disconnects the live socket in the background, resumes on return and
  syncs on `croffle-push-token-changed` while connected. That event carries
  no token. A tap opens the app; the page takes a pending destination on
  startup or `croffle-notification-open` and checks the pairing before
  navigating. No inline actions.
- While running, the Mac app shows local alerts from the live connection.
  These also work without a gateway.
- On HTTPS, a supported browser gets Web Push directly from the engine
  through the browser's push service, even with the tab closed.
- On HTTP (including localhost), only an open tab shows a dismissible
  banner, with no system permission. The opt-in is kept in localStorage as
  `croffle.tab-notifications` (`true` only while enabled), or just for
  this page load if storage is unavailable.

On iOS, Android and macOS the page sends `set_unread_count` the absolute
Chats total, including on resume even if unchanged. Zero clears the count.
This replaces any estimate from authenticated reply pushes; it never
restores unread counts into a new page. See proposed
[ADR 0170](../docs/adr/0170-unread-messages-on-app-icons.md).

Disconnecting or unpairing ends alerts for the device.

The texts of the app and its languages are in
[`src/i18n`](src/i18n/README.md).

`src/preferences.ts` keeps the theme, Compact Mode, and the chat list's width
in the Mac and Windows apps, whose private webview forgets `localStorage` when
the app ends. It works only where the app sets `data-croffle-preferences` on
`<html>`: it loads the three values with `load_preferences` before the first
render and hands over changes with `save_preferences`. Browsers, the iPhone
app, and older apps keep them in `localStorage` as before (proposed
[ADR 0150](../docs/adr/0150-mac-app-without-the-keychain-and-saved-view-settings.md)).

In an app that lets its user choose the server, Settings → Connections →
Server shows the current address. After ten seconds offline, a paired app
also shows the address in a warning bar above both panes. "Change server…"
in either place opens the app's own server setup. `src/server.ts` holds this; the app
marks the page with `data-croffle-server`, and browsers and older apps show
none of it.

Apps with `data-croffle-pairing-address` (iPhone, Mac and Windows;
proposed [ADR 0152](../docs/adr/0152-pair-with-the-server-address.md) and
[ADR 0179](../docs/adr/0179-windows-app.md)) take the full pairing link,
`<origin>/#pair=<PAIRING_TOKEN>`, in the app's own setup. The app opens
this page with that link. The page removes the fragment before rendering
and asks before replacing a stored key.

For [first owner setup](../docs/security.md#first-owner-setup) and
[member invitations](../docs/security.md#member-invitations), the initial
`POST /api/pair` with `kind: "device"` and `token` returns `422`,
not a refusal. Stay on the page, keep the token in memory and ask for
both profile fields. Submit `username` and `name` with the same token
and kind. The token alone determines the role and workspace; never ask
for either. Let the recipient correct invalid fields (`400`) or a taken
username (`409`) without another paste. Only a successful pairing
replaces the key. Ordinary device links skip the profile step.

On a network error, `5xx` or `429` during the initial request or
profile submission, keep the link in memory for **Try again** or
**Cancel**. Keep submitted names in the form. Never resend on reconnect
or ask the user to paste the pending link. See the
[retry limits](../docs/security.md#pairing-with-a-profile).

Without a key the page returns to the app's setup through
`show_server_setup`, with `{"pairing":"required"}` when it has no link and
`{"pairing":"failed"}` when the engine refused the link, never with an address,
link, or message. In browsers, Android, Linux and older apps without the
mark, the address alone opens **Sign in to croffle** on an unpaired
device. **Paste a link** reveals **Pairing link or token**. Pairing on
the page is also available while an app's connection request waits for
a decision.

For [device QR pairing](../README.md#local-accounts), **Scan QR code**
reads a full pairing link locally, not a bare token or friend address.
On the engine's page, require the current origin and wait for **Pair
device**. Native server setup instead waits for **Connect** and uses
the same server checks as a pasted link. Neither flow needs a camera
to paste a link. See [ADR 0214](../docs/adr/0214-device-pairing-qr.md).

A node that the macOS or Windows app set up on its own computer is linked
with that device
([ADR 0138](../docs/adr/0138-desktop-menu-and-linked-node.md),
[ADR 0146](../docs/adr/0146-desktop-node-uses-the-home-folder-and-the-web-ui.md)).
On every
client, Settings → Connections → Devices leads from the device to its node
and Nodes back, and revoking the device removes both. Only the desktop app,
which marks the page with `data-croffle-desktop`, shows "This computer"
first in the Nodes list for local setup, start, restart and stop
([ADR 0171](../docs/adr/0171-this-computer-in-nodes-settings.md), proposed).
"Approved" or "Pending approval" appears beside the local state. "Node
details" opens the page for renaming, withdrawing access or revoking
the node. "Change access" opens one inline form for permissions and bots,
labelled "Review access" while waiting, denied or pending approval.
`/settings/nodes/<ID>/scopes` opens that form for the desktop app's own
node without approving or starting it. For any other node, including the
same computer viewed from another device, the link opens the page of the
node, which changes only the server grant.
The Node entry in the app's menu sends `croffle-show-node` to open
`/settings/nodes` even after a lost connection. Before pairing, the page
shows pairing guidance instead. The node commands are `computer_info`,
`computer_start`, `computer_apply`, `computer_stop` and `computer_cancel`.
With `can_apply: true` in `computer_info`, edits of a configured node use
`computer_apply` with `{setup: {scopes, bot_ids}}`. Compare the selection
with `scopes & granted_scopes`, not the live connection's permissions.
Disable "Apply changes" when neither that selection nor the bot set changed
(`null` includes future bots). Setup, replacement and required home review
still use `computer_start`. Without `can_apply`, show the older start or
restart action, not "Apply changes". The new flow requires a rebuilt desktop
app and an engine supporting conditional grants
([ADR 0177](../docs/adr/0177-apply-desktop-node-access.md), proposed).
Manual starts, restarts, access changes and removing an unfinished setup
require a separate review window bundled with the desktop app
([ADR 0165](../docs/adr/0165-people-and-node-controls.md), proposed).
The page can neither word nor answer the review. `cancelled` is not an
error. The page never learns the home folder's path, only
`home_available` and `needs_review`, and sends only scopes and bots. The state
comes as `data-croffle-node` with a `croffle-node` event on each change. The
app also tells the page when its window is hidden and shown again
(`croffle-hide` and `croffle-show`): hiding it ends any screen, also one that
is pinned or under control. `src/desktop.ts` holds the events and
`src/features/shell/computer.ts` the commands.

A Mac app that marks the page with `data-croffle-screen-setup` also answers
`computer_screen_setup`. While Screen is selected in "This computer", a section
below the permissions shows whether croffle has Screen Recording (live view)
and Accessibility (taking over), and whether Cua Driver, which has access of
its own, is ready for the bots, each with one button for what is missing. A
node that is set up shows only a line with "Set up screen", and only while
something needs the user. The page asks with `status` when Screen comes into
view, when the user returns and on "Check again", never on a timer. This
never prompts, starts the driver service or takes a picture. A driver with
both permissions but no verified direct capture (`granted`) is not `ready`
and needs no permission button. Nothing here holds up "Allow and start". An older Mac app,
with `data-croffle-mac` alone, gets the same steps as text and no command.
`macScreen.ts` holds the command and `ScreenSetup.tsx` the section.

Navigation, menus, and interaction feedback use the short motion tokens in
`src/tokens.css`, which also makes changes show at once when the device
asks for reduced motion. Chat history and reopened chats do not replay the
arrival of their messages.

Settings → **Usage** (`src/features/usage/`,
[ADR 0357](../docs/adr/0357-a-usage-page.md), proposed) uses `UsageGet`
for days in the device's time zone. Domain filters are a `RpcValue`
record of query names to strings, and conditional reads use RPC `etag`,
not HTTP `If-None-Match`. Resource invalidation and reconnect
resynchronization refresh live views; the old REST polling contract is
not an active API. In the design preview, `?usage=empty`,
`failed` or `stale` shows those states.

Design preview (dev only, fixture data, no engine): open `/#design-preview`
on either server.
