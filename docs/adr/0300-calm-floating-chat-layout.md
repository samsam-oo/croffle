# 0300 — Calm floating chat layout, pastry avatars and a Korean font

- Status: proposed
- Item 5 amended in part by
  [0377](0377-mentions-anywhere-and-multiline-answers.md) (proposed;
  owner-confirmed draft 08, 2026-12-31): before the first send New chat keeps
  its title and first text line in place as the field grows downward and the
  send button moves down, with a 384px desktop / 352px mobile text-field ceiling
  and earlier text-only scrolling in short space. Existing chat behavior after
  the first send is unchanged. Historical text below is unchanged.
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 (summarized from Korean): the app does not feel
  as premium as a chat app the owner showed. From rendered variants the owner
  chose the floating layout with croffle-shaped avatars, then folders as
  grouped cards rather than a tree with lines, with less space between closed
  folders and a tidier pinned area. The owner then approved a plan that also
  bundles Pretendard for Korean and shows two-line previews by default at
  every width. Later that day: there is no "Chats" section, and chats outside
  folders simply sit between the folders. Folders show only unread messages,
  never how many chats they hold.
- Drafted for this change and not approved individually: everything else below,
  above all the exact tones and sizes, an open top-level folder as a card, and
  that phones keep their structure.
- Supersedes in part (all proposed, their texts unchanged):
  - [0027](0027-conversation-first-workspace.md) items 2, 5 and 6: the brand
    at the top of the rail, the landscape avatars and the tone values;
  - [0040](0040-account-and-model-for-this-chat.md) and
    [0029](0029-per-conversation-model-choice.md) item 3: from 64rem up, the
    choice is in the chat header, not under the message field. The same goes
    for the button that stands there while nothing can answer
    ([0137](0137-select-a-bots-default-model-in-chat.md)) and for the place of
    "Effort for this chat" ([0034](0034-ordered-account-and-model-steps.md)
    item 14);
  - [0103](0103-compact-mode-for-the-chat-list.md) items 1 to 3 and
    [0200](0200-mobile-messenger-navigation.md): Compact Mode is off by default
    at every width, and what a row shows;
  - [0126](0126-chat-list-and-live-viewer-controls.md) items 2 and 3: where the
    list's actions are on wide screens, and the look of folders;
  - [0162](0162-one-frame-around-the-chat-pane.md): the border around the chat.
    Its margins stay;
  - [0182](0182-workspace-navigation.md): the toolbar above both panes and the
    "Recent pages" button.
- Amends in part (all proposed, their texts unchanged):
  - [0013](0013-design-system.md): Pretendard beside Geist in the typography
    row, and a 1px outline around the message field;
  - [0024](0024-tonal-chat-app-design.md): a header that floats over the thread
    (item 1), the values of its tones (item 2), and avatars in the outline of
    their shape (item 4);
  - [0041](0041-chat-markdown-and-formatting.md) item 1: 13px messages from
    64rem up;
  - [0043](0043-resizable-workspace-panes.md) item 3: a default of 17.5rem;
  - [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md), note of
    2026-12-22: no avatar beside replies in a chat with one bot from 64rem up;
  - [0050](0050-white-light-theme.md) items 2, 3, 5 and 6: the light values, no
    avatar paper, and the outline of the message field;
  - [0074](0074-flat-chats-folders-and-a-helper-model.md) item 1: a row begins
    with the bot's name;
  - [0185](0185-chat-search-panel.md): the search panel opens from the rail;
  - [0191](0191-context-compaction-in-direct-chats.md): "Context" beside Send
    from 64rem up.
- Superseded in part by
  [0326](0326-folder-heads-and-a-line-under-pinned.md) (proposed; directed by
  the owner 2026-12-30): a closed folder is the head of its card without the
  fill, with faces, and keeps the card's gap instead of standing in a tight list
  (item 7), and a thin line stands under the pinned chats (item 8). The text
  below is unchanged.
- Amended in part by [0327](0327-the-inbox-beside-the-chat.md) (proposed; chosen
  by the owner 2026-12-30): the Inbox takes the chat list's place in the rail
  instead of a page in the chat pane (item 1).

## Context

Compared side by side with the reference, colors were not the main difference:

- The list put "General", the default title of a bot's first chat, before the
  name that tells chats apart. With previews on, the name was missing
  altogether.
- Everything asked for attention at once: a logo row, a wide search field, two
  large buttons, the header, five icons at the foot, and a model row under the
  message field.
- The avatars had eight scenes in five muted inks, looked alike, and repeated
  beside the messages.
- Details were rough: olive bubbles in dark, messages cut off under the header,
  a border around the chat, and `**` in previews.
- Only Latin letters had a bundled font. Korean fell back to each system's own.

## Decision

"Wide" means from 64rem (`lg`) up.

1. **No bar across the top (owner-chosen layout).** The wide workspace is a
   280px rail (17.5rem, still resizable) and the chat pane, an inset surface a
   tone apart from the rail, with rounded corners and no outline. The rail
   starts with the search field and round **New chat** and **New bot** buttons.
   Its foot has Inbox, Friends and Settings, and at the right **Chat list
   options** with Organize, New folder and Compact Mode. The theme switch and
   Disconnect show while the foot is hovered or has the focus, and always on
   touch screens.
2. **Back and Forward.** A quiet pair at the pane's top left. Pages other than
   chats start below them. In the Mac app the pair stands beside the window
   buttons, in a strip above the rail only, and the pane reaches the window's
   top. Recent pages are in the search panel, which grows from the rail over
   the chat.
3. **A floating header.** The heading is a pill in the middle: avatar, name,
   the chat's title or the group's bots, and what the bot is doing. At the
   right are a pill with the model, effort and Fast mode, then the chat's
   notifications and Screen. The pill names only the model. Which account
   answers is in its tooltip and its list, which hangs from the pill. In a pane
   narrower than 40rem the model pill takes a second line. While nothing can
   answer, the pill holds "Select model" or "Sign in to AI in Settings". A
   private group has no model choice, as before.
4. **The thread.** A column of at most 39rem. It fades out under the header and
   just above the message field, and fades never take a click. The user's
   bubbles are a neutral gray in both themes. Chats between one person and one
   bot have no avatar beside messages. Groups and shared rooms keep a small one.
5. **The message field.** With a mouse, one line of text and its buttons make a
   42px pill that grows with the draft. The "Context" ring is beside Send. In
   New chat, "To" is the heading pill, and the field is in the middle.
6. **Rows of the chat list.** A chat with one bot goes by the bot's name, its
   own title following only if it isn't "General". A group goes by its title,
   then its bots. Previews are on unless Compact Mode is chosen, and without
   the marks of Markdown. A wide list leaves out the time, which stays in the
   row's tooltip and description. A choice already made for Compact Mode is
   kept.
7. **Folders are cards.** An open folder is a card a step lighter than the rail,
   and an open one inside it a second card. Deeper levels indent within that.
   Closed folders and chats form one tight list. Only a card keeps a gap to its
   neighbors. The only number on a folder is its unread messages, as in
   [0169](0169-unread-messages-on-folders.md); with none it shows no number.
8. **One list.** "Pinned" is the only label that is not a folder. Below it, chats
   and folders stand in the order the user gave them. Nothing is regrouped for
   display, and chats outside folders have no heading.
9. **Avatars.** A bot without a photo is a small glossy pastry with a face: 7
   shapes in 8 glazes, both picked from its name, so the same name always gets
   the same one. Each is drawn as one SVG image. Photos stay round.
10. **Korean font.** Pretendard 1.3.9 (OFL-1.1) is bundled for Korean letters
    only, also inside code. Latin stays Geist, and other scripts stay with the
    system. It comes in many small files, of which a page loads those it has
    text for, from the engine and nowhere else. The build puts the OFL-1.1
    texts of Geist, Geist Mono and Pretendard in `web/dist/licenses/`, so they
    are installed with the fonts. The engine serves only `assets/`, not them.
11. **Phones.** Below 64rem the structure stays: the tab bar, the Chats heading
    with its actions, the floating New chat button, the header bar, the avatar
    beside messages, and the model row under the message field. Tones, avatar
    pictures, rows, folder cards and the font change there too.
12. **Shared rooms look the same.** They use the same header, thread and message
    field.

## Alternatives considered

- **Refining the old layout only.** Rendered: name first, calmer spacing and
  colors, fades. The owner chose the floating layout.
- **The floating layout with the landscape avatars.** Rendered. The owner chose
  the pastries.
- **Folders as a tree with thin lines.** Rendered, and recommended to the owner
  because one rule holds at all eight levels. The owner preferred cards.
- **A plain label for an open top-level folder.** Rendered. A chat after the
  folder then looked like part of it, told apart by spacing alone.
- **Each system's own Korean font.** It downloads nothing, but looks different
  on every device.
- **Other Pretendard packages.** One has all of Korean in a single 1.7 MB file,
  the other about 600 kB per weight.
- **Avatars as inline SVG.** Built first. A list of 150 avatars had 12,287
  elements instead of 601 and took about 794 instead of 141 ms to mount
  (Chromium at 4 times CPU throttling).

## Consequences

- **Every bot without a photo gets a new face.** Renaming a bot still changes it.
- **56 looks repeat.** Two bots can share one. The name tells them apart.
- **Previews are visible by default on wide screens too,** to anyone who can see
  the screen. Compact Mode hides them.
- **One step more:** Organize and New folder are behind **Chat list options** on
  wide screens, and Recent pages behind the search field.
- **Download size:** the font adds 86 files with 2.8 MB to the web build and
  about 40 kB of CSS. A sample Korean chat loaded 11 of them, 286 kB. English,
  Japanese and Chinese pages loaded none.
- **Avatars show as bitmaps.** WebKit draws an SVG image anew at every repaint
  around it. Each picture is therefore turned into a PNG of the exact pixels it
  covers, once for all its places; the SVG shows until then, and stays where
  that isn't possible.
- **The avatar colors are in `glazes.json`,** since an image can't read the page's
  tokens. The lint rule against raw colors doesn't cover that file.
- **No engine, wire or API change.**
- **Not verified:** a real iPhone or Android phone, a real Mac window (its window
  buttons and dragging), and Safari or any other WebKit view. Layout, avatars
  and font were looked at in headless Chromium only.

## Open questions

- Whether the drafted details are accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
