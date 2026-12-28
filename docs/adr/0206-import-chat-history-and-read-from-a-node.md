# 0206 — Import chat history and read from a node

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Amended by [0233](0233-node-home-and-bot-import.md) (proposed):
  item 2 also covers recognized files in specific hidden home folders.
- Amended by [0249](0249-large-hermes-history.md) (proposed): large
  Hermes databases get a compact preview before transfer.
- Amended by [0251](0251-archive-imported-chats.md) (proposed):
  imported chats start archived and must be restored in the app before opening.
- Owner direction: include OpenClaw, bring previous conversations over
  intact and allow import from a connected node.
- Extends [0201](0201-import-a-bot.md) to more sources and content.
  Amends [0052](0052-date-dividers-and-event-times.md) items 3 and 4
  and [0113](0113-images-in-chat-in-both-directions.md) item 5 for
  imported messages only.

## Context

A personality and a short memory don't let someone reopen a conversation.
An agent's files may also be on a different computer. A session can
contain private tool results, keys and model instructions alongside the
messages the user saw.

## Decision

1. Keep review and conversion on the paired device. Accept
   [selected files](../documents.md#import-a-bot) from OpenClaw, Hermes
   Agent or OpenManus. Offer daily notes as separate documents and let
   the user select conversations, even without importing a profile.
2. For a connected node, ask for the node and a folder under its Files
   root. Leave history off by default. List and read only recognized
   files through the engine. Keep the node's file protections. No shell,
   AI turn or saved preview. Unlike a local selection, **raw files pass
   through the engine before review**.
3. Create a new bot, its primary chat, the chosen documents and one
   private direct chat per selected session together. Preserve supported
   user and assistant text in source order, including repeated roles,
   with source times where known. Keep inline PNG and JPEG pictures
   with the message, with only their count in the final event. Never
   fetch an attachment by path or URL. Store distinct imported events,
   not prompts, completed model turns or proof of who wrote them.
   Never replay a command, trigger a reply or notify for these messages.
4. Continue by opening that chat, not by changing the meaning of
   [New chat](0203-new-chat-starts-fresh.md). Give a fresh provider
   session bounded recent text as untrusted history. Allow the agent to
   look up older messages in the same chat. Don't copy a provider session
   or turn the transcript into shared memory.

## Alternatives considered

- Summarize each conversation into MEMORY: loses original messages and
  introduces details from unrelated chats into future replies.
- Upload the whole agent directory: exposes unrelated files, including
  credentials, and isn't necessary to select a transcript.

## Consequences

This is a one-time migration, not a backup format. Branches, external
attachments, tools and hidden reasoning don't transfer. Unsupported
records or limits can leave gaps; check the warnings and keep the
original export. Update clients before importing: older validators
can reject `image_count` on imported events. A node preview can expose
more than the chosen messages, especially a full SQLite file. Imported
text can influence future model actions. See the
[security boundaries](../security.md#bot-import).

## Open questions

None yet.
