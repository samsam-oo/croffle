# 0119 — No separate profile or notes for connected apps

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Direction by the user, 2026-12-22 (summarized from Korean): the external
  profile and the published notes go from the engine as well, not only from
  Settings. An app sees the bot's real name and nothing else about it, and
  notes that exist become documents of the bot.
- Drafted for this change and not approved by the owner: everything else
  below, namely the form of the answers, that the operations go without a
  replacement, how a note is turned into a document, that stored profiles
  are deleted, and that older engines have to be stopped first.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0077](0077-external-ai-apps-connect-to-a-bot.md) items 3 and 5, only
    the external profile and the shared notes;
  - [0093](0093-connected-apps-read-the-bots-live-knowledge.md) items 1 and
    3, only published notes, and what item 7 keeps of the profile and notes;
  - [0098](0098-connected-apps-chat-with-the-bot.md) item 6, only that
    `search_knowledge` also searches published notes;
  - [0112](0112-no-profile-or-notes-for-connected-apps-in-settings.md)
    items 4 and 5.
- Unchanged: connections, their permissions and tokens, `ask` and its chats,
  messages, tasks, submitted information, and everything in the "App inbox",
  handled items included.

## Context

[0112](0112-no-profile-or-notes-for-connected-apps-in-settings.md) took the
profile and notes out of Settings but left them in the engine. Apps went on
reading text that the user could no longer see there, and the only ways to
change it were a bot that may manage croffle and the API. An app could also
be shown a name for the bot that differs from the one in croffle.

Since [0093](0093-connected-apps-read-the-bots-live-knowledge.md) apps with
`knowledge:read` search the bot's documents. A second store of notes for the
same purpose adds nothing.

## Decision

1. **The real name only (directed by the user).** `get_profile` returns
   `{"name"}`: the bot's current name in croffle, read at each call. There
   is no description, no capabilities, and no other name for apps. Every
   connection may call it, also one with all permissions off (drafted).

2. **Documents only (drafted).** `search_knowledge` returns
   `{"documents":[…]}`, without `notes`. It still needs `knowledge:read`,
   and what counts as a document there stays as in 0093.

3. **The operations are gone (drafted).** `POST /api/connect` answers
   `{"url","grants","items"}` and refuses `profile`, `share`, `unshare`, and
   `publish` like any unknown operation. The same holds for
   `connected_apps` in the agent's `/manage`. There are no aliases.
   Submitted information can be read and dismissed.

4. **Notes become documents (directed by the user; details drafted).**
   Migration `0068` makes one document of each note, for the same bot, with
   its title and text unchanged. It is an ordinary active document without
   summary, tags, or metadata, dated with the upgrade, since notes had no
   date. Notes with the same title stay separate, and
   a note titled "MEMORY" or "SOUL" gets no special role. The bot's SOUL and
   MEMORY, the shared USER profile, and existing documents are not changed.

5. **Profiles are deleted (drafted).** The same migration drops the tables
   of the profiles and notes. A stored name, description, and capabilities
   for apps are not copied anywhere.

6. **Older engines are stopped first (drafted).** An engine from before this
   change reads the dropped tables, so its connected-app settings,
   `get_profile`, and `search_knowledge` fail after the upgrade. If it
   changes a profile or note during the upgrade, the two can block each
   other, and PostgreSQL then cancels one of them: the change or the
   migration. The two versions must not run side by side.

## Alternatives considered

- **Leaving both in the engine, as in 0112.** Not chosen by the user.
- **Deleting the notes as well.** Considered first and not chosen by the
  user. It would lose what they say.
- **Removing `get_profile`.** Considered first and not chosen by the user.
  An app without permissions would then have no tool at all.
- **Adding the notes to MEMORY.** Not evaluated in depth: MEMORY is limited
  to 8 KiB and is given to the bot in every direct chat.
- **Turning a stored description into a document.** Not evaluated in depth.

## Consequences

- There is one place for what a bot knows, and one name for it.
- **The bot can now use the former notes itself.** They were written for
  apps only. It can find them in its own chats, and an app that may chat can
  get them from the bot, also without `knowledge:read`.
- Former notes follow the rules for documents in a search: a long one comes
  as excerpts of at most 4 KiB, they share the limit of 8 results with other
  documents, and one with credential-shaped text is left out.
- A document cannot be deleted, only archived. An archived one is left out
  of an app's search.
- **There is no way back without a database backup** from before the
  upgrade. Profiles are lost, and an older engine cannot use the upgraded
  database for connected apps.
- An app that relied on `description`, `capabilities`, or `notes` no longer
  gets them.

## Open questions

- Whether this ADR is accepted.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
