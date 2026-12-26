# 0147 — One model list, and a default saved only over what was seen

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24 (summarized from Korean): the user asked what
  else could be improved, was shown these points, and said to make the
  improvements: a time limit and a retry when saving gets no answer, showing
  the saved result at once, noticing a change made on another device, and, as
  a further idea, the models of every account in one list.
- Drafted for this change and not approved individually: everything specific
  below, namely the grouping and order of the list, the request and response,
  what counts as a conflict, the 12 seconds, no automatic retry, and what is
  shown after each outcome.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Supersedes, in part:
  [0137](0137-select-a-bots-default-model-in-chat.md) item 2, only its two
  fields "AI account" and "Model", and item 6, only that the dialog saves the
  whole order with the existing request and shows it after loading the AI
  state again. The button, "Set default", what becomes of saved steps
  (item 4), and the rest of 0137 stand.
- Amends, in part: [0034](0034-ordered-account-and-model-steps.md) item 5,
  only that `POST /api/ai/settings` takes no other body than `{bot_id, steps}`.

## Context

With [0137](0137-select-a-bots-default-model-in-chat.md) the dialog asked for
an account and then for a model, in two menus. To save, it read the bot's
order, put the choice in front, and sent the whole order back. Between the
two requests another device could save an order, which was then lost. A
request without an answer kept the dialog busy with no end, and when the
order was saved but the state could not be loaded again, the chat still
offered "Select model".

## Decision

1. **One list.** The dialog "Select model" lists every signed-in account,
   oldest first, as a group named like "Work (Codex)", each with "Auto" and
   the models its own CLI reports. It is one scrolling list of radio buttons.
   Nothing is chosen in advance, and choosing one saves nothing; only "Set
   default" does. "New bot", the account and model button of a direct chat,
   and Settings keep their controls.

2. **A request that names what was seen.** `POST /api/ai/settings` also takes
   `{"bot_id","expected_steps":[…],"default_model":{"account_id","model"}}`,
   with `expected_steps` the bot's order as the dialog shows it, in the form
   of `GET /api/ai`, and `""` for "Auto". It is a body of its own: `steps`
   may not stand beside it. The limit of 128 KiB, the route, and who may call
   it are the same, and the body `{bot_id, steps}` with its answer
   `{"ok":true}` is unchanged.

3. **The engine checks and merges in one transaction.** It answers `conflict`
   and saves nothing when the bot's effective order is not `expected_steps`,
   when the chosen account is not signed in, or when a saved step can already
   be answered. The request therefore only sets up a bot that nothing can
   answer, and never replaces a working default. Otherwise the engine, no
   longer the app, puts the choice first and keeps the saved steps by the
   rules of 0137 item 4, 512 steps included. It answers
   `{"ok":true,"steps":[…]}` with the whole saved order.

4. **The result shows at once.** The app takes the order from the answer,
   closes the dialog, and loads the AI state again in the background. That
   load failing does not undo what is shown, and a load begun before the save
   does not put the old order back.

5. **A failure ends, and the user retries.** The app waits at most 12 seconds
   for the answer. After any failure the dialog is usable again, keeps the
   choice, and says what happened; "Set default" tries again, and nothing is
   sent again by itself. Without an answer the order may or may not have been
   saved, and the dialog does not claim either. In every case the app loads
   the AI state again in the background: if it shows the choice as the bot's
   default, the choice counts as saved; if another device set up the bot
   with something else, that order stays, and the user can close the dialog.

6. **Nothing else changes.** No migration, no new route, no change to
   `GET /api/ai`. Settings still saves whole orders without this check.

## Alternatives considered

- Reading the order again just before saving: not chosen; it shortens the gap
  between the two requests but does not close it.
- A revision number for each order: not chosen; `GET /api/ai` would have to
  carry it, and comparing the order itself needs no new state.
- The same check for "Model order" in Settings: not part of this change.
- Trying again automatically after a time-out: not chosen; the first request
  may have been saved, and the user should decide.
- Saving as soon as a model is pressed: not chosen; the choice is for all of
  the bot's chats, and 0137 keeps an explicit "Set default".

## Consequences

- One choice instead of two, with every account's models side by side. With
  several accounts and many models the list is long and has to be scrolled.
- An order saved on another device between opening the dialog and "Set
  default" is kept.
- After a time-out the first request may still have been saved. A second try
  is then a `conflict`, not a duplicate step, and the loaded state shows the
  saved default.
- An app that sends the new body needs an engine that knows it; an older
  engine refuses it as `invalid` and saves nothing.
- Two devices editing "Model order" in Settings at the same time can still
  overwrite each other.

## Open questions

- Whether this ADR is accepted, and whether the drafted parts stay.
- Whether "Model order" in Settings should get the same check.
