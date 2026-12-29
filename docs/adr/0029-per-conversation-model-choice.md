# 0029 — Automatic model, bot default model, and a per-conversation model choice

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Superseded in part by [0234](0234-refresh-models-and-choose-a-custom-id.md)
  (proposed): custom IDs in item 3 can also be entered in New bot.
- Amends, in part: [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  item 6 (the saved model is now the bot's default and a sent message may
  carry a model for that message). The rest of 0021 stands. The wire
  change is one optional `SendChat` field within
  [0003](0003-transport-and-wire-format.md).
- Note: on 2026-12-20 the project owner directed (summarized;
  owner-directed, not drafted defaults):
  - the model is chosen automatically unless someone picks one;
  - the model chosen in Settings is the bot's default;
  - a small model picker directly below the chat input changes the model
    only temporarily, for that conversation, with the feel of model
    switching in OpenMausBot (a methodology reference only; no code is
    taken from it).
- These directions do not accept this ADR as a whole. The preset lists,
  labels, the wire field, validation, and where the temporary choice is
  kept are implementation defaults drafted for this change.
- Note (2026-12-20, later): the proposed
  [0034](0034-ordered-account-and-model-steps.md), after the owner asked
  to register models in order, amends items 2 to 4: there is no single
  "Default model"; each step of a bot's order has its own model, the
  chat picker's "Default" follows the first step's model, and an
  override replaces only the first step's model, only while its provider
  matches. 0034 also adds an effort and a Fast mode per step and, in
  `ChatModel`, `effort`, `use_saved_model`, and `fast` for one chat
  (items 9, 12, and 13), and puts "Effort for this chat" beside the
  model picker (item 14). The text below is unchanged.
- Note (2026-12-20, later): the proposed
  [0036](0036-guided-sign-in-and-models-from-the-clis.md), after the
  owner ruled out hardcoded model names and efforts, amends items 1 and
  2 and answers the open question on presets: croffle ships no presets
  and offers the models each signed-in account's CLI reports through
  `POST /api/ai/models`; "Auto" and custom IDs stay. The text below is
  unchanged.
- Note (2026-12-20, later): the proposed
  [0040](0040-account-and-model-for-this-chat.md), after the owner
  asked to remove the AI switch from the chat header and to choose the
  account below the message field, amends items 3 and 4: the chat
  picker chooses an account and then one of its models, the header's
  quick switch is gone (still reachable from the Connect AI card), and
  `ChatModel` may name an account (`account_id`), with which the
  message runs on that account alone. Choices in chat still change only
  that conversation, in the page's memory. The text below is unchanged.
- Note (2026-12-20): the proposed
  [0047](0047-chat-explorer-and-group-chats.md) offers no choice for
  this chat in a group chat, and a group message carrying one is
  refused with `invalid`. Direct chats are unchanged. The text below is
  unchanged.
- Amended in part by:
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (proposed;
  the owner directed on 2026-12-20 that a bot in a group chat has the
  same permissions as in a direct chat): a group chat has the choice
  for this chat again, for the bot the draft addresses (the lead or a
  leading mention), with the same rules as a direct chat.
- Amended in part by:
  [0085](0085-lead-answers-and-may-bring-in-others.md) item 10
  (proposed; owner-directed on 2026-12-22), which ends what 0063 brought
  back: a group chat has no choice for this chat, and a group message
  carrying one is refused with `invalid`. Direct chats are unchanged.
- Superseded in part by [0300](0300-calm-floating-chat-layout.md)
  (proposed), only where item 3 puts the picker below the chat input: on
  wide screens it is in the chat header.

## Context

Since M6 a bot stores `{provider, model, accounts}`, and the model was a
free-text field in Settings that most people left empty. There was no
way to try another model for one conversation without changing the bot
for every device and every later conversation.

## Decision

1. **Auto (owner-directed; meaning drafted).** A saved model `""` is
   shown as "Auto" and means what it meant before: croffle passes no
   model and the CLI uses its own default. croffle never sends a literal
   `auto`, does not list or rank the models an account offers, and does
   not pick one itself. Saved model IDs from before stay valid.
2. **Default model in Settings (owner-directed; layout drafted).** Bot AI
   offers "Default model" for Codex and Claude Code: "Auto" first, then
   named presets (Claude Code: the aliases `sonnet`, `opus`, `haiku`;
   Codex: a few common GPT model IDs), then "Custom…" for any ID that
   passes the existing model rule; a saved custom ID stays selectable.
   Choosing saves at once as before
   ([0026](0026-settings-window-and-autosave.md)). Presets are
   shortcuts, not a promise that an account or the pinned CLI offers that
   model. The list lives in one web module shared by Settings and chat.
3. **Model for this chat (owner-directed; details drafted).** Below the
   composer of a bot with a provider, a compact picker "Model for this
   chat" offers "Default · <saved label>" (follows the bot's saved model,
   including later changes), "Auto", and the provider's presets; custom
   IDs are entered only in Settings. A choice other than Default is kept
   in the page's memory on that device only, for that conversation
   (session) and the bot's provider at the time: it survives sends,
   reconnects, and switching to another chat and back, and it ends on a
   reload, on choosing Default, or when the bot's provider changes. It is
   never saved to settings, browser storage, an event, or a log, and
   other devices keep using the saved default. The header's quick switch
   of provider and account ([0025](0025-m7-ai-sign-in-from-chat.md) item
   5) is unchanged and still saves for the bot.
4. **Wire field (drafted).** `SendChat` gains `ChatModel model_override
   = 3`, with `ChatModel {string provider = 1; string model = 2;}`.
   Absent means the bot's saved choice, and the bytes of a message
   without it are unchanged. When present, the provider must be `codex`
   or `claude` and the model `""` (Auto) or follow the saved-model rule,
   including the secret guard. A malformed field makes the whole frame
   invalid (error `invalid`, connection closed like any malformed
   frame); a well-formed model that looks like a credential gets
   `invalid` with the connection kept open. Either way nothing is stored
   or run. It
   applies to that one message's turn, only while the bot's saved
   provider equals the override's provider, and then to every account of
   that provider in the bot's order (resumed provider sessions
   included); an account of the other provider reached by fallback runs
   with its CLI's default model as before. When the provider does not
   match (the bot was switched meanwhile, or has no provider), the saved
   choice is used unchanged, never the stale model. Nothing about the
   override is stored, logged, or put into an event.

## Alternatives considered

- Save the chat picker's choice as the bot's model: not chosen; the
  owner asked for a temporary, per-conversation change.
- Store the per-conversation model on the engine (a session setting):
  not chosen for now; it would need a new stored setting and would
  change every device's conversation, while the request was a temporary
  switch. Not evaluated in depth.
- Ask the CLIs for the models an account can use: not chosen; the
  pinned Codex configuration turns model listing off, and Claude Code
  has no such query in the flags croffle uses. Not evaluated in depth.

## Consequences

- An empty saved model behaves as before; nothing is migrated.
- A preset or custom model the account cannot use fails like any other
  CLI error: before any text or tool call the engine moves on to the
  bot's next account (an `ai_fallback` event), and the turn fails when
  none is left. How the real CLIs answer an unknown or unavailable model,
  and whether a resumed provider session really switches its model, is
  unverified; the automated tests use fake CLIs only.
- Events do not record which model answered, so other devices cannot see
  that a conversation used a temporary model.
- A reload forgets the temporary choice by design.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Which presets to offer, and whether to refresh them with each pinned
  CLI update.
- Whether the temporary choice should be shown to other devices or kept
  across a reload.
