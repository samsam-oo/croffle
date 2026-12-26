# 0025 — M7: AI sign-in from chat and the first-login default

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  items 4 (who writes `ai.default`), 5 (login flow), and 7 (what a
  cancelled sign-in leaves behind). The rest of 0021 stands.
- Note: on 2026-12-20 the project owner directed (summarized;
  owner-directed, not drafted defaults):
  - Codex and Claude Code are connected through the app's own interface,
    login included, as a first-class flow; the owner had not found the M6
    flow in Settings, so chat only echoed (item 1);
  - a chat-screen "Connect AI" entry point with one-tap "Sign in with
    Claude" and "Sign in with ChatGPT (Codex)", no naming form first
    (item 1);
  - an inline login panel with the official link, a copyable code,
    Claude's code field, live status, success, cancel, retry, and
    readable errors, usable on a phone over plain HTTP without clipboard
    assumptions (item 2);
  - after the first successful login, if `ai.default` is `echo` and the
    bot has no own setting, the default switches to that provider and the
    chat says so; an explicit choice is never silently overridden
    (item 4);
  - an always-visible AI status with a quick switch and "add another
    account", Settings keeping the full manager, and a first-run hint
    after pairing (items 5 and 6);
  - a real check that the pinned CLIs' login starts, with fake-CLI tests
    for every phase and a Chromium end-to-end run (item 8).
- These directions do not accept this ADR as a whole. Everything not
  marked owner-directed above is an implementation default drafted for
  M7, and completing a real sign-in is unverified (see Consequences).
- Note (2026-12-20): the proposed
  [0026](0026-settings-window-and-autosave.md) splits Settings →
  "AI engines" of item 5 into the pages "Bot AI" and "AI Accounts" and
  saves the per-bot choice without a save step. The rest stands; the
  text below is unchanged.
- Note (2026-12-20, later): the proposed
  [0030](0030-remove-echo-provider.md), following the owner's request to
  remove the Echo provider, amends items 1, 4, and 5: a bot before
  sign-in is "not connected" (`null`) instead of on Echo, the untouched
  seed is `ai.default` `null` or absent with no writing device, and the
  quick switch offers no Echo. The guard of item 4 is unchanged; the
  text below keeps Echo as history.
- Note (2026-12-20, later): the proposed
  [0032](0032-at-a-glance-ui-and-first-view-review.md), after the owner
  found the card unclear at a glance, amends item 1: the card leads with
  one task (choosing a signed-in account, signing in, or signing an
  account in again) and keeps the other choices quieter. It also amends
  the quick switch layout of item 5: the current account is marked
  "Current", signed-out accounts are under "Needs sign-in", and the add
  buttons sit behind "Add account" while any account is listed. What
  the buttons do is unchanged; the text below keeps the earlier card and
  switch as history.
- Note (2026-12-20, later): the proposed
  [0034](0034-ordered-account-and-model-steps.md) amends what the quick
  switch of item 5 saves: a chosen account's existing step moves to the
  top, or a new first step goes in front of the others, and no
  configured step is dropped. The text below is unchanged.
- Note (2026-12-20, later): the proposed
  [0036](0036-guided-sign-in-and-models-from-the-clis.md), after the
  owner found that the sign-in jumped to "connected" with no visible
  progress, amends item 2: the dialog shows the stages "Prepare",
  "Sign in", "Verify", and "Done", with "Verify" visible for at least
  about 600 ms. Its names, buttons, cleanup, and the login API are
  unchanged; the text below is unchanged.
- Note (2026-12-20, later): the proposed
  [0040](0040-account-and-model-for-this-chat.md), after the owner
  asked to remove the AI account switch from the chat header entirely,
  amends item 5: the header no longer shows which provider and account
  answer and opens no quick switch; the account for one chat is chosen
  under the message field, and the quick switch dialog opens only from
  the Connect AI card's "More accounts", where it still saves for the
  bot. Settings stays the full manager. The text below is unchanged.
- Note (2026-12-20, later): at the owner's request, the chat no longer
  shows the success message of item 6 ("Claude is connected." or
  "ChatGPT is connected." with "<Bot> now answers with <label>." or
  "<Bot> keeps its saved AI: …", and "Dismiss") after any sign-in from
  chat, a sign-in again included; the dialog's success step with "Done"
  of item 2 is the confirmation, and the account and model button under
  the message field ([0040](0040-account-and-model-for-this-chat.md))
  names who answers. This also drops "the chat says so" from the owner
  direction on item 4; the switch itself is unchanged. The "Getting
  started" hint stays, and the open question about storing the success
  message now concerns only the hint. The text below is unchanged.
- Superseded in part by (2026-12-22):
  [0092](0092-default-model-in-settings-and-for-a-new-bot.md) (proposed),
  after the user asked to remove the "Connect AI" screen: the card of
  item 1, the quick switch that was left of item 5, and the "Getting
  started" hint of item 6 are gone, and a chat without an answering
  account points to Settings. The text below is unchanged.

## Context

M6 ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)) put
AI sign-in under Settings → "AI engines" → add account, and a fresh
engine's default provider stays `echo`. The owner did not find that
flow: the engine log showed no `/api/ai/login` call after pairing, and
chat only echoed.

Running the pinned CLIs in a development container without credentials
also showed two defects in the M6 login code:

- Claude Code 2.1.352 (`claude auth login --claudeai`, `BROWSER=true`)
  prints a sign-in link on `https://claude.ai/oauth/authorize` whose
  query is one opaque base64url-like value (45 to 65 characters in the
  runs so far, no `=`, `&`, or `redirect_uri`), which the M6 allowlist
  refused, and then "Paste code here if prompted >".
- Codex 0.179.0 (`codex login --device-auth`) prints
  `https://auth.openai.com/codex/device` and a one-time code, but fails
  with "path does not exist" unless `CODEX_HOME` already exists as a
  directory, which M6 did not guarantee before the login.

The first keeps the M6 Claude login from ever showing a link, and the
second can stop a Codex login before its prompt, although the M6
fake-CLI tests passed.

## Decision

Defaults for M7 until the owner accepts or replaces them, except where
marked owner-directed.

1. **Connect AI in chat (owner-directed).** When the active bot uses
   `echo`, or no signed-in account of its own provider would answer it
   (even if a fallback account of the other provider does, which the
   card then names), the chat shows a "Connect AI" card with "Sign in
   with Claude" and "Sign in with ChatGPT (Codex)". One tap creates a
   new account with an automatic label (the next free "Claude N" or
   "ChatGPT N") through the existing `POST /api/ai/accounts` and opens
   the login dialog for it; there is no naming form. The card also
   offers at most one "Sign in <label> again" for a signed-out account
   of the bot and two "Use <label>" buttons for signed-in accounts (an
   explicit choice for that bot), with the rest under "More accounts".
   Labels are renamed later in Settings through the new
   `POST /api/ai/rename`
   `{"account_id","label"}` → `{"ok":true}`, validated exactly like a new
   account's label; renaming writes no event.
2. **One login dialog (owner-directed: inline, mobile-friendly).** Chat
   and Settings use the same dialog: "Open sign-in page" (a new tab), the
   link as selectable text with "Copy link", the Codex code shown large
   and selectable with "Copy code", Claude Code's masked "Code from the
   sign-in page" with "Submit code", status from polling, "Cancel
   sign-in", "Try again", and on success "Claude is connected" or
   "ChatGPT is connected" with "Done". The copy buttons appear only when
   the page offers the clipboard API (HTTPS or `localhost`); otherwise
   the link and code are select-all text with a hint to copy them with
   the device's menu, because a LAN address over plain HTTP has no
   clipboard API in iOS Safari. The dialog creates the account when it is
   opened without one (the chat card and Settings' "Add and sign in");
   closing it before a successful sign-in deletes that account's
   metadata only when the engine confirmed that it never signed in
   (the sign-in ended `failed`, for example `cancel` answered `failed`,
   a later status check reports signed out, or `start` was refused);
   otherwise, or when the removal fails, the dialog keeps the account
   in Settings and says so. An account the dialog did not create, or
   one that is signed in, is never deleted this way.
3. **Login API changes.** `POST /api/ai/login` `start` accepts an
   optional `bot_id` (an existing bot); every app flow sends the active
   bot, and older clients may omit it. `bot_id` must be a positive
   integer naming an existing bot, else `400` `invalid`, and is refused
   with any other action; it is used only for item 4. `check` never
   changes settings. A sign-in is *new* when the account's profile
   directory did not exist at `start`, the account was never recorded
   signed in (`signed_in_at` empty), and it was not created before this
   change (`legacy` false). Any unsuccessful end of a new sign-in
   (`cancel`, a CLI failure, a signed-out status probe, the 10-minute
   expiry, or revocation of the starting device) erases the profile
   directory before that end is reported, also when the API is called
   directly, and keeps the account row (`signed_out`) so a retry works;
   the erase waits at most 30 s for a run or check that uses the
   account, else keeps the directory. `cancel` kills and reaps the CLI,
   finishes this cleanup, and only then answers. A sign-in of an
   existing account never has its files deleted by croffle. A login
   already recorded as signed in wins over a racing `cancel`, which then
   answers `done`; otherwise `failed`.
4. **First-login default switch (owner-directed with its guard; the
   conditions are a drafted default).** The engine changes `ai.default`
   to the signed-in account's provider only when all of these hold at
   the moment the login is recorded as signed in, in the same
   transaction: it is the engine's first sign-in ever (any account and
   provider); `start` carried the `bot_id` of an existing bot; that bot
   has no own `bot.<id>.ai` setting (an explicit `echo` counts as one);
   `ai.default` is the untouched seed, absent or `echo` with no writing
   device (a device-written `echo` is explicit); and the starting device
   is still active. The change is written as that device, with one
   `settings_changed` event (`ai.default`). "First" is stored, following
   the one-settings-table rule of 0021: the internal setting
   `ai.first_sign_in` (`true`) is inserted once by the engine, with no
   writing device and no event, the first time any account is recorded
   signed in: by a login, or by a `check` or a successful run that finds
   an account signed in (those never switch). It is never changed or
   removed, also not when accounts are removed, and no route or device
   can write it. Failed or abandoned sign-ins do not count. The first
   sign-in uses up the chance whatever happens: if it came without a bot,
   for a bot with its own setting, or while `ai.default` was explicit,
   no later sign-in switches anything. The insert-once key lets only one
   concurrent first sign-in win, and writes of `ai.default` and
   `bot.<id>.ai` serialize on one advisory lock, so a concurrent explicit
   save is either seen (no switch) or committed afterwards. Migration
   `0012_ai_first_sign_in.sql` adds `croffle.ai_accounts.signed_in_at`
   (when the account was first seen signed in; filled from `last_check`
   for accounts that are `signed_in` at the upgrade) and `legacy` (true
   for every account that existed before it, whose profile directory is
   then never erased by a cancel), and sets `ai.first_sign_in` only if
   some account is `signed_in` at the upgrade. An engine upgraded from M6
   whose accounts were only tried and never signed in can therefore
   still switch on its first sign-in.
5. **Always-visible AI status (owner-directed).** The chat header shows
   which provider and account answer the active bot ("AI for <Bot>:
   …"), opening a quick switch that saves an explicit choice for that
   bot only (Echo or one signed-in account; the same provider keeps the
   model and moves the pick first in the order, another provider resets
   model and order to that account), "Sign in <label> again" for each
   signed-out account of the bot's provider, and "Add another account".
   Settings → "AI engines" stays the full manager (add, sign in, check,
   rename, remove, per-bot order) and refreshes the chat after a change.
6. **Success and first-run hint.** After a sign-in from chat the
   conversation shows "Claude is connected." or "ChatGPT is connected."
   and either "<Bot> now answers with <label>." or "<Bot> keeps its saved
   AI: …" with a button to use the new account for that bot. A "Getting
   started" hint after pairing points to Connect AI while no account on
   the engine is signed in. Both are local to the device and view and
   never stored.
7. **Pinned CLI compatibility.** `start` creates the account's `0700`
   profile directory and its `0700` temporary directory before it spawns
   the CLI, because Codex requires `CODEX_HOME` to exist. The Claude Code
   allowlist adds `https://claude.ai/oauth/authorize` with exactly one
   opaque query value (16 to 256 characters of `A-Z`, `a-z`, `0-9`, `_`,
   `-`, no `key=value`), the form the pinned version printed when it was
   started without credentials and stopped before any sign-in; the M6
   pages `claude.com/cai/oauth/authorize` and
   `platform.claude.com/oauth/authorize` stay, and a `key=value` query is
   still accepted only with exactly one `redirect_uri` of
   `https://platform.claude.com/oauth/code/callback`, so a local callback
   is never shown. Every link must be `https` without user information,
   port, or fragment, on an exact host and path. The Codex parsing is
   unchanged. The secret guard also refuses any link to an
   `/oauth/authorize` or `/oauth/code/callback` page that carries a
   query, and a code on the line after "one-time code (expires in …)".
8. **Verification (owner-directed: real start check, fake-CLI tests,
   Chromium end-to-end).** Fake `codex` and `claude` programs cover
   every login phase, the first-login switch, and renaming in the engine
   tests; the Chromium end-to-end demo drives the hint, the card, the
   dialog, cancel, a refused and an accepted Claude code, success, the
   header, and renaming against fake login and status programs that
   refuse any other command. The manual script
   `scripts/check-ai-login.mjs`, not part of `pnpm quality` because it
   needs Docker and network, builds the engine image from the current
   source, starts both real pinned logins against a throwaway database
   and AI home, checks the link and code shape, the `0700` directory and
   its removal by `cancel`, a retry, that no setting changed, and that no
   shown link or code or credential-shaped text reached the database,
   the logs, or the AI home, and never signs in. Nothing completes a real
   sign-in automatically.

## Alternatives considered

- Keep sign-in only in Settings and add a hint pointing there: rejected
  by the owner's request for a first-class flow in chat.
- A naming form before the sign-in: rejected by the owner (one tap).
- Switch `ai.default` on every successful login while it is `echo`, or
  whenever the bot has no own setting: not chosen; a device that chose
  `echo` on purpose, or an operator who signed in an account earlier and
  kept Echo, would have that choice changed silently.
- Switch the bot's own setting instead of `ai.default`: not chosen; the
  owner named the default, and other bots without their own setting
  should follow it too.
- A separate marker table for the first sign-in: not chosen; the owner
  directed one settings table instead of a table per setting (0021).
- Delete a cancelled new account's row in the engine: not chosen; the
  dialog keeps the row for "Try again" and deletes it only when the user
  leaves, and only the app knows that it created the account.
- Complete a real sign-in in an automated check: not possible without
  the owner's accounts and credentials, which no check may hold.

## Consequences

- The first sign-in on a fresh engine can change which provider answers
  every bot without its own setting, announced by a `settings_changed`
  event and the chat message.
- On engines upgraded from M6 with an account signed in at the upgrade,
  nothing switches automatically; choose the provider in the header or
  Settings. Accounts created before the upgrade never have their profile
  directory erased by a cancel, even if they were never signed in.
- M6 documented that the pinned Codex clears the profile's existing
  login when a device login starts (not observed in a run). If so, a
  cancelled or failed re-login of a signed-in Codex account leaves it
  signed out even though croffle deletes nothing; either way, `start`
  records the account signed out until the next check or run.
- Whoever finishes the sign-in in a browser decides which vendor account
  is attached; croffle cannot check that it is yours.
- Not verified: completing a real Codex or Claude Code sign-in, the
  pasted-code step against Claude's real page, the signed-in status
  output, and anything after it (see
  [docs/ai-engines.md](../ai-engines.md)). The start check passed on
  2026-12-20 against the M7 image built from the current source (both
  CLIs' prompts and retries, `0700` directories, the second device
  refused, the directory gone when `cancel` answered, clean scans of the
  database, engine output, PostgreSQL log, and profile file names, Echo
  unchanged); it proves only what it checks, and a change of the pinned
  versions or the login code needs it again.

## Open questions

- Whether this ADR is accepted.
- Whether the first-login switch should set the bot's own choice
  instead of the default, and whether an engine upgraded with a
  signed-in account should get the chance as well (see
  [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether the success message and first-run hint should be stored, so
  other devices see them.
- Real-CLI completion by the owner with
  [docs/ai-engines.md](../ai-engines.md#manual-real-cli-check).
