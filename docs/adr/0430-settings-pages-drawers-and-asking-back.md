# 0430 — Settings pages and chat drawers instead of tall dialogs, and how often a bot asks back

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner
- Owner directions, 2027-01-01 (summarized from Korean), with confirmed drafts:
  - The test notification is no lone button. Every notification says what it is,
    and the one for key reads comes last.
  - What Enter and Shift+Enter do belongs with the shortcuts, not in General.
  - "Asking" gets a name that says what it does. Each choice is explained, and
    the remembered answers can be seen and forgotten one by one.
  - A skill opens as a page that can be edited at once, with a Save button.
  - Whatever is tall enough to need scrolling is no dialog: a page in Settings,
    and a drawer at the side when it is opened from a chat.
- Drafted details, not individually owner-approved: which dialogs count as tall
  (the table below), how a page closes and asks, what the drafts do not show, and
  the wording of the hints.
- Amends [0404](0404-one-dialog-and-one-bottom-sheet.md) (tall dialogs, and Back
  with unsaved changes), [0384](0384-settings-as-a-wide-screen.md) (details in
  Settings), [0402](0402-manage-many-skills.md) (a skill's details),
  [0178](0178-question-cards-and-remembered-preferences.md) and
  [0429](0429-individual-remembered-answers.md) (their screens), and
  [0393](0393-send-a-real-test-notification.md) (where the test is).

## Context

Skills, schedules, MCP servers and several forms opened in a dialog over
Settings that scrolled by itself. In a chat, a long log or reply did the same.
Back on a phone dropped what was typed without a question. "Asking" offered
three names and no explanation, and remembered answers could only be forgotten
all at once.

## Decision

1. **A page over the page.** In Settings, details and long forms cover the page
   they are opened from, which keeps its place. They have the same addresses as
   before. A link, a reload and Back work as they did.
2. **The way back** is at the top, named for the page underneath, at every width.
   Closing returns the focus and the scroll position. On a phone a page slides,
   and a swipe from the edge takes it back.
3. **A drawer from a chat.** The same content opened outside Settings is a drawer
   at the right, and fills a phone. Back closes a drawer on a phone and leaves
   the chat open.
4. **Unsaved changes.** The way back, Escape, Back, another entry of the rail,
   the search, and closing Settings ask first whether to discard them. Closing
   the tab asks in the browser's words. Cancel does not ask, as in 0404.
5. **The buttons of a form** stay in sight in a bar at the end of the page. A skill
   shows that bar only once something in it has changed.
6. **A skill** shows its fields ready to edit, with a switch, the bots that use it,
   its earlier versions and "Delete skill" on one page. No choice of scope.
7. **How often it asks back** has three choices, each with what the engine tells the
   bot. Below it are the three newest remembered answers, each with a button that
   forgets it on a second press, "Forget all", and a page with all of them at
   `/settings/bot-settings/<bot>/answers`.
8. **Notifications:** the test is a row with "Send" at its end. Every row has a
   sentence, and "Security · key-read alerts" is the last one.
9. **Shortcuts** start with the keys of the message field. On an iPhone or iPad they
   show ⌘Enter to send and Enter for a new line
   ([0442](0442-new-chat-composer-and-the-phone-keyboard.md)). They cannot be
   changed.

### Every dialog

| Now | What |
| --- | --- |
| A page in Settings | Skill: details, earlier versions, one version, new. Schedule: details, edit, new. MCP server: details, add. Connecting an app, and a connected account on phones. A member's access. Vault: new and edit, also of a provider. Adding a channel. All remembered answers. |
| A drawer | Log of background work. The exact request of an approval on phones. The whole reply of a bot. A question or approval and the ideas in Inbox. Editing a memory. Choosing who joins a chat. Selecting a model. A skill from a bot's profile. |
| Still a dialog: short | Every question before something is deleted, revoked or reset. Signing in to an AI account. Pairing links, codes and their camera. A provider's key. Alerts of a chat. A friend request. Renaming or adding a folder, and moving a chat. A link that could not be copied. Who read a message, and a chat's context. Consent to give a secret. Disconnecting. |
| Keeps its own layout (0404) | The list of recipients, sharing bots, the list of running work on phones, a bot's profile, the image viewers, picking a reaction. |
| Not in this change | Nodes and devices, which get pages of their own. |

## Alternatives considered

- B, dialogs as tall as the screen with their own steps: drafted for the owner,
  who chose pages and drawers.
- One panel for both: not chosen. A page keeps the rail and its address, and a
  drawer keeps the chat in sight.
- Leaving Back without a question: not chosen, because a page looks like any other
  and Back is then the usual way out.

## Consequences

- New long forms use `DetailPage`, which is the page or the drawer by where it is
  opened. `DetailDialog` is for what is short.
- On a wide window a connected account still opens in its row.
- On a wide window Settings replaces the entry of the chat. Back there leaves
  Settings as a whole, and asks as well.
- Only the web client changes, and the engine serves the address of the remembered
  answers.
- Not tried on a real iPhone or Android phone, in the native apps, or with a
  screen reader.

## Open questions

- Whether moving a chat to a folder stays a dialog, when there are many folders.
