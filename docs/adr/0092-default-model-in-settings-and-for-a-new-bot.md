# 0092 — Default model in Settings, and a model for a new bot

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Amended by [0234](0234-refresh-models-and-choose-a-custom-id.md)
  (proposed): item 4 adds refreshing the list and entering a custom ID.
- Note: on 2026-12-22 the user asked (summarized from Korean) to remove
  the "Connect AI" screen entirely, to offer setting the default in
  Settings instead when there is no model, and to let the model be chosen
  when a bot is created.
- Drafted for this change and not approved by the owner: everything else
  below, namely the button's wording, place, and conditions, the New bot
  dialog's choices, and the request shape.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0025](0025-m7-ai-sign-in-from-chat.md) item 1 (the "Connect AI" card),
    what was left of the quick switch of item 5, and the "Getting started"
    hint of item 6. The sign-in dialog, the login API, and the first-login
    switch stand.
  - [0032](0032-at-a-glance-ui-and-first-view-review.md) items 4 and 5 (its
    two examples). The first-view review stands.
  - [0034](0034-ordered-account-and-model-steps.md) item 10 (the quick
    switch).
  - [0036](0036-guided-sign-in-and-models-from-the-clis.md) items 2 and 8,
    only where the card or the quick switch offers accounts.
  - [0040](0040-account-and-model-for-this-chat.md) items 1 and 6, only
    where the card and its "More accounts" still save for the bot.
  - [0059](0059-phone-chat-in-the-visible-screen.md) item 3, last sentence
    (the card's height).
  - [0063](0063-group-chat-bots-with-direct-chat-tools.md) item 4, only for
    the card.
- Amends [0016](0016-m2-core-pairing-events-chat-approvals.md) item 5:
  `POST /api/bots` takes an optional `ai`.
- Amended in part by:
  [0085](0085-lead-answers-and-may-bring-in-others.md) item 10
  (proposed; owner-directed on 2026-12-22), only in item 3: the account
  and model button, effort, and Fast mode exist only in direct chats. In
  a group chat the button of item 2 stays, for the one bot the message
  addresses; otherwise nothing stands there.
- Superseded in part by:
  [0137](0137-select-a-bots-default-model-in-chat.md) (proposed;
  user-directed on 2026-12-24): "Set default model in Settings" of item 2
  becomes "Select model", which opens a dialog in the chat that saves the
  bot's default, so "A chat never saves a bot's default" in item 1 no longer
  holds. "Sign in to AI in Settings" and the rest stand.

## Context

A chat whose bot had no AI showed a large card with sign-ins and accounts,
and a hint in the list pointed to it. The same choices, saved for the same
bot, already existed in Settings, so there were two places to set a
default, and the card stood where the conversation belongs. A new bot
could get its model only after it had been created.

## Decision

1. **No "Connect AI" (user-directed).** The card, its "More accounts"
   dialog, and the "Getting started" hint are gone, in direct chats, group
   chats, and drafts. A chat never saves a bot's default.

2. **One quiet button instead (user-directed: point to Settings; details
   drafted).** Where the account and model button stands under the message
   field, a bot that nothing can answer shows one small button:
   - "Set default model in Settings", while any account is signed in,
     opens that bot's page in Settings, with its "Model order";
   - "Sign in to AI in Settings", while none is, opens "AI Accounts".

   It appears only once the AI state is loaded, and not while a fallback
   answers. In a group chat it is for the bot the message addresses; it
   gives the group no model choice, which
   [0085](0085-lead-answers-and-may-bring-in-others.md) item 10 rules out.
   "Default" means the bot's own "Model order"; there is no new
   engine-wide setting.

3. **The rest stays.** Once an account answers, the account and model
   button, effort, Fast mode, and its "Add account" and "Sign in <account>
   again" work as in 0040. A message that no account could answer fails
   with "No AI account could answer. Check AI Accounts and the bot’s
   default model in Settings."

4. **A model for a new bot (user-directed; details drafted).** "New bot"
   optionally takes one signed-in account and then "Auto" or a model that
   account's CLI reports. Nothing is chosen at first; without a choice the
   bot follows the engine's default as before, and a bot can be created
   while there is no account. Effort, Fast mode, and fallbacks are set in
   "Model order" afterwards. The new bot opens in a draft as in
   [0074](0074-flat-chats-folders-and-a-helper-model.md).

5. **Contract.** `POST /api/bots` takes
   `{"name","ai"?:{"account_id","model"}}` and still answers `201`
   `{"session_id"}`. `model` is `""` for Auto. The provider is not sent;
   the engine takes it from the account. The choice is stored as the bot's
   only step in the same transaction as the bot, followed by a
   `settings_changed` event. A malformed `ai` (`null` included) or model
   and an unknown account are `400` `invalid`, an account that is not
   signed in is `409` `conflict`, and neither creates a bot. Without `ai`
   nothing is stored for the bot's AI. No migration.

## Alternatives considered

- A smaller card, or a line above the messages: not chosen; the user asked
  for the screen to go, and the button stands where the model is shown
  anyway.
- One default model for the whole engine: not chosen; each bot already has
  its "Model order", and bots without one follow the engine's default
  provider.
- Creating the bot first and saving its model with a second request: not
  chosen; a failure in between would leave a bot without the chosen model.
- Choosing an account in advance in "New bot": not chosen; it would decide
  which vendor gets the bot's chats without the user choosing it.

## Consequences

- A bot's default is changed in one place, Settings; "New bot" only sets
  the first one.
- The first sign-in takes one step more: Settings opens before the
  sign-in dialog.
- A signed-out account behind an answering fallback is no longer pointed
  out above the messages. The account list under the message field and
  "AI Accounts" show it.
- A bot created with a model has its own choice, so the first-login switch
  of 0025 does not apply to it.
- An engine from before this change refuses a request with `ai`; without
  one the request is as before.

## Open questions

- Whether this ADR is accepted.
- Whether "New bot" should also offer effort, Fast mode, or fallbacks.
