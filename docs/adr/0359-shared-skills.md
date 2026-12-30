# 0359 — Shared skills

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): a feature for
  shared skills. Whether a skill is shared is chosen when it is made, or it is
  promoted and demoted afterwards.
- Drafted for this change and not approved individually: everything else below.
- Amends in part (all proposed, their texts unchanged):
  - [0039](0039-agent-history-task-skill-and-node-tools.md) items 1 and 4 to 6:
    a skill can reach every bot instead of one, it can be shared and on without
    being a disabled draft first, more than `/skill enable` can ask and turn one
    on, and the skill index holds shared skills too;
  - [0053](0053-approval-settings-per-bot.md) item 1: the `skills` category
    also decides sharing;
  - [0090](0090-capture-consolidation-and-skill-learning.md) and
    [0275](0275-learned-and-imported-skills-on-by-default.md): what Skill
    Learning sees, and how imported skills stand beside shared ones;
  - [0166](0166-bot-profile-and-memory-browser.md) item 3: the profile can
    change skills and turn them on;
  - [0253](0253-delete-a-bot.md): the shared skills of a deleted bot stay.
- Unchanged: when the skill index is sent
  ([0312](0312-skill-and-service-lists-only-when-they-change.md)), its format
  and limits, that any change turns a skill off, and that a skill grants no
  permission.

## Context

A skill is a document of one bot. A procedure that every bot should follow, such
as how to write a release note, had to be made once per bot, and each copy then
went its own way. A new bot started without any.

The app could only show skills. To make, change or turn one on, the user had to
ask the bot in a chat.

A document without a bot already has a meaning:
[USER](0060-one-user-profile-shared-by-every-bot.md) is the one row of that kind.
Each local account has a database of its own, so "every bot" can only mean the
bots of one account.

## Decision

### What a shared skill is

1. **The same document with a mark.** It keeps its ID, its versions, its text,
   whether it is on, and the bot it came from, its *original bot*. Migration
   `0161` adds `croffle.documents.shared`. The size limits don't change.
2. **It reaches every bot of the account**, those made or imported later too, at
   once. Groups, channels, schedules and connected apps get it wherever they get
   the bot's own skills. A friend who may ask a bot gets answers made with it.
   The friend's own bots don't get it. The notes tools of connected apps still
   return no skills.
3. **It outlives its original bot.** When that bot is deleted, its own skills go
   and its shared ones stay.
4. **One switch for all.** A shared skill is on or off for every bot. An
   activation still binds one exact version, and any edit turns the skill off,
   then for every bot.

### Names

5. **A bot's own skill wins.** Names are compared without regard to case. While a
   bot has an own skill of the same name turned on, the shared one is
   *overridden* for that bot and left out of its list. A disabled own draft hides
   nothing. This is also how a bot gets its own way of doing something.
6. **One shared skill per name.** Promoting, making or renaming a shared skill
   with a name that another shared one has is `conflict`, and nothing is
   overwritten. So is demoting to a bot that already has a skill of that name.
   Archived skills don't count.

### Promote and demote

7. **Promote** makes a skill of one bot shared and keeps it on or off. It needs
   what turning on needs: a summary of up to 512 bytes and a text of up to 8 KiB,
   neither blank. It drops the document's links, which name notes of the original
   bot. A shared skill takes no links, sources or metadata.
8. **Demote** makes it the skill of one bot, by default the original one. The
   others lose it. If the original bot is gone, a bot has to be named.

### Who does it

9. **The user in the app**, in a bot's profile and under Settings → Skills: make,
   edit, turn on or off, promote, demote and delete. Saving a form can turn on
   exactly the text that was saved. The user's own action is the approval, so no
   card follows. The activation then names the device and no approval
   (`skill_activations.approval_id` can be empty). `POST /api/skills` does this,
   apart from its HTTP handler, as the API is about to become RPC.
10. **The bot with `/skill`**: `create` with `"shared":true`, `promote` and
    `demote`. The first two follow the bot's "Skills" approval, as `enable` does.
    On Manual the card shows the exact text and says that it applies to every
    bot, and so does the card for turning on a shared skill. An approved shared
    `create` is shared and on at once, with one card. Demoting, turning off and
    editing never ask: none lets a text reach more bots than before.
11. **Every bot can read and change a shared skill by its ID**, with `/skill` and
    `/doc`, as with USER. `/doc` `search` finds shared skills for no bot, not even
    the original one. Archiving one removes it for all.

### What the engine does with them

12. **The skill index** lists a bot's own skills first, then the shared ones, each
    by ID, within the same 32 entries and 8 KiB. A bot without shared skills gets
    the same list as before, byte for byte. A change to a shared skill reaches
    each session once, with its next message (0312). Nothing goes into the system
    prompt.
13. **Skill Learning never writes a shared skill.** It sees them by title and
    summary, marked `shared`, so that it does not learn the same again. What it
    learns belongs to the one bot and never takes the title of a shared skill.
14. **Imported skills belong to the new bot** and win over shared ones of the same
    name, by item 5.
15. **Every open app hears of a change.** `document_changed` for a shared skill
    carries bot 0, which stands for every bot.

## Alternatives considered

- **A document without a bot, or a table of its own.** Not chosen: a row without a
  bot means USER, and a second table would repeat versions, search and
  activations. A skill could then not be promoted without a new ID.
- **A copy for each bot.** Not chosen: the copies drift apart, and new bots would
  need them too.
- **A switch per bot for each shared skill.** Not chosen: one more setting per bot
  and skill. An own skill of that name does it, and a skill that isn't for all is
  demoted.
- **Letting the shared skill win.** Not chosen: a bot could then not differ, and
  promoting one bot's skill would silently replace another's.
- **Overwriting on promote.** Not chosen: a skill that other bots rely on would be
  lost to a coincidence of names.
- **Letting Skill Learning improve shared skills.** Not chosen: one chat of one bot
  would change how every bot works, without a person reading it.
- **Two cards for a shared `create`**, one to share and one to turn on. Not chosen:
  both would show the same text.
- **Sharing across accounts.** Not chosen: accounts are separate, each with a
  database of its own.

## Consequences

- **One bot can put a procedure into every bot.** On Auto, the default, so can
  text that a bot was misled by, without a card and also into bots with other
  grants or stricter approvals. The skill grants none of those bots a permission,
  but it guides what they do with theirs. "Skills" on Manual for each bot that
  strangers or untrusted text can reach is the guard.
- **Any bot can change or turn off a shared skill for all without a card.** An edit
  turns it off everywhere until it is turned on again. Its versions stay.
- The limit of 32 listed skills and 8 KiB counts both kinds. A bot with many of its
  own may not list the shared ones, and finds them only with `/skill list`.
- Each session gets the list once more after a change, so a change to a shared
  skill costs a little in every ongoing chat of every bot.
- Titles and summaries of shared skills go to the AI provider of every bot.
- Engine and app are needed, no new node or browser image. An older app shows
  shared skills in the profile without a mark and without actions.
- **Not verified:** how real AI models handle shared skills, and whether they keep
  from sharing one without being asked.

## Open questions

- Whether this ADR is accepted.
- Whether a bot's change to a shared skill should need an approval.
- Whether the user should be told when a bot shares, changes or turns off a skill
  for all.
