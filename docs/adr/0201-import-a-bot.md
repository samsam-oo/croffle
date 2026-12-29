# 0201 — Import a bot from Hermes Agent or OpenManus

- Status: proposed
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: bring personality, memories and skills into a new
  croffle bot, not a connection to another runtime.
- Extends [0186](0186-explicit-bot-creation.md) item 2 and retains the
  [optional model choice](0092-default-model-in-settings-and-for-a-new-bot.md).
- Superseded in part by
  [0275](0275-learned-and-imported-skills-on-by-default.md) (proposed): the
  selected skills start enabled, not disabled.
- Amended by [0281](0281-import-from-openmausbot.md) (proposed):
  OpenMausBot, a different product from OpenManus, is a source too.

## Context

An agent folder can mix useful instructions with credentials, scripts and
private history. A user needs to see what will guide the bot before any of
that text leaves the device.

## Decision

In **New bot**, read [recognized local files](../documents.md#import-a-bot)
as text. Let the user edit and select items. Never run the source agent or
its code. On explicit creation, send only the name, optional AI choice and
selected text to the device-only `POST /api/bots/import`. Create the bot,
primary chat, model choice and documents together. Leave shared USER and
existing bots alone. Start every imported skill disabled.

## Alternatives considered

Uploading a whole folder for server-side conversion would expose unrelated
files. Creating a bot first and then saving each item separately could leave
a partial import after a rejected document.

## Consequences

SOUL and MEMORY can influence the first reply. Users must remove secrets
and unsafe instructions before submitting. A procedure that depends on the
old agent's tools may need rewriting. Later changes on either side do not
sync.

## Open questions

None yet.
