# 0251 — Archive imported chats

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending)
- Owner direction: archive all imported conversations.
- Amends [0206](0206-import-chat-history-and-read-from-a-node.md) items
  3 and 4 for initial visibility and how to continue a chat.
- Amended in part by [0432](0432-archived-chats-open-read-only.md) (proposed), item 3: an
  archived chat can be read without restoring it.

## Context

A single import can put hundreds of old conversations in Chats beside
current work. The user wants to keep the history without having to
archive each chat by hand. Some earlier imports already have new replies.

## Decision

1. In the same transaction as bot creation, save each selected transcript
   as a separate archived private direct chat. This applies to every
   [import source](../documents.md#import-a-bot), including Hermes. Keep
   the fresh primary chat unarchived and return its `session_id` as before.
2. Once per workspace, migration `0122` archives earlier non-primary
   direct chats identified by [imported message events](../security.md#bot-import),
   even if the user continued the chat. Don't infer an import from the
   bot, title, message text or time. Change only the archive flag.
3. Use **Settings → Other → Archived chats → Restore** before opening a
   conversation, as in [0057](0057-archived-chats-in-settings.md) and
   [0074](0074-flat-chats-folders-and-a-helper-model.md). Don't reapply
   the rule on startup or when a restored chat gets another message.
   No new import option, wire field or permission.

## Alternatives considered

- Hide imports in the client on every load: a user couldn't reliably
  restore one, and different clients could disagree about visibility.
- Exempt chats with later activity: some imported conversations would
  remain in Chats after the upgrade.

## Consequences

Users may need to restore a chat they were using before the upgrade.
Messages, pictures, folders and pins stay intact. Archiving doesn't
restrict device access, reset provider sessions or change what the AI
can read. Imported messages don't trigger automatic learning. The same
[context limits](../documents.md#review-and-continue) apply after restore;
[New chat](0203-new-chat-starts-fresh.md) still starts fresh.

## Open questions

None yet.
