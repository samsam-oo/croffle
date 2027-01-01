# 0384 — Settings as a wide screen

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner-confirmed: the desktop and mobile design, a wide Settings screen rather
  than a modal, closing back to the same chat, keeping an explicit selection of
  all current bots distinct from “All bots”, and archived-message search only
  after opting in, with a short matching snippet.
- Details not specified by the confirmed design remain proposed.
- Amends in part, without rewriting their histories:
  [0026](0026-settings-window-and-autosave.md),
  [0168](0168-settings-navigation.md) and
  [0202](0202-mobile-tabs-and-new-chat.md) for layout and navigation;
  [0057](0057-archived-chats-in-settings.md) and
  [0074](0074-flat-chats-folders-and-a-helper-model.md) for archive details and
  search; [0359](0359-shared-skills.md) for skill management; and
  [0355](0355-a-menu-on-every-right-click-and-shortcuts-to-change.md) for the
  visible shortcut reset.
- 2026-12-31: amended in part by [0393](0393-send-a-real-test-notification.md) (proposed): Notifications sends a real test instead of showing a preview.
- 2026-12-31: amended in part by [0400](0400-choose-the-bot-first-and-quieter-settings.md) (proposed): Bot settings starts with a list of bots instead of keeping recent bots at hand.
- 2027-01-01: amended in part by [0432](0432-archived-chats-open-read-only.md) (proposed): in
  item 6 an archived chat opens read only without being restored; only folders
  and closed chats open their details on a phone.

## Context

Settings grew from a dialog into a collection of pages. Skills and archived
chats need enough room to compare a list and its selected detail. Notifications
were buried in General, and a shared-only skill list did not cover skills used
by one bot or a chosen set of bots.

## Decision

1. **A screen, not a modal.** On wide screens, Settings replaces the chat
   workspace with a navigation rail and a rounded content surface. The header
   carries navigation, the current page and Close. Closing returns to the chat
   the user was in. On phones, keep the Settings tab and grouped page list;
   a page and then its detail replace the list, with a way back at each level.
   Other dialogs, confirmations and sign-in flows keep their existing behavior.
2. **One hierarchy.** Group General, Notifications and Shortcuts together;
   Archived chats and Hidden chats together; Bot settings, Skill management,
   AI Accounts, Usage and Schedules together; then Connections and
   Administration. Keep recent bots readily reachable. Only show pages and
   actions permitted for the account, device and connected app. Reuse the
   shared page headings, tonal groups, rows and controls in both themes.
3. **General and Notifications.** General keeps appearance, language, privacy
   and the helper model. Automatic topic folders for new chats are on by
   default, separate from manually running Organize, and leave chats the user
   moved alone. Notifications is a page of its own, retaining device opt-in,
   permission help and existing alert choices. The security-key-read alert
   starts off; turning it off leaves the access record and other alerts alone.
   The alert never includes the key value.
4. **Skill management, not shared skills only.** Search skills by title, summary,
   content or eligible bot name, for one bot, chosen bots or all bots. A selected
   skill shows its origin, version, activation, content and history, with edit
   and delete actions. Activation and audience are separate controls. “This bot
   only” names the bot. “Chosen bots” keeps that selection even when it contains
   every current bot; only “All bots” includes bots created later. The original
   bot retains access while it exists; if deleted, another owner can be assigned.
   Chosen bots use the same content and activation state. Skills still grant no
   permissions.
5. **Shortcuts.** Keep recording, clearing, conflict handling and reset-all.
   Put Reset visibly beside each changed binding, without reserving an empty
   button space on unchanged rows. Search and a changed-only filter help find
   bindings. Keep the existing hardware-keyboard condition on phones.
6. **Archived chats.** A searchable list and selected detail sit side by side
   where there is room; on a phone, detail replaces the list. Show the available
   bot, folder, dates, message count and restore location. Filter by kind, bot
   and date. Search titles, bots and folders by default. Search message text
   only when the user enables it, and then show a short snippet of the newest
   matching message, not match counts or a transcript. The full private
   conversation still needs restoring before opening. Folders restore without
   separately archived children. Closed shared
   chats offer read-only history, not restoration. Hidden chats remain a
   separate list for work that continues out of sight.
7. **Keep links and saved behavior.** Search still opens and highlights the
   setting; existing bot, page, item and detail links remain valid. In
   particular, `/settings/notifications` opens Notifications, whose item links
   include `reply-finished` and `security-key-read`.
   `/settings/general/items/reply-finished` still reaches the moved setting.
   General gains `auto-topic`. `/settings/skills` now opens Skill management;
   its existing detail and new-skill links remain. Search queries and typed
   values stay out of page addresses. Keep autosave and the confirmations,
   permissions and device conditions of every existing action.

## Alternatives considered

- Keeping the desktop modal: replaced by the owner-confirmed wide screen.
- Treating every current bot selected as “All bots”: rejected; that would
  silently include future bots.
- Searching archived messages by default: rejected; message search is opt-in.

## Consequences

- Settings has more room without changing what an account or device may do.
- The opt-in snippet is a deliberate exception to the earlier rule that no
  archived message text appears before restoration. It does not make the full
  conversation readable there.
- Automatic topic folders, security-key-read alerts, chosen-bot skills and
  archive metadata/search depend on matching engine support. This record
  specifies the UI, not an API, migration or transport contract. Product pages
  must not substitute sample data or simulated success for server behavior.
- Design confirmation is not implementation or verification. No test or device
  verification result is recorded here.

## Open questions

- Whether the owner accepts the details not specified by the pictures or the
  explicit choices above, including exact filter ranges and empty states.
- Engine contracts are recorded separately; confirm their integration before
  describing these additions as available on an older installation.
- See [product status](../../CONTEXT.md#current-status).
