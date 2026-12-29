# 0276 — Built-in guides for help and project checks

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (summarized from Korean): build two more
  built-in guides, one for help with croffle and its problems, and one for
  proving how a user's project runs and saving that as a skill.
- Drafted for this change and not approved individually: the names, what each
  guide says, the order of evidence, the fixed engine text instead of skills
  created for each bot, and where the AI is told about them.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  [0135](0135-built-in-guides-read-when-needed.md) item 2 (two more guides)
  and [0151](0151-built-in-guides-for-discord-and-slack-answers.md) item 1
  (the channel description names them).
- Unchanged: how guides are read and paged, that no list names them, `manage`,
  permissions, approvals, and how a skill is enabled.
- OpenMausBot was a methodology reference only. No text of it is used.

## Context

Each guide so far explains one action. Two kinds of request cut across them:

- **Questions about croffle.** "Where is that setting?" or "Why did my
  schedule not run?" needs the right live read, the right guide, and the name
  of the page in the app. Without a pointer a model tends to answer from
  memory, which can describe another version or guess at a setting.
- **How a project runs.** To start and check a user's project, a bot has to
  find the command, a sign that it is ready, and a check that means something.
  What it found is lost after the chat unless it becomes a
  [skill](0039-agent-history-task-skill-and-node-tools.md), and a skill
  written from a README alone may never have worked.

## Decision

1. **Two built-in guides**, read by name with `/skill` like the others and
   added to the 14 of 0135, `manage` not counted:

   | Name | Covers |
   |---|---|
   | `croffle-help` | Which read or guide answers a question about croffle, where each setting is in the app, and what to check for common problems |
   | `verify-project` | Proving one real workflow of a user's project on a node, cleaning up, and saving the steps as a skill |

2. **Fixed text of the engine, not seeded skills.** They are always there and
   the same for every bot of a version. They hold no per-bot state, and nobody
   can edit, enable, or disable them. An upgrade replaces them.
3. **`croffle-help` puts evidence in order**: the live state through
   `/manage` and the other reads, then the guide of the feature, then "I don't
   know" with the page to check. It holds no live state itself. It says which
   reads show a card and what to do without "Manage croffle". A question alone
   changes no setting.
4. **`verify-project` saves only what ran.** The skill it leads to is an
   ordinary one of that bot: a disabled draft until the user asks to enable it
   and the usual approval allows it. Steps that did not run are marked so.
5. **Neither proves a claim.** That a guide was read shows nothing about this
   engine or a project. Only the result of a read or a run does, and the bot
   says which it used.
6. **They allow nothing.** Every action they name keeps its permission, scope,
   grant, and approval.
7. **Named where the other guides are**: in the core text of app chats and in
   the tool description of Discord and Slack answers with app tools.

## Alternatives considered

- **Create them as skills of each bot.** Not chosen, for the reasons of 0135:
  they could be edited or disabled, need a migration, and go out of date after
  an upgrade. They would also take room in the list of active skills that goes
  with every message.
- **Put help into `manage`.** Not chosen: `manage` is about changing croffle
  and is always read whole. A bot without "Manage croffle" needs help too.
- **Put the live settings into the help text.** Not chosen: a guide holds
  nothing about a setup, and those reads have approvals of their own.
- **A new action that checks a project by itself.** Not evaluated in depth:
  what counts as a check differs for every project.

## Consequences

- The core text and the channel description grow by a few lines, sent with
  every message there.
- `croffle-help` names pages, labels, and fields of the app. A change to one
  of them has to update the guide too; no test compares them.
- Using a guide depends on the model. It can skip one, or claim a check that
  it did not run. The steps in the chat show what it did.
- `verify-project` runs a project's own commands on the user's node. With
  "Commands and files" on Auto they run without asking.
- What a node can do limits the check. A `/run` command ends after 10 seconds
  together with what it started, so the guide detaches a server on Linux and
  macOS (not tried on a Mac) and has the user start it on Windows. `/browser`
  opens no `localhost` address, so a local page is checked with the project's
  own tests or on the node's screen.
- No database, API, or app change.
- Not verified: no real AI CLI was used with either guide.

## Open questions

- Whether this ADR, with its drafted details, is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether models read the two guides at the right moment, in Korean and
  English.
