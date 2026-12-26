# 0093 — Connected apps read the bot's live knowledge

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean): connecting an AI
  app to a bot is meant for sharing information and knowledge, and
  protection that hides what the bot knows defeats that purpose. An app
  that asks its bot something gets an answer from what the bot already
  knows, without notes written a second time for it.
- Drafted for this change and not approved by the owner: everything else
  below, namely that the existing permission carries this, that it starts
  checked on the consent screen, which documents count and which stay out,
  the limits, turning it off for existing connections, and the labels.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Supersedes, in part,
  [0077](0077-external-ai-apps-connect-to-a-bot.md) (its text is not
  rewritten beyond a note):
  - item 3, only that `search_knowledge` finds only shared notes and that
    MEMORY and documents are out of reach;
  - item 4, only what `ask` is given with `knowledge:read`;
  - item 5, only where the page edits the external profile and shared
    notes.
- Superseded in part by: [0098](0098-connected-apps-chat-with-the-bot.md)
  (proposed; its direction owner-directed 2026-12-22): item 2, and items
  1, 4, 5, and 6 only as far as they are about `ask`. A question is now a
  message in an ordinary direct chat, for which `knowledge:read` is neither
  needed nor a limit. What this ADR says about `search_knowledge` stays.
  The text below is unchanged.
- Superseded in part by:
  [0112](0112-no-profile-or-notes-for-connected-apps-in-settings.md)
  (proposed; asked for by the user 2026-12-22): item 7, only that the app
  keeps "Profile and published notes" and "Publish as note". Both are gone
  from Settings; what is stored stays. The text below is unchanged.
- Superseded in part by:
  [0119](0119-no-separate-profile-or-notes-for-connected-apps.md)
  (proposed; directed by the user 2026-12-22): the published notes in items
  1 and 3 and what item 7 keeps of the profile and notes. The notes became
  documents, and `search_knowledge` returns only `documents`. It also
  answers the open question on published notes. The text below is unchanged.
- Amends [0031](0031-bot-documents-memory-and-search.md) item 4, only for
  reading: besides devices and the bot's own agent, a connected app with
  the permission reads part of one bot's documents. It never writes one.

## Context

Under 0077 a connected app saw nothing the bot had learned. "How do we
deploy this project?" got no answer, although the bot had it in MEMORY,
until the user wrote the same thing again as a shared note. The owner found
that this defeats the reason to connect an app at all.

Choosing single documents to share was considered in between. The owner
questioned that step as well: a connection already belongs to one bot that
the user picked.

Forces:

- MEMORY and documents can hold private facts. Whatever reaches an app
  also reaches its AI vendor and cannot be taken back.
- Connections approved before this change were approved for notes only.
- What an app sends stays untrusted: it must get no tools and no way to
  another bot.

## Decision

1. **What the bot knows, live (owner-directed; scope drafted).** With
   `knowledge:read`, an app reaches the MEMORY and the knowledge documents
   of the one bot the user picked, topic documents learned from chats
   included, and the notes published for apps. They are read at the moment
   of the call: there is no copy, nothing to pick, and nothing to share
   again after an edit.

   | With `knowledge:read` | Never |
   |---|---|
   | MEMORY | SOUL and the USER profile |
   | Documents: knowledge, decisions, journals, learned topics | Tasks and skills |
   | Published notes | Archived and superseded documents, the archive of automatic learning, earlier versions |
   | | Metadata, and the summary, tags, and aliases, which only help to find a document |
   | | Chats and their history, tools, nodes, settings, and every other bot |

   Documents with status `proposed` are included; for `ask`, the AI is
   told that they are not decided yet, but `search_knowledge` does not
   return the status. MEMORY or a document that contains something shaped
   like a credential is left out whole.

2. **Asking.** `ask` still needs `questions:ask` and is still one isolated
   run without tools. With `knowledge:read` as well, it is always given
   MEMORY, also when no word of the question matches, then up to 8 relevant
   documents and the published notes, best match first. The whole request
   is at most 64 KiB; what does not fit is shortened or left out. Without
   `knowledge:read` it is given the external profile only.

3. **Searching.** `search_knowledge` answers
   `{"notes":[…],"documents":[{"id","title","body"}]}`, at most 8 of each.
   MEMORY is among the documents when it matches, ranked like the rest. A
   document over 4 KiB comes as excerpts around the matches, 4 KiB at
   most. Matching goes by words and, where the embedding service runs,
   also by meaning.

4. **Checked again before an answer leaves.** After the run the engine
   checks the connection and its permissions once more, and that every
   note and document sent to the AI is unchanged. If one of the documents
   has a new version or one of the notes is gone, the app gets `conflict`,
   and nothing is returned or stored.

5. **Existing connections start without it.** Migration `0056` turns
   `knowledge:read` off once for every connection that has it, since it was
   approved for notes only. The connection, its tokens, its other
   permissions, and everything exchanged stay; the app does not sign in
   again. The user can tick the permission under "Manage". Sign-ins
   asking for it that were not finished at the upgrade have to be started
   again. Used codes stay, so using one twice still ends its connection.

   In `POST /api/connect`, `permissions` turns `knowledge:read` on only
   with `"enable_knowledge":true`. A settings page left open during the
   upgrade still shows it as on and could otherwise bring it back with
   another change.

6. **Consent says what it means.** The permission is called "Read the
   bot's memory and knowledge documents", on the consent screen and under
   "Manage". The text below it says that private information can reach the
   app and its AI provider and that disconnecting does not take it back.
   It starts checked when the app asked for it, like the others. There is
   no new permission and no new setting.

7. **Profile and notes step back.** The section "Shared with apps" and
   writing a note by hand are gone from the app. The external profile,
   which stays optional, and the notes already published are in a closed
   part of "Connected apps", "Profile and published notes": the profile
   can be edited there and a note removed. Information an app submitted
   can still be published as a note from the "App inbox". Existing notes
   stay as they are.

## Alternatives considered

- **Notes only, as in 0077.** Not chosen by the owner: the user would
  write down again what the bot already knows.
- **Picking documents, shared as reviewed copies.** Considered and dropped:
  an app would see less, but every document needs a decision, and copies
  grow old.
- **A new permission beside `knowledge:read`.** Not chosen: two permissions
  for reading knowledge are hard to tell apart. Turning the old one off for
  existing connections keeps an earlier approval from growing unasked.
- **Everything the bot is given in a chat, SOUL and USER included.** Not
  chosen: USER is about the person and shared by every bot, and SOUL says
  how the bot behaves, not what it knows.
- **`ask` as a normal chat turn.** Still not chosen, for the reasons in
  0077.

## Consequences

- A question about a project can be answered from what the bot learned,
  without preparation.
- Private facts in MEMORY or a document can reach the app and its vendor.
  Leaving out USER does not prevent that: a bot may have noted the same
  fact in MEMORY, and automatic learning
  ([0090](0090-capture-consolidation-and-skill-learning.md)) adds to both
  MEMORY and documents.
- What the bot learns later is readable too, without asking the user
  again.
- With `questions:ask`, MEMORY and document excerpts also go to the bot's
  own AI vendor with each question.
- An edit, also one by automatic learning, can end a running `ask` with
  `conflict`. The app has to ask again, and the run still counts toward
  the hourly limit.
- An app can read but not change what the bot knows. What it sends still
  waits for the user.
- Not run against a real AI app.

## Open questions

- Whether this ADR is accepted, and whether this permission should start
  checked.
- Whether single documents need a way to stay out of reach of apps.
- Whether published notes are still needed beside documents.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
