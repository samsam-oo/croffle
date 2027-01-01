# 0355 — A menu on every right click, and shortcuts to change

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): a right click
  is to work everywhere, so that the app window's own menu never shows; there
  are to be more keyboard shortcuts, and a setting to change them.
- Drafted for this change and not approved individually: everything else
  below.
- Amends in part [0041](0041-chat-markdown-and-formatting.md) item 6 (a right
  click in the message field shows the menu, with the tools one step further),
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md) item 5
  (the apps keep a fifth value) and
  [0079](0079-browser-for-bots-on-a-node.md) (a viewer in control may right
  click). Their texts are unchanged.
- Amended in part by [0392](0392-zoom-the-desktop-app.md) (proposed, 2026-12-31): fixed zoom keys in the desktop apps.

## Context

Messages and chat rows had a menu of croffle's own. Everywhere else, and on
links, fields and selected text, the browser's or webview's menu showed, with
items that do nothing in an app window. Eleven actions had a shortcut, and
none could be changed.

## Decision

### The menu

1. **One menu, by what is under the pointer**, in this order: selected text
   (copy), link (open, copy address), image (copy, save, open), code block and
   table (copy), then what the message or row itself offers. A field has Cut,
   Copy, Paste and Select all, and the message field also Format. An empty
   place has New chat, Search, Inbox, Settings and the list of shortcuts.
2. **It is always there** with a mouse, the Menu key or Shift+F10. A long press
   opens it on rows, messages, links and pictures; on text and in fields the
   phone's own handles stay.
3. **The browser's menu stays reachable in a browser**, by Shift with a right
   click: for its spell check, translation or developer tools. In the apps it
   never shows, neither while the page loads nor in the server setup. There a
   mouse pastes with the setup's button on Windows and the Edit menu on a Mac;
   a long press in its fields still has the system's Paste.
4. **Paste asks the browser.** Where the page may not read the clipboard (plain
   HTTP, most app windows, a refused permission) the field keeps the focus and
   a short note names the keys that paste. No native command reads the
   clipboard for the page.
5. **Passwords and secret fields** have no Cut or Copy, also while they show.
6. **In control of a screen or browser** the right click goes there.
7. Parts of the app add their own items to the menu (`addMenuActions`,
   `useQuickActions`), so later ones need no menu of their own.

### The shortcuts

8. **More actions**, only such as the app already has: the chats above, below,
   first to ninth and next unread, Inbox, pin, archive, compact list, model,
   screen, stop, copying the last reply, and the list of shortcuts.
9. **Settings → Shortcuts** lists all in groups. Each can get other keys by
   pressing them, none, or its usual ones again; all can be reset at once.
10. **A combination has one meaning.** One in use names its action and moves
    only on request. Combinations that write text, edit, or never reach the
    page are refused with the reason; those that the browser also uses are
    allowed with a note.
11. **Keys go by the letter** that the layout types, else by their place, so they
    work in Hangul input too. While a syllable is composed none acts.
12. **The choice belongs to the device**, as the theme does:
    `croffle.shortcuts` in `localStorage`, and in the apps also `shortcuts` in
    `preferences.json`. The app marks the page (`data-croffle-shortcuts`) if it
    keeps it; an older app is never sent it.
13. **Phones do not show the page** unless a keyboard was used.

## Alternatives considered

- **Only hiding the webview's menu.** Not chosen: then a right click would do
  nothing in most places, and copying from a field needs it.
- **Reading the clipboard through the app.** Not chosen: any script in the page
  could then read it without the user's consent.
- **Command or Ctrl with 1 to 9 for chats.** Not chosen as the usual keys: they
  change tabs in browsers. They can be chosen.
- **Shortcuts kept by the engine.** Not chosen: keyboards and systems differ per
  device.

## Consequences

- Formatting by mouse takes one click more.
- Some usual keys are also a browser's own; the
  page then takes them while the chat is in front.
- Alt with ↑ or ↓ still moves a chat in the list while its row has the focus
  ([0066](0066-one-chats-list-with-group-chats-as-roots.md),
  [0074](0074-flat-chats-folders-and-a-helper-model.md)). A click on a row and
  the shortcuts put the focus elsewhere, so that both rarely meet.
- A right click may open a menu in the bot's Chromium on Linux that its picture
  does not show. It takes no input from the page.
- The image menu cannot save in the app window, which refuses downloads.
- An iPhone opens its own menu on links and pictures outside messages and rows.
- On a Mac, an iPhone, Windows and Linux an older app forgets changed shortcuts
  when it ends.
- After going back to an older app version, that app cannot read settings saved
  with shortcuts: the theme, Compact Mode and the list's width start over.
- A page opened from an older engine in a newer app drops them with its next
  saved choice.
- Not verified in the real apps, nor on a real phone, Mac or Windows PC.

## Open questions

- Whether this ADR is accepted.
- Which shortcuts the owner wants as the usual ones.
