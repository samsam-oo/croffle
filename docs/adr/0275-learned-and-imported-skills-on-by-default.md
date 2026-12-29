# 0275 — Learned and imported skills on by default

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (summarized from Korean): skills that were
  imported should be on automatically, and learned skills should be on by
  default as well.
- Only that is the owner's. Everything else below is drafted for this change
  and not approved individually: that the bot's "Skills" approval no longer
  matters for either, that nothing existing is migrated, that `auto_enable`
  stays as the way to opt out, that proposed updates and skills over 8 KiB
  stay disabled, what the stored record says, and the texts in the app.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0109](0109-automatic-learning-on-by-default-and-set-per-bot.md) item 3,
    only the condition that the bot's "Skills" approval is Auto, and its
    rejected alternative "Letting `auto_enable` win over a Manual "Skills"
    approval";
  - [0201](0201-import-a-bot.md), only "Start every imported skill disabled";
  - [0255](0255-long-bot-imports.md) item 4, only "Import every skill
    disabled".
- Amends, in part: [0053](0053-approval-settings-per-bot.md) item 1 (the
  `skills` category decides `/skill enable` alone again) and
  [0039](0039-agent-history-task-skill-and-node-tools.md) item 5 (an
  activation can also come from a bot import).
- Unchanged: `/skill create` and skills saved from a Dream idea start
  disabled, `/skill enable` asks on Manual, any edit disables a skill, and a
  skill grants no permission.

## Context

A bot import left every skill disabled, although the user had just reviewed
and selected each one. A bot moved to croffle could not do what it did before
until each skill was enabled in a chat. A new learned skill became active only
while the bot's "Skills" approval was Auto. On Manual it waited as a draft
without a card, so few people would have found it.

## Decision

1. **Imported skills are on.** Every skill that the user selects in the import
   review is enabled when the bot is created, for every source and for files
   from this device or a node. The confirmed selection is the approval, for
   exactly the imported text. The bot's "Skills" approval does not matter. The
   review says before confirming that selected skills will be on.
2. **All or nothing.** The bot, its documents, and the activations commit in
   one transaction. If anything fails, nothing is left.
3. **A skill over 8 KiB stays disabled.** The limit for enabling a skill does
   not change. The review marks each such skill before confirming, and the
   user can shorten it there or ask the bot later.
4. **New learned skills are on, also on Manual.** A new skill of its own is
   enabled as the review writes it, while the bot's `auto_enable` ("Turn on
   new skills", on by default) is on. With it off, the skill waits as a
   disabled draft. A "(proposed update)" to another skill, a draft that a
   review improves, and a skill that somebody disabled stay disabled.
5. **The same binding as before.** Both use the activation of `/skill enable`:
   it holds for one version, and any edit ends it. The stored approval row can
   name only a device, so its text says who decided: for an import, that the
   user selected and confirmed this text; for a learned skill, that it was
   automatic and no user has reviewed or approved it. Neither shows a card.
6. **Only from now on.** Skills that were imported or learned before stay as
   they are.

## Alternatives considered

- **Asking once more for each imported skill on Manual.** Not chosen: the user
  has just reviewed the same text, and the owner asked for it to be automatic.
- **Raising the 8 KiB limit for imported skills.** Not chosen: 0255 keeps it so
  that an approval can always show the whole text.
- **Enabling proposed updates too.** Not chosen, as in 0109: both versions
  would apply at once, and the original may be the user's own text.
- **Removing `auto_enable`.** Not chosen: with the approval condition gone, it
  is the only way to keep learned skills as drafts.
- **Enabling existing drafts at the upgrade.** Not chosen: some were left
  disabled on purpose, and the engine cannot tell which.

## Consequences

- **Imported text from another tool reaches the prompt without a separate step
  to enable it.** Titles and summaries go to the AI provider with every
  message, and the bot may follow a body from its first turn. The review
  before the import is the only check by a person. The engine checks form,
  size, and credential-shaped text, not whether a skill is harmless. A skill
  grants no permission, but where the bot's approvals are Auto, what it leads
  to does not ask either.
- **On Manual, a skill that a model wrote can steer later turns before anyone
  reads it.** Turning off "Turn on new skills" is now the only way back to
  drafts. Whoever set "Skills" to Manual for that has to do so after the
  upgrade.
- A message lists at most 32 active skills and 8 KiB, by ID. In a large import
  the later ones, and skills learned after it, are active but not listed; the
  bot finds them only with `/skill list`.
- Bot profile → Skills shows which skills are enabled. There is still no
  notice when a learned skill becomes active.
- Not run against a real AI CLI.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether the app should say when a learned skill became active.
- Whether the limit of 32 listed skills suits large imports.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
