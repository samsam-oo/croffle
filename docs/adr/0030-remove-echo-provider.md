# 0030 — Remove the Echo provider

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  items 4 (`CROFFLE_AI` and the values of `ai.default`), 6 (provider
  `echo`), and 7 (a bot whose explicit order becomes empty), and
  [0025](0025-m7-ai-sign-in-from-chat.md) items 1, 4, and 5 (Echo as the
  state before sign-in, the untouched Echo seed, and Echo in the quick
  switch). The rest of both stands; their text is unchanged and keeps
  Echo as history.
- Note: on 2026-12-20 the project owner asked to remove the Echo provider
  (summarized; owner-directed, not a drafted default). How a bot without
  an AI is stored, migrated, and shown is drafted for this change.
- Note (2026-12-20, later): the proposed
  [0034](0034-ordered-account-and-model-steps.md) amends items 2 and 5:
  a bot that is not connected is stored as `{"steps":[]}`, a device may
  now save it by removing every step, and an account removal drops that
  account's steps. The text below is unchanged.
- Note (2026-12-20, later): the proposed
  [0036](0036-guided-sign-in-and-models-from-the-clis.md), after the
  owner said a bot must always have at least one model, amends items 2
  and 5 again: `[]` is refused and migrated, and a bot without an
  account holds one unbound Auto step
  `{"provider":null,"account_id":null,"model":""}` that runs nothing
  (still failing `unauthorized` as in item 7). The text below is
  unchanged.

## Context

`echo` was the built-in test provider: the default before any sign-in,
the choice after an account removal emptied a bot's order, and an entry
of every provider list. With sign-in from chat (M7) it mostly made an
unconnected bot look as if it answered.

## Decision

1. **Two providers (owner-directed).** A bot's provider is `codex` or
   `claude`. No route, setting, environment value, or app control offers
   `echo` any more.
2. **Not connected (drafted).** A bot without a provider is "not
   connected", stored as JSON `null`: `ai.default` may be `null`, and an
   explicit bot choice without a provider is
   `{"provider":null,"model":"","accounts":[]}`. `settings.value` allows
   `null` only for `ai.default`. `GET /api/ai` reports such a bot with
   `provider` `null`, model `""`, and no accounts; `POST /api/ai/settings`
   accepts only `codex` or `claude`, so a device cannot choose "not
   connected".
3. **Seed (drafted).** `CROFFLE_AI` is optional: unset or empty seeds
   `ai.default` as `null`, `codex` or `claude` seeds that provider, and
   anything else, `echo` included, is a configuration error at startup.
   As before only a fresh database takes the seed.
4. **Migration (drafted).** `0013_ai_no_echo.sql` rewrites every stored
   `echo` (`ai.default` and `bot.<id>.ai`) to `null` in place, without
   events and without changing `updated_by` or `updated_at`. It never
   widens a choice to accounts nobody picked: a bot that explicitly used
   Echo stays an explicit choice without a provider and does not follow
   `ai.default`.
5. **Account removal (drafted).** A bot whose explicit order loses its
   last account becomes not connected, the same explicit
   `{"provider":null,…}` as a migrated Echo choice.
6. **First sign-in (drafted; the guard of 0025 stays owner-directed).**
   The untouched seed is now `ai.default` `null` or absent with no
   writing device. The first sign-in still switches it once, under the
   same conditions as 0025 item 4; a device-written Echo migrated to
   `null` keeps its writer and is not untouched.
7. **Chat without a provider (drafted).** A message to a bot that is not
   connected, or has no signed-in account, writes `user`, `ai_started`,
   then `ai_failed` with `unauthorized`; nothing repeats the text.
   Node actions typed in chat (`/run`, `/read`, `/write`, `/computer`)
   work as before. The app shows "Not connected" instead of Echo, keeps
   the "Connect AI" card, and the quick switch no longer offers Echo
   (only accounts, sign-in again, and adding an account).

## Alternatives considered

- Widen a migrated Echo bot to every signed-in account: not chosen; it
  would start sending that bot's chat to a vendor nobody picked for it.
- Keep Echo hidden for tests only: not chosen; the owner asked for its
  removal, and the tests use fake CLIs.
- Store "not connected" by deleting the bot's setting: not chosen; the
  bot would then follow `ai.default`, which is a widening.

## Consequences

- An engine without a signed-in account, or without egress
  (`deploy/compose.isolated.yaml`), no longer answers chat at all; node
  commands still work.
- `CROFFLE_AI=echo` left in an `.env` stops the engine at startup until
  it is removed or set to `codex` or `claude`.
- Tests and the end-to-end demo that relied on Echo replies use fake CLIs
  or the `ai_failed` outcome instead.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
