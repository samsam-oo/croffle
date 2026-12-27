# 0036 — Guided sign-in, at least one model step, and models from the CLIs

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amended by [0234](0234-refresh-models-and-choose-a-custom-id.md)
  (proposed): item 4 also supports an explicit refresh, a resolved
  Claude default not separately listed and custom IDs in New bot.
- Amends, in part: [0025](0025-m7-ai-sign-in-from-chat.md) item 2 (how
  the sign-in dialog shows its progress);
  [0029](0029-per-conversation-model-choice.md) items 1 and 2 and its
  open question on presets (croffle now lists the models an account's
  CLI reports, instead of fixed preset lists);
  [0030](0030-remove-echo-provider.md) items 2 and 5 (how "not
  connected" is stored and what an emptied order becomes); and
  [0034](0034-ordered-account-and-model-steps.md) items 1, 3, 4, 5, 7,
  9, 11, 12, 13, and 14 (the step shape, "not connected" as `[]`, the
  fixed effort levels and Fast mode model list, and the layout of a
  step). The rest of each stands; their text is unchanged and keeps the
  earlier shape as history.
- Note: on 2026-12-20 the project owner said (summarized from Korean;
  owner-directed, not drafted defaults):
  - the sign-in had no loading stage in the middle and jumped straight
    to "connected"; it should feel like a setup wizard;
  - model names must not be hardcoded, and neither must efforts;
  - a bot can never be without a model choice; it must always have at
    least one;
  - the Bot AI model order design looked wrong (screenshots: a long
    inline row of account buttons next to the step number, two
    indistinguishable "Auto" controls below it, and, earlier, select
    arrows detached far from their values);
  - the account choices (screenshot: "All Codex accounts" opened as a
    list that made its card grow) must be a floating popup;
  - a Claude model listed as "Opus" should say which Opus (asked why it
    is not "Opus 5.5" and whether the name is hardcoded).
- These directions do not accept this ADR as a whole. The wizard's
  stages and timing, the unbound step and its wire shape, the migration,
  the `POST /api/ai/models` route and its data, where the lists come
  from in each CLI, how a label gets its version, the write-time and
  run-time Fast mode checks, and the new step layout and the popup's
  placement and keys are drafted for this change.
- Note (2026-12-20, later): the proposed
  [0040](0040-account-and-model-for-this-chat.md), after the owner
  asked to remove the AI switch from the chat header and to choose the
  account below the message field, amends item 8: "Model for this
  chat" becomes one "<account> · <model>" button that lists the
  accounts and then the chosen account's models, a model picked there
  runs on that account alone, and the header no longer reads "Not
  connected". The text below is unchanged.
- Superseded in part by:
  [0092](0092-default-model-in-settings-and-for-a-new-bot.md) (proposed):
  the Connect AI card and quick switch in items 2 and 8 are removed; a
  bot's account is chosen in Settings or when the bot is created.
- Amended in part by: [0105](0105-custom-select-menus.md) (proposed): the
  model select of item 7 is no longer native but opens croffle's own
  menu.

## Context

The sign-in dialog of [0025](0025-m7-ai-sign-in-from-chat.md) showed the
link and code and then switched to "… is connected" as soon as a poll
said so, often within the first second, so nothing on screen said what
was happening in between. [0034](0034-ordered-account-and-model-steps.md)
kept fixed preset model lists, fixed effort levels per provider, and a
fixed list of Fast mode models in the web client and the engine; they go
stale whenever a CLI or provider changes its models, and they claim
availability croffle never checked. It also let a bot store `[]`, so
removing the last step left Bot AI with nothing to choose from, and the
compact step layout of its item 14 put every account inline as a row of
buttons and showed model and effort as two bare "Auto" controls.

## Decision

1. **Sign-in as a guided setup (owner-directed: setup-wizard feel;
   stages and timing drafted).** The one sign-in dialog of chat and
   Settings lists its stages under "Sign-in steps" — "Prepare", "Sign
   in", "Verify", "Done" — with the current one marked, finished ones
   checked, the reached one marked stopped on a cancel or failure, and a
   spinner and text while croffle waits ("Starting sign-in…",
   "Verifying the connection…"; the spinner holds still for reduced
   motion). "Verify" stays visible for at least about 600 ms even
   when the engine reports success at once; no request is delayed for
   it, and once the account is connected the link and code are gone. A
   Claude code that the engine accepts but has not confirmed yet keeps
   the dialog verifying until the status changes. Cancel, retry, the
   errors, and what closing the dialog deletes are as in 0025; the
   dialog never says that a bot now uses the account (the chat's
   message of 0025 item 4 still does, only when it is true). The button
   and dialog names stay the same. No login API changes.
2. **At least one step (owner-directed: never without a model;
   shape drafted).** A bot's order always has at least one step. Besides
   the bound steps and the automatic step of 0034, a single **unbound
   Auto step** `{"provider":null,"account_id":null,"model":""}`, without
   effort or Fast mode, stands for "Auto, no account chosen yet". It
   runs nothing: a turn of such a bot writes `ai_started` and then
   `ai_failed` `unauthorized` like the "not connected" bot of 0030 item
   7, and croffle never routes it to some other account on its own. It
   appears only (a) for a bot without its own setting while
   `ai.default` is `null`, (b) where migration `0019_ai_auto.sql` finds
   a stored `{"steps":[]}`, and (c) where removing an account empties a
   bot's order (instead of `[]`, amending 0034 item 7 and 0030 item 5).
   The app treats it as "no provider": the Connect AI card offers both
   sign-ins, and choosing an account binds the step to it.
3. **Wire, storage, and migration (drafted).** `GET /api/ai` never lists
   a bot with no steps. `POST /api/ai/settings` refuses `[]`, an unbound
   step next to any other step, an unbound step with a model, effort, or
   Fast mode, and a `null` provider with an account (`400` `invalid`).
   `0019_ai_auto.sql` rewrites every stored `{"steps":[]}` to the
   unbound step in place, without events and keeping `updated_by` and
   `updated_at`. Because an effort may now be up to 32 characters (item
   5), `POST /api/ai/settings` accepts bodies and `bot.<id>.ai` holds
   values of up to 128 KiB (was 96 KiB in 0034 item 5), so 512 steps
   with long model IDs and efforts still fit; other bodies and settings
   keep their limits. A stored unbound step counts as the bot's own choice,
   as a stored `[]` did, so the first sign-in of 0025 item 4 never
   switches it; only a bot without a stored choice follows a switched
   `ai.default`. The default-provider and first-sign-in rules are
   otherwise unchanged.
4. **Models from the signed-in CLI (owner-directed: no hardcoded model
   names; mechanism drafted).** `POST /api/ai/models` `{"account_id"}`
   from an active device answers
   `{"models":[{"id","label","efforts","fast","default"}]}` for that
   account, read from its installed CLI's own control protocol — the
   Codex app-server's model list and Claude Code's `initialize`
   answer — without a prompt or a turn, in the account's own profile.
   `default` marks the model the CLI reports as its default, if any;
   `fast` and `efforts` are what the CLI reports for that model.
   `label` is the CLI's display name for it, else the ID (owner-directed:
   a versioned name; derivation drafted). Where Claude Code names a
   model by its family only, as the pinned 2.1.352 does ("Opus", with
   the version otherwise only in its `description`), the label adds the
   version of the row's `resolvedModel` when that is a
   `claude-<family>-<major>[-<minor>]` ID of the same family, an
   optional release date dropped ("Opus 5.5" for `claude-opus-5-5`).
   Without such an ID, a `description` that starts with the name and a
   version ("Opus 5.5 · …") gives that version, and only its numbers;
   its other text and prices are never shown. A name that is not the
   bare family (already versioned, or several words), a `resolvedModel`
   of another family, or a label that would fail the label checks keeps
   the reported name. The version is read from what the CLI reports,
   never from a list in croffle, and the `id` stays the value the CLI
   runs (`opus`). The
   engine keeps a bounded per-account cache in memory (10 minutes after
   a success, 15 s after a failure, one probe at a time per account,
   cleared by a new sign-in or removal of that account; 8 s per probe),
   and answers `409` `conflict` for an account that is not signed in
   and `503` `unavailable` when the CLI cannot answer. croffle ships no model
   list: when the CLI is missing, the account is signed out, or the
   CLI reports nothing usable, the app lists no models (only "Auto",
   the saved values, and in Settings a custom ID), never a fake list.
5. **Efforts from the CLI (owner-directed: no hardcoded efforts;
   rules drafted).** The levels offered for a model are the `efforts`
   the CLI reported for it; "Auto" (no model) is offered the levels of
   the model the CLI marks as default, and nothing else. The engine
   checks an effort only for shape — `^[a-z][a-z0-9_-]{0,31}$` and the
   secret guard, like a model — and no longer against fixed per-provider
   levels (replaces 0034 item 12's lists). A saved level the current
   list does not offer stays saved and shown. A level the model refuses
   fails like any CLI error (fallback before any text).
6. **Fast mode where the CLI reports it (owner-directed: no hardcoded
   availability; checks drafted).** The Fast mode toggle appears only
   for a model whose catalog entry has `fast` `true`, never for "Auto"
   (replaces 0034 item 13's fixed list). `fast` `true` needs a named
   model, on a step and in a chat override (unless the override keeps
   the saved model with `use_saved_model`). Turning Fast mode on in
   Settings is checked against the cached discovery outside the save's
   transaction: the step's account (for an automatic step, the first
   signed-in account of its provider) must be signed in and report Fast
   mode for that model, and a signed-out account, an unreported model,
   or unavailable discovery is refused (`400`
   `invalid`); a Fast mode already stored is not checked again. Before
   each attempt that asks for Fast mode, the engine checks that
   account's discovery again: when the CLI does not report Fast mode for
   the attempt's model, the model is "Auto", or discovery fails, the
   attempt runs at standard speed (Fast mode is not sent; no error or
   fallback), so a run never widens billing beyond what the CLI
   reported. A chat override that names another model without `fast`
   does not inherit the saved Fast mode. Fast mode still costs more and
   croffle still does not check the plan.
7. **Model order layout (owner-directed: the earlier layout looked
   wrong; layout drafted; amends 0034 items 11 and 14).** A step card's
   header line holds its number, "Primary" or "Fallback" (always
   visible), the account, and, with more than one card, "Move N up",
   "Move N down", and "Remove N"; below 640 px the account takes its own
   full-width row under that line so long names stay readable. The account is a
   quiet button "Account N: <current>" showing the account, its
   provider, and a chevron; it opens a compact floating popup aligned
   to it (owner-directed: floating; placement and keys drafted): a
   group "Account N" of buttons such as "Work (Codex)", one per line,
   the current one checked, and "All <provider> accounts" only for the
   sole or current step. The popup opens just below the button from its
   left edge, or above it when it does not fit below and there is more
   room above, stays within the visible Settings panel down to 320 px,
   scrolls a long list with the current account in view, and floats
   over the cards, so nothing grows or moves. A choice closes it, and so
   does Escape, which leaves Settings open and puts focus back on the
   button; a press outside or Tab and Shift+Tab out of it close it
   without moving focus. Arrow Down and Arrow Up (wrapping), Home, and
   End move focus among its choices, from the button too, without
   choosing. This replaces
   0034's inline row of every account beside the number and the tray
   drafted earlier in this change that grew its card. The line below
   starts at the same left edge: "Model N",
   the only native select, with its arrow beside its value; the effort
   button, whose visible text names what it is (for example "Auto
   effort"), so a model and an effort that are both "Auto" are told
   apart without separate captions, opening a group "Effort N" of level
   buttons in place; and, where the model reports it, the "Fast mode
   N" toggle. A "Custom model ID N" field sits under that line. The
   unbound step is a permanent "Primary" card whose account button
   reads "Choose an account" and offers every account; choosing one
   binds it. Like a new card before its account is chosen, it shows
   only the account button and a disabled "Model" ("Auto"), without
   effort, Fast mode, "Remove", moves, or "Add model" (a new card opens
   scrolled into view, its popup open and focus on its account button).
   The only saved step has no "Remove" button,
   also while a new card is being added. Switching between an "All
   <provider> accounts" step and its first signed-in account (the same
   account in practice) keeps model, effort, and Fast mode; another
   account of the same provider keeps the model but resets the effort
   to "Auto" and turns Fast mode off (its list may differ); another
   provider, or binding the unbound step, resets all three (amends 0034
   item 11). Model choices are "Auto", the account's reported models, and
   "Custom…" (a saved model not in the list shows as custom with its
   ID); while the list loads the page says "Loading models…", and when
   it is unavailable "Models unavailable.", while "Auto", the saved
   values, and a custom ID still work. A saved effort the list does not
   offer stays selected; a new model or custom ID keeps the effort and
   Fast mode only when the account's list offers them for it, else they
   return to "Auto" and off. Without any account, the page says "No
   accounts yet." and "Add one in AI Accounts." above the unbound card;
   the 0034 text "Not connected. Add a model to answer this bot." is
   gone because a bot is never empty.
8. **Chat choices (drafted).** "Model for this chat", "Effort for this
   chat", and "Fast mode for this chat" appear only once the first step
   has an account (for an automatic first step, the first signed-in
   account of its provider; never for the unbound step) and offer that
   account's reported models, levels, and Fast mode in the same way
   ("Loading models…", "Model list unavailable"; "Default" and "Auto"
   always work). A model picked for one chat does not take over a saved
   effort it does not list nor the saved Fast mode. "This chat only" is
   announced to screen readers only, and the picked control is shown
   filled, so the composer does not move. A choice ends when the first
   step's provider or answering account changes. For a bot with only
   the unbound step, the header reads "Not connected" and a "Use …"
   choice in the Connect AI card or the quick switch replaces that step
   with the chosen account at "Auto".

## Alternatives considered

- Keep the preset, effort, and Fast mode lists in croffle and update
  them with each pinned CLI: not chosen; the owner ruled out hardcoded
  names and efforts, and a list cannot know what one account offers.
- Ask the model by running a prompt: not chosen; it costs a turn and
  usage and its answer is not authoritative.
- A shared list across accounts or providers: not chosen; accounts can
  differ, and one account's list must not leak to another.
- Keep `[]` as "not connected" and add a hint: not chosen; the owner
  asked that a bot always has a model choice.
- Route an unbound step to any signed-in account automatically: not
  chosen; it would pick an account nobody chose and could widen billing.
- Native selects with visible "Account", "Model", and "Effort" captions
  in every card: drafted first in this change and replaced by the
  layout of item 7 before review; not evaluated with the owner.
- A delay on the requests to make the wizard visible: not chosen; only
  the display holds the verifying stage, the engine is never slowed.

## Consequences

- Model, effort, and Fast mode choices follow the installed CLIs and
  each account without a croffle release, and an account that offers
  no list still works with "Auto" and custom IDs.
- Opening a picker may start a short CLI process for that account (no
  turn, no prompt); a cold list shows a loading state first, and a
  cached list may be up to 10 minutes old.
- Older clients or scripts that post `[]` are refused; there is no
  "not connected" choice a device can save any more, only the unbound
  step.
- Turning Fast mode on needs a working discovery for that account at
  that moment, and a saved Fast mode silently runs at standard speed
  while discovery fails or no longer reports it.
- How the real CLIs report models, efforts, defaults, and Fast mode
  across versions and plans is unverified, apart from the pinned Claude
  Code's `initialize` answer asked offline (family-only names such as
  "Opus" with `resolvedModel` `claude-opus-5-5`); the automated tests
  use fake CLIs and synthetic lists only. A future naming scheme the
  label rule does not recognize shows the CLI's own name, unversioned.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether the 10-minute list cache fits, and whether the app should
  offer a manual refresh.
- Whether a step should warn when its saved model or effort is no longer
  in the account's reported list.
