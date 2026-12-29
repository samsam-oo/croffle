# 0109 — Automatic learning on by default, and set per bot

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Partially superseded by [0229](0229-per-bot-approval-defaults.md)
  (proposed): without saved approvals, Skills in item 3 defaults to Auto
  instead of following the environment.
- Superseded in part by
  [0275](0275-learned-and-imported-skills-on-by-default.md) (proposed): the
  "Skills" approval no longer matters for a new learned skill. That replaces
  this condition in item 3 and the rejected alternative "Letting `auto_enable`
  win over a Manual "Skills" approval". The text below is unchanged.
- Owner direction, 2026-12-22 (summarized from Korean):
  - remove the environment variables for automatic learning, such as
    `CROFFLE_SKILL_REVIEW`;
  - turn everything on by default, and let whoever does not want that set
    it per bot;
  - make it a setting, too, whether a learned skill is left disabled or
    becomes active by itself.
- Drafted for this change and not approved by the owner: everything else
  below. That includes splitting the switch into memory and skills, reading
  "everything on" as also covering the automatic activation of new skills
  and 10 steps, that a Manual "Skills" approval and proposed updates keep a
  skill disabled, what happens to turns from the time a switch was off, the
  upgrade, the setting's shape and routes, and all labels.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Supersedes, in part (its text is not rewritten beyond a note):
  [0090](0090-capture-consolidation-and-skill-learning.md) items 2 and 6,
  only how Capture and Consolidation are turned on and off; item 8, that
  Skill Learning is off by default and set by variables; item 9, that the
  engine never enables a skill; and that there is no app UI, only for these
  settings.
- Amends, in part:
  - [0053](0053-approval-settings-per-bot.md) item 1 (the `skills` category
    also decides whether a learned skill may become active by itself) and
    item 7 (one more section on a bot's page);
  - [0039](0039-agent-history-task-skill-and-node-tools.md) item 5 (an
    activation can come from Skill Learning, not only from `/skill enable`);
  - [0104](0104-the-ai-manages-croffle-itself.md) item 2 (two more
    operations).
- Superseded in part by:
  [0144](0144-discord-learning-without-account-linking.md) (proposed), only
  the exclusion of channel conversations taken over from 0090: answered
  exchanges with people in Discord count too, under the same settings per
  bot. The text below is unchanged.
- Superseded in part by [0160](0160-nightly-dream.md) (proposed):
  items 2 and 7 now require six fields, including `dream` and `dream_hour`.
  Dream also follows the memory switch in item 5.
- Unchanged: what 0090 says about what is read, sent, checked, and written,
  the exclusions, `/thread`, and what the agent does itself with `/skill`,
  whose new skills stay disabled until enabled.

## Context

[0090](0090-capture-consolidation-and-skill-learning.md) turned Capture and
Consolidation on and Skill Learning off, for all bots together, through
three environment variables. Changing one meant editing a file on the
engine's computer and restarting. Bots that do very different work could
not differ. A learned skill waited as a disabled draft that nobody was told
about, so most would never have been used.

0090 kept Skill Learning off because each review is a paid model call and
because a skill steers every later turn. Both are still true. The owner
prefers that croffle learns without being set up first.

## Decision

1. **No environment variables (owner-directed).** `CROFFLE_IDLE_REVIEW`,
   `CROFFLE_SKILL_REVIEW`, and `CROFFLE_SKILL_REVIEW_STEPS` are gone. The
   engine does not read them, and one left in `.env` has no effect and
   causes no error.

2. **On by default, set per bot (owner-directed; fields drafted).** Each bot
   has four settings:

   | Field | Default | Meaning |
   |---|---|---|
   | `memory` | on | Capture and Consolidation, the hourly cleanup included |
   | `skills` | on | Skill Learning |
   | `skill_steps` | 10 | successful tool steps in a chat before a review, 3 to 100 |
   | `auto_enable` | on | a new learned skill becomes active by itself (item 3) |

   `memory` and `skills` do not depend on each other. `skill_steps` and
   `auto_enable` matter only while `skills` is on and are kept while it is
   off.

3. **A new learned skill becomes active by itself (a setting: owner-directed;
   conditions drafted).** Only when all of this holds as the review is
   written:
   - `auto_enable` is on;
   - the bot's "Skills" approval is Auto, from its own settings or, without
     any, from `CROFFLE_APPROVAL_MODE`;
   - the skill is new and stands on its own.

   Otherwise it is stored disabled, as before. A "(proposed update)" to
   another skill always stays disabled, and so does an existing draft that a
   review improves. Skills the user or the agent made, and any that someone
   disabled, are never enabled this way. The activation is bound to that
   exact version like any other and recorded as approved automatically.

4. **Only from now on.** Turning `auto_enable` on, or "Skills" to Auto,
   enables no skill that already exists. Turning either off disables none.

5. **Off means never read.** While `memory` or `skills` is off, that review
   sends nothing of the bot. Turning it on again starts there: a turn whose
   message was sent before is never reviewed, even if its reply ended later,
   nor are turns that were still waiting when it was turned off. A review
   that is running when it is turned off writes nothing, though its model
   call may already have been made. Changing only
   `skill_steps` or `auto_enable` keeps the steps counted so far.

   Turning learning off deletes nothing. MEMORY, documents, and skills stay,
   active skills stay active, and without Consolidation expired notes stay
   in MEMORY.

6. **At once, without a restart.** The settings are the entry
   `bot.<id>.learning`, written by any active paired device with a
   `settings_changed` event. A review reads them before it sends anything
   and again, with the bot's "Skills" approval, in the transaction that
   writes. So an older review cannot write against a newer choice. A stored
   value that the engine cannot read means no learning for that bot, not the
   defaults.

7. **In the app and for the AI.** A bot's page in Bot settings has a section
   "Automatic learning". The routes are `GET` and `POST /api/ai/learning`,
   and always carry all four fields. Following
   [0104](0104-the-ai-manages-croffle-itself.md), the AI uses the same
   through `/manage` as `learning` and `set_learning`, and every request
   asks the user first.

8. **The upgrade starts at the present.** An engine that ran with
   `CROFFLE_IDLE_REVIEW=0` holds chat that nobody agreed to have reviewed.
   The engine cannot tell this from the database, so for every bot Capture
   starts after the newest message at the upgrade, also where it was on
   (migration `0063`).
   Skill Learning continues where it stood if it was on, and otherwise
   starts at the first start of the new version. The old values of the
   variables are not taken over.

Exact behavior is in [documents.md](../documents.md#automatic-learning).

## Alternatives considered

- **Keeping the variables as the default for bots without settings**, like
  `CROFFLE_APPROVAL_MODE`: not chosen. The owner asked to remove them, and a
  second place to look makes it harder to see why a bot learns.
- **Taking the old values over once at the upgrade**: not chosen. The engine
  would have to go on reading the removed variables. The cost is that an
  opt-out has to be made again, per bot (see Consequences).
- **One switch for everything**: not chosen. Memory and skills differ in
  cost and risk.
- **Letting `auto_enable` win over a Manual "Skills" approval**: not chosen.
  Someone who chose to see each skill first would no longer see it.
- **Enabling improvements too**: not chosen. The original stays active, so
  both would apply, and the original may be the user's own text.
- **Reviewing turns from the time it was off** after turning it on again:
  not chosen. What was said while it was off was said on the understanding
  that it is not reviewed.
- **Skill Learning off, or drafts only, by default**, as in 0090: replaced by
  the owner's direction.

## Consequences

- **More model calls by default.** Every bot now makes Skill Learning
  calls, on top of Capture, on its own AI account. There is no cap per day.
- **A learned skill can act without anyone having read it.** With the
  defaults, no one sees its text before later turns may follow it. It was
  written by a model from requests, replies, and step names alone, and a
  reply can repeat text that someone injected. The engine checks its form,
  not whether it is right or harmless. A skill grants no permission, but with
  approvals on Auto the actions it leads to do not ask either. Setting
  "Skills" to Manual or turning `auto_enable` off brings back the draft that
  waits to be read.
- **Whoever had turned learning off has to do it again**, per bot, after
  the upgrade. Until then new chat is reviewed. There is no engine-wide
  switch any more, and a new bot starts with everything on.
- Turns that were waiting for Capture at the upgrade are not remembered
  automatically.
- The app shows the settings but still no learned skills and no notice of
  one. The user finds and disables them by asking the bot.
- Any active paired device can change the settings of any bot, as for
  approvals.
- **Not verified:** nothing here has run against a real Codex or Claude Code
  CLI, and how good the learned skills are is unknown.

## Open questions

- Whether this ADR is accepted, above all whether "everything on" was meant
  to include that new skills become active by themselves.
- Whether the app should show learned skills, or say when one became active.
- Whether new bots should start from a default the user sets once.
- Whether the number of calls needs a cap.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
