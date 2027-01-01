# 0383 — First-message title and filing

- Status: proposed
- Amended in part by proposed
  [0412](0412-persona-aware-organize-and-automatic-filing.md): one helper
  request can create a folder and move related eligible chats, with separate
  automatic undo and additional bounded disclosure. The switch and naming
  race rules remain.
- Date: 2026-12-31
- Deciders: project owner
- 2026-12-31: superseded in part by proposed [0391](0391-strict-filing-and-a-folder-with-the-title.md).
- Owner direction: optionally name and file a new chat when it starts,
  default on, reusing the existing helper and keeping its model cost small.
- Drafted details: the API, shared toggle for naming and filing, lexical
  matching, limits, recurring-topic threshold, and concurrency rules below.
- Amends [0074](0074-flat-chats-folders-and-a-helper-model.md) in part:
  automatic naming becomes optional and first-message filing is added;
  manual Organize, its confirmation and undo are unchanged.

## Context

The helper already names a new private direct or bot-group chat once from
its first user message. Manual Organize can inspect many chats and change
their order. Starting one chat should not silently invoke that broad action
or spend a second helper request.

## Decision

`GET /api/chat/auto-organize` returns `{"enabled":bool}`. `POST` accepts
exactly that object and returns it. Both require an active device of the
account; nodes cannot read or write it. Store a boolean in registered
`chats.auto_organize`, default true when absent, with the normal
`settings_changed` notice. No schema migration is needed.

Off disables both automatic topic naming and filing, not manual Organize.
It leaves existing names and folders alone. Turning on does not retry older
first messages. A changed choice invalidates pending helper work, including
an off/on cycle. Posting the unchanged choice writes nothing and leaves
pending work alone. A helper already sent may still incur provider cost.

Keep the title helper's prompt, opening-message bound, title checks and
failure behavior. After its one answer, match only the generated title
locally. Do not send folder data, other chats, or their messages to a model.
Automatic filing adds no helper run. The title and any filing commit with
one tree event.

Prefer fitting existing visible paths, up to eight levels deep. At most
1024 folders exist; use leaf names and at most five eligible saved member
titles each. Require every telling leaf word in the new title, or two
shared telling words with a member title. Prefer a fitting descendant over
its matching ancestors, but never guess between matching sibling branches.
Exclude catchalls, archived paths and guard-rejected folder names.

Create only a top-level folder, when a telling word in the new title also
occurs in two of the 64 most recent eligible loose saved chat titles. Do
not duplicate a folder, archived ones included. Do not move those evidence
chats. Pinned, archived, hidden, primary, connected-app, channel-only,
manually moved and unnamed chats supply no evidence. A full folder list
skips filing without losing the title.

Under the tree lock, recheck the choice, original first message, active
sending device and chat. A renamed chat keeps its name. File only the new
chat, still waiting for an automatic name, visible, loose, unpinned, not
primary or connected to an app, never moved by hand, and not in saved order.
Root moves count as manual placement; concurrent manual changes win.
Automatic filing never sorts, moves another chat, or replaces the last
manual Organize undo record. Existing placement fields suffice; migration
0178 is not used.

## Alternatives considered

- A second model call, or adding semantic folder decisions to the title
  answer: not chosen. Local title matching preserves the existing title
  contract and adds neither model cost nor disclosure.
- Running manual Organize automatically: not chosen. It changes unrelated
  chats and order, reads more content and replaces an undo record.
- Creating a folder for every new topic: not chosen. Require repeated
  evidence and otherwise leave a chat loose.

## Consequences

Engine, database and HTTP support exist without a new visual control.
The title helper may use a different provider from the bot as before.
Filing reveals no additional text to that provider. Secret guards are not
privacy filters. Lexical matching is deliberately conservative: it can miss
synonyms, cross-language topics, opaque folder names without useful member
titles, or activity outside its recent evidence window. A shared keyword
can still be an imperfect topic match. This is not real-model validation;
verification results are reported separately.

## Open questions

The combined naming-and-filing switch and exact matching thresholds are
drafted defaults, not separately owner-approved decisions. A visual
Settings control awaits the separately approved design.
