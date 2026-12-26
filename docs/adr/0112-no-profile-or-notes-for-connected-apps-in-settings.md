# 0112 — No profile or notes for connected apps in Settings

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the user asked (summarized from Korean), with a
  screenshot of the opened part "Profile and published notes", why it had
  not been removed yet. Drafted for this change and not approved by the
  owner: that "Publish as note" and the part's address go with it, that
  nothing stored is deleted, and that the engine stays as it is.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0093](0093-connected-apps-read-the-bots-live-knowledge.md) item 7,
    only that the app keeps the closed part "Profile and published notes"
    and that information can be published as a note from the "App inbox".
    That existing notes stay as they are remains;
  - [0077](0077-external-ai-apps-connect-to-a-bot.md) item 5, only that the
    user publishes submitted information as a note in the app. Where it
    edits the profile and notes was already superseded by 0093.
- Superseded in part by:
  [0119](0119-no-separate-profile-or-notes-for-connected-apps.md)
  (proposed; directed by the user 2026-12-22): items 4 and 5. The engine has
  no profile or published notes any more; the notes became documents. It
  also answers the second open question. Items 1 to 3 stay. The text below
  is unchanged.

## Context

Since [0093](0093-connected-apps-read-the-bots-live-knowledge.md) a
connected app that may search finds what the bot knows, so a profile and
notes written for apps are hardly needed. 0093 removed only writing a note
by hand and kept the rest in a closed part of "Connected apps". For the
user that was still the feature that should be gone.

## Decision

1. **The part is gone (asked for by the user).** Settings no longer shows,
   edits, or removes the external profile or published notes, and "Search
   settings" does not list them.
2. **No "Publish as note" (drafted).** Information in the "App inbox" can be
   read and dismissed. Messages can still be answered, and tasks answered
   with a result or declined.
3. **No address (drafted).** `/settings/bot-settings/<bot number>/profile`
   is no longer a page: the engine answers `404`, like for any unknown
   path. The other parts of a bot's page keep theirs.
4. **Nothing stored changes (drafted).** There is no migration. A profile
   and notes stay as they are, and apps read them as before: `get_profile`
   always, notes through `search_knowledge` with `knowledge:read`. Without
   a stored profile an app gets the bot's name.
5. **The engine keeps its operations (drafted).** `POST /api/connect` with
   a device key and the agent's `/manage`
   ([0104](0104-the-ai-manages-croffle-itself.md)), which asks for approval
   each time, can still read and change the profile and add, publish, and
   remove notes.

## Alternatives considered

- **Keeping the closed part, as in 0093.** Not chosen by the user.
- **Showing it only while a profile or note is stored.** Not evaluated in
  depth: the part would stay for exactly those who used it.
- **Deleting stored profiles and notes, or hiding them from apps.** Not
  chosen: the request was about Settings, and deleting cannot be undone.
- **Removing the operations from the engine as well.** Not chosen: stored
  notes could then no longer be removed at all.

## Consequences

- A bot's page has less on it, and there is nothing to fill in for an app.
- **Notes published earlier stay readable without being visible in
  Settings.** Apps with `knowledge:read` still find them. To see or remove
  them, the user asks a bot, which uses `/manage`, or calls the API. Turning
  `knowledge:read` off for an app closes them to its searches, along with
  MEMORY and documents.
- Saved links to the old address stop working.

## Open questions

- Whether this ADR is accepted.
- Whether the external profile and published notes should go from the
  engine too, and what then happens to those stored.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
