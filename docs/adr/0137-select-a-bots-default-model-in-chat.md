# 0137 — Select a bot's default model in chat

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24: on a phone the button "Set default model in
  Settings" is too long; a short "Select model" replaces it and opens the
  selection right in the chat.
- Drafted for this change and not approved by the owner: everything specific
  below, namely using it at every width, the dialog with its fields and
  wording, saving the choice as the bot's default for all its chats, what
  becomes of the saved steps, and how a failure is shown.
- Implementation: this record states the contract. It does not say that the
  contract is implemented or tested.
- Supersedes, in part:
  [0092](0092-default-model-in-settings-and-for-a-new-bot.md) item 2, only
  its button "Set default model in Settings", and the sentence "A chat never
  saves a bot's default" of item 1. "Sign in to AI in Settings", when a
  button is shown, and the rest of 0092 stand.
- Amends, in part: [0085](0085-lead-answers-and-may-bring-in-others.md)
  item 10, only that a bot's saved default is changed nowhere but in
  Settings, and what its remaining button opens. A group still has no model
  choice of its own.
- Superseded in part by:
  [0147](0147-one-model-list-and-a-guarded-default.md) (proposed): the two
  fields of item 2 become one list of every account's models, and in item 6
  the engine, not the app, merges the choice into the order, through a second
  body of the same route that refuses an order changed meanwhile. The rest
  stands.
- Amended in part by [0300](0300-calm-floating-chat-layout.md) (proposed): on
  wide screens the button is in the chat header.

## Context

When an account is signed in but none can answer a bot,
[0092](0092-default-model-in-settings-and-for-a-new-bot.md) shows one button
under the message field that opens the bot's page in Settings. Its label is
long for a phone, and it takes the user out of the chat for a choice of two
fields that "New bot" already offers.

In a group chat every bot answers with its own saved default, and
[0085](0085-lead-answers-and-may-bring-in-others.md) item 10 rules out any
choice for that chat alone. Whatever the button opens there has to change
the bot's default, and say so.

## Decision

1. **"Select model" opens a dialog in the chat.** The button stands where
   "Set default model in Settings" stood and under the same conditions: the
   AI state is loaded, some account is signed in, and no step of the bot,
   fallbacks included, can be answered. This holds in direct chats, group
   chats, and drafts. In a group it is for the one bot the message
   addresses; with several there is no button. Without any signed-in account
   "Sign in to AI in Settings" stays as it is.

2. **It sets the bot's default, not a choice for the chat.** The dialog
   "Select model" names the bot and says that the choice becomes its default
   in all its chats. It has the fields of "New bot": "AI account" with the
   signed-in accounts, then "Model" with "Auto" and the models that
   account's CLI reports. Here an account is required, and none is chosen in
   advance.

3. **Only "Set default" saves.** It is disabled until an account is chosen;
   "Cancel" changes nothing. Saving stays in the chat, and the account and
   model button then appears in a direct chat as usual. In a group nothing
   takes the button's place.

4. **Saved steps are kept.** The choice becomes the first step of the bot's
   "Model order", and the steps already there follow as fallbacks:
   - the "Choose an account" step is replaced;
   - an "All … accounts" step, which can only stand alone, becomes one step
     per account of that provider, keeping its model and effort. The
     engine cannot verify Fast mode on those signed-out accounts, so the
     dialog warns before saving them with Fast mode off. If there is no
     such account, nothing is left to keep;
   - if the order would exceed its limit of 512 steps, nothing is saved and
     the dialog says so. No step is dropped silently.

5. **A failure stays in the dialog.** It is announced to screen readers, the
   choice is kept, and pressing "Set default" again retries.

6. **No new contract.** The order is saved through the existing
   `POST /api/ai/settings`, and the app then loads the AI state again. No
   engine change, migration, or engine-wide default. Choices for one direct
   chat ([0040](0040-account-and-model-for-this-chat.md)) and "New bot" are
   unchanged.

## Alternatives considered

- Only a shorter label that still opens Settings: not chosen; the user asked
  for the selection in the chat.
- A choice for this chat only: not chosen; a group has none by 0085, and the
  bot would still have no default in its other chats.
- Choosing the only signed-in account in advance: not chosen; as in 0092, it
  would decide which vendor gets the bot's chats.
- Replacing the whole order with the new choice: not chosen; it would delete
  steps the user set up, for example those of an account that is only signed
  out for now.

## Consequences

- A missing default is set without leaving the chat or losing the draft.
- A bot's default can now be changed from a chat, for every chat and device.
  Only the dialog's text tells this apart from the account and model button,
  which changes one direct chat.
- An account that was signed out and signs in again is a fallback behind the
  new choice, no longer the first step. An expanded "All … accounts" step no
  longer takes in accounts added later. Both can be changed in "Model order".
- The shortcut is there only while nothing answers the bot. Changing a
  working default, its order, effort, Fast mode, or a custom model ID stays
  in Settings.

## Open questions

- Whether this ADR is accepted, and whether the drafted parts stay.
