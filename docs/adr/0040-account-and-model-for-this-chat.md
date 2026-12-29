# 0040 — Account and model for this chat, under the message field

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0025](0025-m7-ai-sign-in-from-chat.md) item 5 (the
  always-visible AI status and quick switch in the chat header);
  [0029](0029-per-conversation-model-choice.md) items 3 and 4 (the chat
  picker becomes one account and model choice, and a message may name
  its account); [0034](0034-ordered-account-and-model-steps.md) items 9,
  10, and 14 (a `ChatModel` field for the account, where the quick
  switch opens, and the chat model no longer a native select);
  [0035](0035-screen-with-the-open-conversation.md) item 2 (the narrow
  header's "Screen" button no longer sits beside an AI status); and
  [0036](0036-guided-sign-in-and-models-from-the-clis.md) item 8 (the
  chat choices and the header's "Not connected"). The rest of each
  stands; their text is unchanged and keeps the earlier shape as
  history. The wire changes are one optional `ChatModel` field and one
  `Ready` field within [0003](0003-transport-and-wire-format.md).
- Note: on 2026-12-20 the project owner directed (summarized;
  owner-directed, not drafted defaults):
  - remove the AI account switch in the chat header ("Claude Code ·
    Claude 1" with its arrow) entirely;
  - choose the account below the message field instead, in one compact
    control: press it, see the accounts, press one, see that account's
    models.
- Earlier owner directions this change keeps: Settings sets the
  defaults and a choice in chat changes only that conversation, in the
  page's memory ([0029](0029-per-conversation-model-choice.md)); and,
  from an owner bug report the same day, menus under the message field
  float directly above their button and never move the message field,
  also on narrow and touch screens.
- These directions do not accept this ADR as a whole. The labels and
  names, "Default", how effort and Fast mode carry over, when a choice
  ends, the `ChatModel.account_id` and `Ready.chat_account_override`
  fields, running a pinned message on that account alone without
  fallback, refusing to send a pinned message to an older engine, and
  keeping the header's former quick switch reachable from the Connect
  AI card are drafted for this change.
- Amended in part by: [0047](0047-chat-explorer-and-group-chats.md)
  (proposed): a group chat shows no account and model choice and no
  Connect AI card, and a group message carrying a `ChatModel` choice is
  refused with `invalid`. The rest of this ADR stands.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): a group chat shows the account
  and model choice and the Connect AI card again, for the bot the draft
  addresses, and a choice made for one member is never sent to
  another.
- Amended in part by:
  [0085](0085-lead-answers-and-may-bring-in-others.md) item 10
  (proposed; the owner directed on 2026-12-22 that a group chat offer no
  model choice and every bot there answer with its own saved default
  model): this choice, effort and Fast mode included, exists only in
  direct chats, for no member of a group, and a group message carrying a
  `ChatModel` is refused with `invalid`. What 0063 brought back above no
  longer applies. Direct chats are unchanged.
- Superseded in part by:
  [0092](0092-default-model-in-settings-and-for-a-new-bot.md) (proposed):
  the Connect AI card and its "More accounts" (items 1 and 6) are removed.
  While nothing can answer, a button in this control's place opens
  Settings, or, with an account signed in, a dialog that saves the bot's
  default ([0137](0137-select-a-bots-default-model-in-chat.md), proposed).
  The rest of this ADR stands.
- Superseded in part by [0300](0300-calm-floating-chat-layout.md)
  (proposed): on wide screens the choice is a pill at the right of the chat
  header instead of a button under the message field, and at every width the
  button names only the model. The account is in its tooltip and list. What a
  choice does stands.

## Context

Since M7 the chat header showed which provider and account answer the
bot ("AI for <Bot>: Claude Code · Claude 1", with a coloured dot) and
opened a quick switch that saved the chosen account for the bot on every
device ([0025](0025-m7-ai-sign-in-from-chat.md) item 5,
[0034](0034-ordered-account-and-model-steps.md) item 10). Under the
message field a separate "Model for this chat" select changed only the
model of the first step, for one conversation, and only among the
models of the account that answers by default
([0029](0029-per-conversation-model-choice.md),
[0036](0036-guided-sign-in-and-models-from-the-clis.md) item 8). So
there were two places to pick "who answers", one saving for everyone
and one temporary, and no way to try another account for one chat
without changing the bot's saved order.

A message could also not name an account: an override applied to
whatever account the first step expanded to, and a message still fell
back to the bot's later steps.

## Decision

1. **No AI switch in the chat header (owner-directed).** The chat
   header no longer shows the "AI for <Bot>" button, its provider and
   account text, or its dot; it keeps the conversation's status and,
   on narrow screens, "Screen". A bot that cannot answer is shown by the
   Connect AI card ([0032](0032-at-a-glance-ui-and-first-view-review.md)),
   not by a header "Not connected". The former quick switch dialog
   ("AI for <Bot>") stays only behind the card's "More accounts", and it
   and the card's "Use …" buttons still save for the bot as before;
   that is onboarding, not a choice for one chat.
2. **One control under the message field (owner-directed: one compact
   control, accounts then models; names drafted).** Once a bot has an
   account that answers by default (the first signed-in account in its
   order, with the step it belongs to, also when that is a fallback
   step; never for the unbound Auto step), the "Model for this chat"
   select is
   replaced by one quiet button showing "<account> · <model>" (for
   example "Work · Auto") with a chevron. Its accessible name is
   "Account and model for this chat: <account> · <model>", and its
   tooltip names the provider and whether the choice is the saved
   default or for this chat only. "Effort for this chat" and "Fast mode
   for this chat" stay separate beside it, as before. While any of the
   three differs from the saved default, "This chat only" is announced
   to screen readers, as before (0036 item 8).
3. **Accounts, then models, in one popup (owner-directed: drill-down;
   details drafted).** Pressing the button opens a small group
   "Accounts for this chat" headed "Account":
   - "Default", which ends this chat's whole choice, effort and Fast
     mode included, and follows the saved settings again;
   - one button per signed-in account, named "<account> · <provider>"
     (for example "Work · Codex", "Home · Claude Code"), the current one
     checked;
   - where relevant, "Sign in <account> again" for a signed-out account,
     and "Add account" with "Add Claude account" and "Add ChatGPT
     (Codex) account"; these start the existing sign-in dialog.

   Pressing an account changes nothing yet: the same popup shows
   "Models for <account>" with "Back to accounts", "Auto", the models
   that account's CLI reports (by their names), and, where applicable,
   the saved custom model, the current one checked, with "Loading
   models…" or a note that the list is unavailable while there is none.
   Only that account's list is fetched for the preview; the list in use
   stays as it is. Choosing a model is the commit: the popup closes,
   focus returns to the button, and the chat uses that account and
   model. "Back to accounts" returns to the list; Escape closes the
   popup from either view, and a press outside or focus leaving it
   closes it too, all without changing anything.
4. **Placement (owner bug report: never move the message field;
   geometry drafted).** Like the effort list, the popup floats directly
   above its button, about 4 px away and aligned to it, may cover the
   message field while open, and never moves or resizes the message
   field or the line of controls, down to 320 px wide and on touch
   screens.
5. **What a choice means (drafted).** "Default" sends no override, so
   the saved steps answer, with their fallbacks, and later changes in
   Settings apply. Choosing any model, "Auto" included, pins the
   message to that account: it runs on that account alone, with that
   model, never on the bot's other steps and never falling back to
   them. Effort and Fast mode with a pinned model:
   - on the account that answers by default, the saved effort of its
     step is kept when the account's list offers it for the new model, and
     the saved Fast mode only for the same saved model where the list
     reports it; an effort already chosen for this chat on that account
     stays while the new model offers it;
   - on another account, effort starts at "Auto" and Fast mode off;
     nothing carries across accounts;
   - choosing another model turns off a Fast mode picked for this chat.

   Changing only the effort or Fast mode without picking an account or
   model works as before when the first step answers: it changes the
   first step's settings and keeps its model and fallbacks (0034 item
   9). When a later step answers because the first cannot, such a
   change is sent pinned to that step's account, model, effort, and
   Fast mode, so it never lands on the unusable first step.
6. **When a choice ends (drafted).** As before, a choice lives only in
   this page's memory on this device for that conversation: it is never
   saved as a setting, stored in the browser, written to an event, or
   logged; it survives sends, reconnects, and switching chats, and ends
   on a reload or "Default". It also ends when the account that answers
   by default or its provider changes, or the picked account is removed
   or no longer of its provider, and it does not come back when that
   changes back. A picked account that signs out keeps the choice: its
   messages fail (item 7) until "Default", a new sign-in, or removal;
   they are never sent elsewhere.
   Nothing in the popup saves settings or changes an account; only the
   Connect AI card, its "More accounts" dialog, and Settings do.
7. **Wire (drafted).** `ChatModel` gains `optional int64 account_id =
   6`, from 1 to 2^53 − 1 so JavaScript numbers hold it exactly. It is
   present when a model was picked for an account, or an effort or Fast
   mode was changed while a later step answers (item 5); the client
   then always sends the provider and the model (`""` for "Auto"),
   never `use_saved_model`, an absent `effort` means "Auto", and an
   absent `fast` means off. An `account_id` out of that range, or one
   with `use_saved_model`, makes the frame invalid (error `invalid`,
   connection closed like any malformed frame). The engine runs such a
   message only on that account with exactly those settings, resuming
   and keeping the provider session of that chat and account (0034
   item 8). When the account is missing, of another provider than the
   one sent, signing in, or signed out, or the bot has only the unbound
   Auto step (0036 item 2: still not connected), the turn ends with
   `ai_started` and `ai_failed` `unauthorized` (or the fault of a failed
   status check, for example `unavailable`), with no `ai_fallback` and
   without reaching any other account. The idle review still uses the
   saved steps. A message without `account_id` encodes and runs exactly
   as before. Nothing about the pin is stored, logged, or put into an
   event.
8. **Older engines (drafted).** `Ready` gains `bool
   chat_account_override = 3`, set by an engine that honours
   `account_id`. An older engine would ignore the unknown field and
   answer from the saved order, possibly another account; so the app
   does not send a pinned message to an engine whose `Ready` lacks the
   flag and keeps the text in the message field instead. Messages
   without a pin are unaffected, and an older app talking to a newer
   engine sends no pins.

## Alternatives considered

- Keep the header switch and add an account select under the message
  field: not chosen; the owner asked to remove the header switch
  entirely and to choose below the input.
- Two controls under the message field, account and model: not chosen;
  the owner asked for one compact control that drills down.
- Apply a pinned model to the account but fall back to the saved steps
  when it fails: not chosen; a message could then be answered, and
  billed, by an account the person did not pick.
- Let older engines ignore the pin: not chosen; the message would be
  answered silently from the saved order.
- Save the chosen account for the bot, like the former quick switch:
  not chosen; the owner's rule is that choices in chat change only that
  conversation. Not evaluated further.

## Consequences

- One place in chat answers "which account and model for this chat",
  and the bot's saved order is changed only in Settings and through the
  Connect AI card.
- A pinned message has no fallback: a signed-out, rate limited, or
  exhausted pinned account fails the message instead of moving on.
- The header no longer tells at a glance which account answers; the
  control under the message field does, once an account answers.
- Pinned messages need an engine with this change; with an older engine
  the app keeps them unsent.
- Other devices still do not see a choice for one chat, and a reload
  forgets it.
- How the real CLIs behave is unverified as in 0029, 0034, and 0036;
  the automated tests use fake CLIs only.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether a pinned message should ever fall back.
- Whether the bot's saved account should be visible somewhere in the
  chat while a choice for this chat is active.
