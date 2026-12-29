# 0281 — Import from OpenMausBot

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29: add OpenMausBot as an official import source,
  chosen per bot, with personality, memory, topic notes and skills, and
  without reading `config.json`.
- Only that is the owner's. Everything else below is drafted: the two data
  locations, the folder name per bot, how the personality is read, leaving
  out disabled skills, chats and notes of one conversation, the separate
  discovery tool, and bot names shown before a confirmation.
- Implementation: this record states the contract. It does not say that the
  contract is tested or was tried with real OpenMausBot data.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0201](0201-import-a-bot.md): one more source;
  - [0215](0215-detect-local-bots-on-desktop.md): the locations checked, and
    that the page receives only fixed identifiers without confirmation;
  - [0233](0233-node-home-and-bot-import.md) items 2 and 3: the hidden
    folders and files that a bot import may read on a named node.
- Unchanged: the review before creation, history off by default, the
  confirmation in the desktop app for each load, and
  [skills on once imported](0275-learned-and-imported-skills-on-by-default.md).

## Context

[Import a bot](../documents.md#import-a-bot) recognizes OpenClaw, Hermes
Agent and OpenManus. **OpenManus and OpenMausBot are different products**
with different files, so OpenMausBot bots were not found.

The other sources are one folder per installation, read by walking known
names. OpenMausBot keeps all its bots in one data folder, next to
`config.json`, sign-ins and databases. The personality is not a file of its
own: it is the `soul` field of the bot's record in `bots.json`, which also
holds the records of every other bot. Treating that folder as one bot would
mix bots and put secrets within reach of an import.

OpenMausBot has been a methodology reference only
([0001](0001-product-scope-and-architecture.md)). This decision reads its
data format. It uses none of its code.

## Decision

1. **Two locations.** Look only in the home folder of the user running the
   node or the desktop app: `.openmausbot` (desktop and npm installs) and
   `.openmausbot-server/data` (server installs).
2. **One import folder per bot.** `.openmausbot/<id>` or
   `.openmausbot-server/<id>` names one bot, with an ID of 1 to 128 letters,
   digits, `_` or `-`. It is a name, not a real path, and no other shape is
   valid. The data folder itself can't be loaded. The app shows
   `OpenMausBot · <name>` and the user picks each bot.
3. **A fixed list of sources**, each at most 10 MiB:

   | Path in the import folder | Source |
   |---|---|
   | `SOUL.md` | The `soul` field of this bot in `bots.json` |
   | `MEMORY.md` | Core memory |
   | `memory/<name>.md` | Topic notes |
   | `memory/log/YYYY-MM-DD.md` | Daily notes |
   | `skills/<name>/SKILL.md` | Skills that are turned on |

   The wider rule for `memory/` applies only to these import folders. Links,
   special files and files with several hard links are refused as elsewhere.
4. **The source computer projects, it doesn't forward.** The node or the
   desktop app reads `bots.json` and the bot's skill index itself, and uses
   only each bot's ID, name and personality and the state of its skills. It
   sends the selected bot's text, never those files. `config.json` is never
   opened, and nothing else in the data folder is sent.
5. **Only skills that are on.** Importing a skill
   [turns it on](0275-learned-and-imported-skills-on-by-default.md), so one
   that is off in OpenMausBot stays behind. A bot without a skill index has
   no such state: all its skills are offered.
6. **No chats for now.** A request with history is accepted and changes
   nothing. Notes that OpenMausBot keeps to one conversation
   (`memory/threads/`) are left out too, because in croffle every chat of the
   bot could draw on them.
7. **A separate discovery tool on nodes.** `discover_openmausbot`, with the
   Files scope, takes no arguments and returns the import folder and name of
   at most 128 bots that have something to import. The engine calls it
   besides `discover_bot_import`, whose answer doesn't change. Older engines
   refuse a discovery answer with a folder they don't know, so adding these
   bots there would hide every bot. Older nodes refuse the unknown tool,
   which the engine takes as "no OpenMausBot bots", not as a failure.
8. **Names in the discovery answer.** `POST /api/nodes/{id}/bot-import`
   appends the folders and adds `names`, only when such bots were found. The
   [limits](../documents.md#import-api) count all folders together.
9. **Local detection shows names without confirmation.** The desktop command
   `discover_local_openmausbots` gives the engine's page the ID and name of
   each such bot. This is more than the fixed identifiers of
   [0215](0215-detect-local-bots-on-desktop.md), which say only that a
   product is installed. Personality, memory, notes and skills still need the
   confirmation on this computer for each load of one bot.

## Alternatives considered

- **Loading the whole data folder as one bot.** Not chosen: it mixes bots,
  and the folder holds keys and sign-ins.
- **Sending `bots.json` and picking the bot in the app.** Not chosen: it
  would give the engine every bot's record to read one field.
- **Adding the bots to `discover_bot_import`.** Not chosen: an older engine
  would then find no bots at all on an updated node.
- **Asking before Local detection lists names.** It would keep the names from
  the page, at the cost of a dialog before the user knows whether anything is
  there. Not chosen in this draft; see the open questions.
- **Importing disabled skills as disabled.** Not chosen: an import has no such
  state, and the user can turn a skill on in OpenMausBot first.

## Consequences

- Update the engine, then the node or the desktop app, before importing. With
  an older one the OpenMausBot bots are missing from the list, without an
  error.
- **Not detected:** a data folder moved with `OMB_DATA_DIR`, Podman
  (`~/.local/share/openmausbot/data`) and Docker volumes. Their files can
  still be [chosen one by one](../documents.md#openmausbot).
- Chats stay in OpenMausBot. Keep that installation as long as they matter.
- Names and IDs of all listed bots reach the engine and its page before the
  user picks one. See [Bot import](../security.md#bot-import).
- The Files permission of a node now also covers these sources, without a
  prompt on that computer, as for the other hidden installations.
- Another project owns this data format. If it changes, detection or loading
  can stop working until croffle follows.

## Open questions

- Should chats be imported, and in which form?
- Should Local detection ask before it shows bot names to the engine's page?
- Are moved data folders and container volumes worth detecting?
