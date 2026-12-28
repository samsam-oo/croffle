# 0026 — Settings window, page structure, and autosave

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Proposed [0202](0202-mobile-tabs-and-new-chat.md) replaces the dialog
  below 64rem with a Settings tab, keeping the same pages and autosave.
- Builds on: [0013](0013-design-system.md) (tokens and lint) and
  [0024](0024-tonal-chat-app-design.md) (tonal surfaces); neither is
  changed. Amends, in part, the Settings wording of
  [0025](0025-m7-ai-sign-in-from-chat.md) item 5: the full AI manager is
  now two Settings pages, "Bot AI" and "AI Accounts".
- Amended in part by: [0053](0053-approval-settings-per-bot.md)
  (proposed): the page "Bot AI" of item 1 is now "Bot settings", a list
  of bots whose pages hold "Model order" and "Approvals", saved as in
  item 6. The rest of this ADR stands.
- Amended in part by: [0056](0056-bots-in-the-settings-sidebar.md)
  (proposed): the side rail and phone page list of item 1 gain one
  nested branch, the bots under "Bot settings". The rest of this ADR
  stands.
- Amended in part by: [0057](0057-archived-chats-in-settings.md)
  (proposed): the General group of item 1 gains "Archived chats", a
  nested branch with one entry per bot and "Group chats" listing
  archived chats and folders to restore. The rest of this ADR stands.
- Amended in part by: [0061](0061-archived-chats-in-bot-settings.md)
  (proposed): that "Archived chats" entry leaves General again; archived
  chats are a section of each bot's page and of a "Group chats" entry
  under "Bot settings". The rest of this ADR stands.
- Amended in part by:
  [0071](0071-nodes-in-settings-and-a-floating-screen.md) (proposed):
  the Connections group of item 1 gains "Nodes", which answers the open
  question of where nodes go, and a badge on the Settings control opens
  that page while a node waits for approval. The rest of this ADR
  stands.
- Amended in part by:
  [0074](0074-flat-chats-folders-and-a-helper-model.md) (proposed):
  item 1 gains a last group, "Other", with "Helper model" and "Archived
  chats", which leaves "Bot settings". The rest of this ADR stands.
- Amended in part by:
  [0076](0076-channel-connections-owned-by-one-bot.md) (proposed): the
  Connections group of item 1 gains "Channels", which answers the open
  question of where channels go. The rest of this ADR stands.
- Amended in part by: [0105](0105-custom-select-menus.md) (proposed):
  `SettingsSelect` in item 2 is no longer a native select but opens
  croffle's own menu. The rest of this ADR stands.
- Amended in part by:
  [0107](0107-phone-notifications-without-an-account.md) (proposed): in
  item 1 the General group gains "Notifications" and Connections loses
  "OLLO"; the search in item 4 follows. The rest of this ADR stands.
- Amended in part by:
  [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md) (proposed):
  the Connections group of item 1 gains "Server", in the iPhone and Mac app
  only. The rest of this ADR stands.
- Amended in part by:
  [0268](0268-smooth-following-pane-slides-and-exits.md) (proposed): in
  item 3 the window also has an exit, except on pages with secrets; in
  item 4 a search result also waits for sections that load above it; in
  item 5 a phone page slides over the list. The rest of this ADR stands.
- Note: on 2026-12-20 the project owner directed (summarized;
  owner-directed, not drafted defaults):
  - a more refined, more detailed Settings: a larger dialog laid out like
    macOS System Settings, with sections on the left and their settings on
    the right, and the layout standardized for every Settings page
    (items 1 and 2);
  - the assistant's proposal for that layout approved for implementation
    ("go ahead"), and then, as a change to it, no "Discard" and "Save"
    pair (item 6);
  - lint rules that hold the standard where lint can (item 7).
- Note (2026-12-20, later): at the user's request the Devices shortcut
  at the foot of the left pane was removed as redundant, so item 1's
  "Devices stay reachable directly from the app" no longer holds: the
  paired devices are reached through Settings → Devices only. The theme
  switch stays beside Settings. The text below is unchanged.
- These directions do not accept this ADR as a whole. The section list,
  metrics, search, phone layout, autosave details, and the exact lint
  rules are implementation defaults drafted for this change.

## Context

Settings was one narrow dialog that stacked usage reports, the AI manager
(per-bot choice and accounts), and the OLLO login in one scrolling column,
with its own headings and an explicit "Save AI choice" and "Discard
changes" pair for the per-bot choice. The theme switch and the device list
lived only outside Settings. Each new setting would make that column
longer, and nothing kept the pages alike.

## Decision

1. **Settings window (owner-directed).** "Settings" opens one large dialog
   (accessible name "Settings") with a navigation rail on the left and the
   selected page on the right, separated by tone, not lines
   ([0024](0024-tonal-chat-app-design.md)). The rail holds the title, a
   search field, and the pages in groups, each with a monochrome Lucide
   icon and, where useful, a count:

   | Group | Page | Contents |
   |---|---|---|
   | General | Appearance | Light or dark theme for this device, with previews. |
   | General | Privacy | Usage and crash reports, for the whole engine. |
   | Intelligence | Bot AI | Per-bot provider, model, and account order. |
   | Intelligence | AI Accounts | Codex and Claude Code accounts: add, sign in, check, rename, remove. |
   | Connections | Devices | Paired devices and revoking them. |
   | Connections | OLLO | The optional OLLO login. |

   Desktop opens on Appearance. There is one "Close" button and no global
   "Save" or "Done". Only implemented settings are listed; there are no
   placeholder pages. The theme switch and Devices stay reachable directly
   from the app as well. An AI sign-in and a device revoke confirmation
   still use a small ordinary dialog (ordinary dialogs keep their sizes);
   removing an account is confirmed inside its row.
2. **One page structure (owner-directed: standardized).** Every page is
   built from shared `ui/` parts only: `SettingsPage` (title, one-line
   description, optional action) contains `SettingsSection`s (optional
   title and note), which contain `SettingsGroup`s of `SettingsRow`s
   (label and optional description on the left, the control on the right)
   or a list of entity rows (an account or device). Controls are the
   shared `Switch`, `SettingsSelect` (a native select), `Input`, `Button`,
   and `Checkbox`. The parts own the header, spacing, and alignment;
   pages pass no classes to them and render no headings of their own.
   Destructive actions alone use the destructive color.
3. **Dedicated metrics (drafted).** The window is 960 × 680 px, at most
   92% of the viewport width and 88% of its height; the rail is 240 px
   (208 px from `md` to `lg`), the window radius 24 px, title bars 48 px,
   page padding 24 px (16 px on phones), 16 px between sections, 8 px
   between groups, group radius 16 px, rows at least 48 px high, and rail
   items 32 px (44 px on touch, 48 px in the phone list).
   The content scrolls on its own, the rail separately, and a page's
   title moves into its toolbar once the page is scrolled. The window,
   rail, and row sizes are outside the generic scales of
   [0013](0013-design-system.md), so they are named utilities in
   `web/src/tokens.css` (`settings-window`, `settings-rail`,
   `settings-rail-compact`, `settings-row`, plus `safe-inset` for the
   phone's safe areas); `settings-row` also sizes custom lists inside a
   group. The generic scales and size rules are not relaxed. Opening
   fades and scales in, page changes fade, and both follow reduced
   motion.
4. **Search (drafted).** "Search settings" in the rail, also focused
   with Ctrl+F or ⌘F anywhere in Settings, matches page and group names,
   setting names, and fixed keywords, never values, codes, or account
   data. Enter opens the first result, and Escape clears a query before
   it closes Settings. A result opens its page, moves focus to the
   setting's first control, and highlights the setting for 1.6 s (a
   still tint under reduced motion), waiting up to 10 s for a page that
   loads its data first. Searchable settings: `theme`, `reports`,
   `provider`, `model`, `order`, `accounts`, `devices`, `ollo`.
5. **Phones (drafted).** Below the `md` breakpoint Settings fills the
   screen and shows the page list first; a page opens in place with
   "Back to settings", which returns focus to the page's entry and the
   list's scroll position.
6. **Saving (owner-directed: no Discard and Save pair; details
   drafted).** Changes apply as they are made:
   - a switch, a theme choice, a select, a ticked account, and a
     reordering are saved at once when the result is valid;
   - a text field (the model, an account's new name) is saved on Enter or
     when focus leaves it, also when Escape closes Settings from inside
     it; Escape in a rename cancels it instead;
   - a failed save is shown with a retry and keeps the entered value; an
     invalid value is explained and never saved;
   - Bot AI saves the bot's whole choice (provider, model, and order),
     one write per bot at a time with later changes folded into one; a
     failure shows once at the top of the page with "Retry". If another
     device changes the model being typed, the typed text is saved only
     with Enter;
   - removing an account and revoking a device still ask for
     confirmation; signing in still uses the sign-in dialog of
     [0025](0025-m7-ai-sign-in-from-chat.md).

   Every save is the same request as before, so each one writes its usual
   `settings_changed` event. The theme stays session-only, the M1 default
   of [0014](0014-m1-workspace-and-tooling.md).
7. **Lint (owner-directed: enforce where lint can; rules drafted).** The
   design-system gate of [0013](0013-design-system.md) gains rules that
   keep Settings pages on the shared parts; see
   [Settings lint](#settings-lint). A violation fails
   `lint:design`, the quality runner, and CI like every other design rule.

## Settings lint

One local rule, `croffle/settings-structure`, checks each feature file
that imports a `Settings*` part from `ui/` on its own (`src/ui/`, which
implements the parts, is exempt):

1. No classes or spread props on the layout parts (`SettingsShell`,
   `SettingsPage`, `SettingsSection`, `SettingsGroup`, `SettingsRow`).
2. They nest as `Dialog` → `SettingsShell` → `SettingsPage` →
   `SettingsSection` → `SettingsGroup` → `SettingsRow` or a custom list,
   with no raw element or bare text directly in a page or section.
3. No raw headings (`<h1>` to `<h6>`, `role="heading"`); the parts
   provide them. Files that use no settings part, such as other dialogs,
   are not affected.

It adds no tokens and relaxes no other rule; the disable budget stays
zero. Its rule tests run in `pnpm test:design`, the rule in
`pnpm lint:design`. It does not follow components across files, so a
helper component inside a page is held only by the general design rules.

## Alternatives considered

- Keep one scrolling Settings dialog: rejected by the owner.
- Explicit "Save changes" and "Discard" for Bot AI, as first proposed:
  rejected by the owner.
- A full-screen settings route instead of a dialog on desktop: not chosen;
  the owner asked for a larger modal over the app.
- Raise the generic size scale to fit the window: not chosen; it would
  allow those sizes everywhere.
- Opening account or device details as further dialogs over Settings: not
  chosen; details stay inside the page.

## Consequences

- Settings now gathers the theme and the device list too, so new settings
  get a page in a group instead of a longer dialog.
- Without a save step, every valid edit is stored and announced at once:
  quick changes to a bot can write several `settings_changed` events
  (changes made while a save runs are folded into one), and an edit that
  is not valid yet is not saved until it is.
- The settings metrics and rules apply only to the shared settings parts
  and Settings pages; other screens keep the generic scales.
- No engine, wire, or API change. The engine-wide meaning of each
  setting is unchanged.

## Open questions

- Whether this ADR is accepted.
- Whether the theme should be remembered per device instead of per
  session.
- Whether a future "Nodes" or "Channels" page belongs under Connections
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
