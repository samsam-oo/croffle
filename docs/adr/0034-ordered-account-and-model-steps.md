# 0034 — Ordered account and model steps per bot

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  items 4 (the shape of `bot.<id>.ai`), 6 (one provider and model over an
  account list), and 7 (what an account removal does to a bot's order);
  [0025](0025-m7-ai-sign-in-from-chat.md) item 5 (what the quick switch
  saves); [0029](0029-per-conversation-model-choice.md) items 2 to 4 (one
  "Default model" per bot and the reach of a model for one chat); and
  [0030](0030-remove-echo-provider.md) items 2 and 5 (how "not
  connected" is stored and that a device cannot choose it); and
  [0024](0024-tonal-chat-app-design.md) item 1, only where its
  "generous spacing" would apply to the step and chat choices (item
  14). The rest of
  each stands; their text is unchanged and keeps the earlier shape as
  history.
- Amended in part by: [0053](0053-approval-settings-per-bot.md)
  (proposed), only where item 11 places "Model order" on the page "Bot
  AI": it now sits, unchanged, on a bot's page under Settings → Bot
  settings.
- Note: on 2026-12-20 the project owner pointed out that Bot AI's single
  "Provider" and "Default model" above an unrelated Codex → Claude
  account order made no sense, and asked to register models in order:
  first, second, third (summarized; owner-directed, not a drafted
  default).
- Note (2026-12-20, later): the project owner asked why there was no
  effort setting and said that every selector took far too much space,
  horizontal space above all, against the compact design; then asked for
  a Fast mode lightning toggle where a model supports it, and said that
  having every choice as a select looked awkward (summarized;
  owner-directed, not drafted defaults).
- These directions do not accept this ADR as a whole. That each step
  names one account and one model, the automatic step, the wire and
  storage shape, the validation, the migration, the reach of a model for
  one chat, the quick switch, the Settings layout, effort and Fast mode
  per step and for one chat, their wire fields and allowed values, and
  which choices are selects, buttons, or inline groups are drafted for
  this change.
- Note (2026-12-20, later): the proposed
  [0036](0036-guided-sign-in-and-models-from-the-clis.md), after the
  owner ruled out hardcoded model names and efforts, asked that a bot
  always have at least one model, and found the step layout wrong,
  amends items 1, 3, 4, 5, 7, 9, 11, 12, 13, and 14: a step may be the
  unbound Auto step `{"provider":null,"account_id":null,"model":""}`,
  `[]` is refused and migrated, an emptied order becomes that step,
  models, efforts, and Fast mode come from each account's CLI instead
  of fixed lists (efforts checked only for shape), the
  `POST /api/ai/settings` body and `bot.<id>.ai` limits rise to
  128 KiB, and a card's account opens a short list under its button
  instead of an inline row, beside a self-naming effort button ("Auto
  effort"). The text below is unchanged.
- Note (2026-12-20, later): the proposed
  [0040](0040-account-and-model-for-this-chat.md), after the owner
  asked to remove the AI switch from the chat header, amends items 9,
  10, and 14: `ChatModel` gains `account_id`, with which a message runs
  on that account alone without fallback (without it, item 9 stands);
  the quick switch of item 10 no longer opens from the header, only
  from the Connect AI card's "More accounts", and saves as described
  there; and the chat's model is no longer a native select but part of
  one "<account> · <model>" button. The text below is unchanged.
- Superseded in part by:
  [0092](0092-default-model-in-settings-and-for-a-new-bot.md) (proposed):
  the quick switch of item 10 and the Connect AI card are removed; the
  order is changed only in Settings.
- Amended in part by: [0105](0105-custom-select-menus.md) (proposed): the
  model select of item 14 is no longer native but opens croffle's own
  menu.
- Amended in part by [0300](0300-calm-floating-chat-layout.md) (proposed):
  on wide screens "Effort for this chat" and Fast mode of item 14 are in the
  chat header with the model.
- Amended in part by:
  [0147](0147-one-model-list-and-a-guarded-default.md) (proposed): besides
  the body of item 5, `POST /api/ai/settings` takes one that sets the default
  of a bot nothing can answer.

## Context

Since M6 a bot stored `{provider, model, accounts}`: one provider and
one model on top, and below them an ordered account list whose later
entries could belong to the other provider and then ran with their CLI's
default model. Settings showed "Provider", "Default model", and
"Accounts in order" as three separate controls, so an order such as
"Codex, then Claude" had no way to say which model the Claude account
should use, and the model shown on top silently did not apply to part
of the order.

## Decision

1. **Steps (owner-directed: ordered models; shape drafted).** A bot's AI
   is an ordered list of **steps**, tried first to last. Each step is
   `{provider, account_id, model, effort?, fast?}`: `provider` `codex`
   or `claude`, `account_id` an AI account of that provider, `model`
   `""` ("Auto": croffle passes no model, as in 0029 item 1) or an ID
   that follows the existing model rule, secret guard included, and the
   optional `effort` and `fast` of items 12 and 13. There is no
   bot-wide provider or model any more; the bot's "provider" where the
   app still needs one (header, Connect AI card, model for this chat) is
   the first step's provider.
2. **Explicit order (drafted).** Every step names an existing account
   whose provider equals the step's provider. The same account may appear
   in several steps with different models; a step identical to an
   earlier one (same account and model, whatever its effort or Fast
   mode) is refused. Steps may mix providers in any order.
3. **Automatic step (drafted).** A single step with `account_id` `null`
   means every account of its provider, oldest first, all with that
   step's model. It covers bots that follow `ai.default` and migrated M6
   choices that never named accounts, and Settings offers it as "All
   <provider> accounts" only while it would be the only step; a list that
   mixes it with other steps is refused.
4. **Not connected (drafted).** `[]` is "not connected": the bot has no
   AI and chat to it fails `unauthorized` as in 0030 item 7. Unlike 0030
   item 2, a device may now save `[]` by removing every step.
5. **Wire and storage (drafted).** `GET /api/ai` lists each bot as
   `{bot_id, steps}`, and `POST /api/ai/settings` takes exactly
   `{bot_id, steps}`; the older `{provider, model, accounts}` is refused,
   with no compatibility mode. The setting `bot.<id>.ai` stores
   `{"steps":[…]}`. A list holds at most 512 steps, more than the
   roughly 269 accounts the old 1 KiB body could order, so every migrated
   order stays savable; for that, `POST /api/ai/settings` alone accepts
   bodies up to 96 KiB (others stay at 1 KiB, a larger body gets `413`)
   and `bot.<id>.ai` alone may hold up to 96 KiB (other settings stay at
   16 KiB). A bot without its own setting behaves as one automatic step
   of `ai.default`'s provider with model `""`, or `[]` when `ai.default`
   is `null`; `ai.default` is still written only by the seed and the
   first sign-in. Any invalid step or shape, a missing account, a
   provider that does not match the account, an identical repeat, or an
   automatic step that is not alone gets `400` `invalid`, and nothing is
   saved.
6. **Migration (drafted).** `0018_ai_steps.sql` rewrites every stored
   `bot.<id>.ai` in place, without events and without changing
   `updated_by` or `updated_at`, and leaves `ai.default` and
   `ai.first_sign_in` as they are: a `null` provider becomes `[]`; a
   provider with an empty account list becomes one automatic step of
   that provider with the old model; an explicit list becomes one step
   per existing account in the same order, with the account's provider,
   the old model for accounts of the old provider, and `""` for the
   others (which is what they ran with). IDs of accounts that no longer
   exist are dropped, and a list left empty becomes `[]`. Nothing is
   widened, truncated, or reordered: an order that would need more than
   512 steps (not possible through the old 1 KiB body) stops the
   migration with an error instead of being cut.
7. **Account removal (drafted).** Removing an account drops every step
   that names it, in the same transaction as before (0021 item 7), with
   one `settings_changed` event per changed bot by the removing device.
   The remaining steps keep their order and models; a list that becomes
   empty leaves the bot not connected (`[]`), never an automatic step. An
   automatic step is unaffected because it names no account.
8. **Running a turn (drafted; fallback rules of 0021 item 6 unchanged).**
   The engine expands the steps into attempts in order, an automatic step
   into its provider's accounts oldest first (inside the engine,
   `data::choices` returns each attempt's account, provider, model,
   effort, Fast mode, and zero-based step index, without touching any
   profile). Signed-out
   accounts are skipped (an account found signed out is not asked again
   for its later
   steps in that turn); an attempt that fails before any text or tool
   call hands over to the next with an `ai_fallback` event whose text is
   still `<provider>:<account id>`; after any text, tool call, or timeout
   there is no retry. A provider session stays keyed by chat and account,
   so a later step on the same account with another model resumes that
   session with its own model, effort, and Fast mode. The idle review
   uses the same attempts, models, efforts, and Fast modes, never a
   chat's override.
9. **Model for this chat (drafted; amends 0029 items 3 and 4).** A
   `SendChat.model_override` replaces the model, effort, or Fast mode of
   the first step only (of every account of an automatic first step),
   and only while its provider equals the first step's provider;
   otherwise it is ignored. Later steps keep their own settings, even of
   the same provider. A later attempt that the override makes identical
   to an earlier one (same account and model) is dropped, so no
   identical model is tried twice. `ChatModel` gains `optional string
   effort = 3`, `bool use_saved_model = 4`, and `optional bool fast =
   5`: an absent effort follows the first step's, `""` is Auto, and any
   other value must be one of the provider's levels (item 12);
   `use_saved_model` is valid only with an empty model and an effort or
   Fast mode present, and keeps the first step's model, so effort and
   Fast mode can be changed alone. Fast mode follows item 13. A message
   without these fields encodes exactly as before, and older overrides
   mean what they meant. The picker under the composer shows "Default ·
   <first step's model>" and ends a temporary choice when the first
   step's provider changes.
10. **Quick switch (drafted; amends 0025 item 5).** Choosing an account
    in the chat header's "AI for <Bot>" saves at once for that bot:
    choosing the account already answering changes nothing; an account
    that already has a step has its first such step moved to the front,
    keeping every other step in order; another account gets a new first
    step in front of the existing steps, with the current first step's
    model, effort, and Fast mode when it has the same provider and
    "Auto", no effort, and Fast off otherwise. An
    automatic step is first written out as one step per current account
    of its provider, keeping its model, effort, and Fast mode, so no configured fallback is
    lost. A switch that would need more than 512 steps is not saved and
    says so. The Connect AI card's "Use …" buttons save the same way.
11. **Settings (drafted).** Bot AI has no "Provider", "Default model",
    or separate account order any more; one heading "Model order" holds
    raised, numbered cards tried top to bottom, the first "Primary" and
    the others "Fallback". Each card has "Account N" (the account and its
    provider, for example "Work (Codex)"), "Model N" ("Auto", the
    provider's presets, or "Custom…" with "Custom model ID N" below),
    "Effort N", and, where the model supports it, "Fast mode N", laid
    out as in item 14, and "Remove N" at its top right; with more than
    one card, "Move N up", "Move N down",
    and a drag handle reorder them (touch screens keep the arrows; small
    touch screens show no handle). "Add model", hidden while a new card
    is open, opens an unsaved card at "Auto" with its account chooser
    focused; the card is saved once its account and model differ from
    every other card (an account that already has "Auto" asks for
    another model first), up to 512 models. An automatic list is first
    written out as one step per account of its provider, keeping its
    model, effort, and Fast mode; while that provider has no account yet, the page says so for
    that provider rather than dropping the step. Changing a card's
    account to the other provider resets that card's model to "Auto",
    its effort to "Auto", and Fast mode to off; reordering and changing
    its account within the provider keep all three, a model change keeps
    the effort when the new model lists that level (else "Auto"), and a
    model without Fast mode turns Fast mode off. Each change is saved at
    once with the existing autosave,
    error, retry, and conflict handling
    ([0026](0026-settings-window-and-autosave.md)); an identical repeat
    is refused with a message and not saved. Under several cards a note
    reads "Fallbacks run only before a reply starts. Chat overrides
    change only the primary model, effort, and Fast mode."; a single
    card shows only the second
    sentence and an empty list none. An empty list reads "Not
    connected. Add a model to answer this bot.", or "No accounts yet"
    when no account exists. The settings search finds the list as
    "Model order" and focuses its first account, or "Add model" when the
    list is empty.
12. **Effort (owner-directed: an effort setting; values drafted).** A
    step's `effort` is absent for "Auto" (croffle passes none and the
    CLI uses its default), or one lowercase level of its provider: Codex
    `none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`, `ultra`,
    `persistent`; Claude Code `low`, `medium`, `high`, `xhigh`, `max`
    (from the pinned CLIs' help and Codex's model list). `null`, `""`,
    another provider's level, other case, and any other text are
    refused (`400` `invalid`); there is no custom effort. Steps saved
    before efforts existed have none and are not migrated. Claude Code
    gets `--effort=<level>`, Codex the turn's `effort`; neither gets
    anything for Auto, except that a resumed Codex thread which reports
    an effort carried over (for example from an earlier chat override)
    gets its model's default level from Codex's model list instead, so
    Auto never keeps a stale level; without that default the attempt
    fails before the turn and falls back. The pickers offer the levels the pinned Codex
    lists for a preset model (every Codex level for a custom one) and
    all Claude Code levels, and still show a saved level a model does
    not list. Which levels a model really accepts is up to the
    provider, as with presets; a refused level fails like any CLI error
    (fallback before any text). The limits of item 5 still hold every
    step at its longest.
13. **Fast mode (owner-directed: a lightning toggle where supported;
    details drafted).** A step's `fast` is `true` or absent (off; `false`
    is stored as absent, `null` and non-booleans are refused). It is
    allowed only for a model on a fixed list: Codex `gpt-6.3-astra`,
    `gpt-6.2-sol`, `gpt-6.2-astra`, `gpt-6.1-terra`, `gpt-6.1-sol`,
    `gpt-6-astra`, `gpt-6-sol`, `gpt-6-luna`, `gpt-5.6-sol`,
    `gpt-5.6-terra`, `gpt-5.6-luna`, `gpt-5.5` (the models the pinned
    Codex lists with the `priority` service tier); Claude Code `opus`,
    `claude-opus-5-5`, `claude-opus-5`, `claude-fable-5-2`. "Auto" and
    every other model never run fast: `fast` on such a step, or `fast:
    true` with such a model named in a chat override, is refused; a
    saved or inherited Fast mode whose effective model no longer
    qualifies is dropped for that attempt, which then runs at standard
    speed. Codex gets `serviceTierForTurn: "priority"` on that turn only,
    Claude Code `--settings={"fastMode":true}`; a Claude Code run with
    Fast mode lets the CLI check with its provider whether Fast mode is
    available (other non-essential traffic stays off by separate
    switches), every other run keeps all of it off. Nothing
    turns Fast mode on by itself. Fast mode costs more (Claude Code bills
    it at higher per-token rates from usage credits; Codex uses more of
    the plan's allowance or credits), and croffle does not check whether
    an account's plan allows it. In a chat override, an absent `fast`
    inherits the first step's when the effective model qualifies, and
    `false` turns it off for that message. Settings and chat show it as
    a toggle button with a lightning icon, pressed while on ("Fast mode
    N", "Fast mode for this chat"), and no button for a model without it;
    choosing such a model clears the toggle, and nothing re-enables it.
14. **Compact choices (owner-directed: compact, and fewer selects;
    layout drafted).** Only the model stays a native select, in a Bot AI
    card and under the composer; it is as wide as its current value plus
    its arrow (never stretched to fill a row or column), with small
    padding, a long value truncated at a maximum width, and a 44 px
    target on touch screens. The account is a quiet text button in the
    card's header line, beside the step number and the actions, showing
    the account and its provider with a small edit icon; pressing it
    opens the accounts inline in the card as buttons, the current one
    pressed ("Account N" names the button and the group), and choosing
    one or Escape closes them with focus back on the button. On a phone
    the account takes the place of the "Primary"/"Fallback" text, which
    stays available to screen readers. Effort, in Settings and under the
    composer, is a quiet button with a gauge icon and the current level
    ("Effort N" or "Effort for this chat", then the level), no arrow;
    it opens a small wrapping group of buttons in place ("Auto" and the
    provider's levels, for example "Low" and "High"; in chat first
    "Default", which follows the saved effort), the current one pressed,
    closed by a choice or Escape without leaving Settings. No other
    dialog or menu opens. Model, effort, and the Fast toggle share the
    line below the header and wrap naturally down to 320 px, without
    separate visible labels where the control already says what it is,
    and the card and list use less padding and gap. Under the composer,
    "Model for this chat" and "Effort for this chat" each return to
    Default on their own, and one "This chat only" marks the composer
    while either or Fast mode differs from the saved step. Adding an
    account in AI Accounts keeps its "Provider" select.

## Alternatives considered

- Keep one bot-wide provider and model and add a model per fallback
  account: not chosen; the top-level choice would still look like it
  governs the whole order.
- A model list per provider instead of per step: not chosen; it cannot
  express "Claude with Opus, then Codex, then Claude with Sonnet". Not
  evaluated in depth.
- Keep accepting `{provider, model, accounts}` next to `steps`: not
  chosen; pre-release, and every client ships with the engine.
- Every choice of a step as a full-width select in equal columns: the
  first layout of this ADR; the owner found it too wide and awkward.
- A free-text or custom effort: not chosen; the CLIs take fixed levels,
  and a typo would only surface as a failed turn.
- Fast mode on every model, or turned on automatically: not chosen; it
  costs more and the CLIs ignore or refuse it on other models.
- Allow an automatic step next to explicit ones: not chosen; it would
  hide which accounts run in which order and could widen silently when
  accounts are added.

## Consequences

- One order shows exactly which account runs with which model, and a
  removal or migration never widens a bot to accounts nobody picked.
- A device can now set a bot to "not connected" by removing every step.
- Older clients or scripts that post `{provider, model, accounts}` are
  refused until updated.
- Events still do not record which model, effort, or Fast mode
  answered; a fallback names only the provider and account.
- A Fast mode step or chat choice can cost noticeably more than the
  same turn at standard speed, also on a fallback attempt that already
  has it saved.
- How the real CLIs answer an unknown model, an effort a model does not
  take, or Fast mode on a plan without it, and whether a resumed session
  really switches model, effort, or speed, stays unverified as in 0029;
  the automated tests use fake CLIs only.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether a step should be able to name "every account of a provider"
  next to explicit steps.
- How to keep the effort levels and the Fast mode model list current
  when the pinned CLIs or providers change them.
