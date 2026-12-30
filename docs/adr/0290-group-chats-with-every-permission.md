# 0290 — Group chats with every permission of a direct chat

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 4, guests, connected apps and work from another bot have the
  same permissions.
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 (summarized from Korean): bots need every
  permission in group chats too, after a bot asked in one to change its name
  said that this works only in a direct chat.
- Drafted, not approved individually: the list in item 1 and what stays out in
  items 3 and 4.
- Completes [0063](0063-group-chat-bots-with-direct-chat-tools.md), in which
  the owner already directed the same permissions in both. Amends, only for
  private groups:
  [0116](0116-the-ai-asks-the-user-with-ask.md) and
  [0265](0265-ask-for-the-account-first.md) (`take_control`, remembered
  answers), [0237](0237-vault-and-secure-forms.md),
  [0248](0248-automatic-secure-login.md),
  [0266](0266-typing-vault-values-on-a-nodes-desktop.md) and
  [0269](0269-one-call-sign-in-and-no-automation-flag.md) (`/secrets` and the
  protected browser), [0263](0263-recall-notes-and-other-chats.md) (`recall`),
  [0272](0272-masked-secrets-and-one-time-codes-in-chat.md) (one-time codes).

## Context

Features added after 0063 were each limited to private direct chats. So a bot
in the user's own group could run commands on a node but not change its own
name, sign in to a site, or use a browser it was already signed in to.

## Decision

1. In a **private group**, a chat in the app of the user and several of their
   own bots, a member that answers the user's message may also: rename itself,
   use `/secrets` with its cards, use its protected browser, show a
   `take_control` card, ask with `/friends`, look with `/history` `recall`, and
   remember an answer. A scheduled prompt there may use the protected browser
   and `/secrets` as one in a direct chat does.
2. Approvals, the Vault lock, item and site permissions, and "Manage croffle"
   decide as before. `/friends` still asks every time. Members that answer at
   the same time each act only as themselves, with their own browser and card.
3. Nothing is put into a group on its own: USER, MEMORY, recalled excerpts and
   remembered answers are still quoted only in direct chats.
4. Not included: a [guest](0288-mention-any-of-your-bots-in-any-chat.md), a
   room shared with other people, a connected app, and work from another bot.
   `/thread` notes still belong to direct chats. With `/notify` a member may
   send a notice to a direct chat, but a group never receives one
   ([0278](0278-notices-between-chats.md)).

## Alternatives considered

- **Only the rename.** Not chosen: the owner asked for every permission.
- **Guests too.** Not chosen: a guest is not part of the chat, and 0288 keeps
  its reach small on purpose.

## Consequences

- What a bot reads from a signed-in page or an earlier chat and repeats in a
  group is visible to its other members and their AI providers. So is a
  one-time code the user types there.
- Another member's reply is text the acting bot reads and can try to steer it,
  now with more within its reach. On Auto nobody is asked.
- Not tried with a real AI CLI or a real site.

## Open questions

- Whether group chats need notes of their own (`/thread`).
