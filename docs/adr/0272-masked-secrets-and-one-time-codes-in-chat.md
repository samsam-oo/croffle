# 0272 — Masked secrets on filled pages and one-time codes in chat

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): the bot may ask for a one-time code on a card in every turn.
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29 (summarized from Korean):
  - after a secure fill, treat the page only as strictly as OpenMausBot does
    (methodology reference only; no code is taken);
  - let one-time codes typed in chat work, since they work only once;
  - don't hide so much from the AI: it can't get anything done.

  Everything else below is drafted, not decided.
- Amends in part (all proposed):
  - [0258](0258-direct-secure-fill.md) item 2: the limits on what the bot can
    observe on a filled document;
  - [0261](0261-browser-answers-that-show-the-page.md) item 7: the same
    limits for looks after an action and for waiting for a text; and
    Consequences: lines that look like credentials are no longer withheld;
  - [0079](0079-browser-for-bots-on-a-node.md) item 6: the same lines of page
    text;
  - [0269](0269-one-call-sign-in-and-no-automation-flag.md), Consequences:
    controls hidden after a fill, so that a CAPTCHA on the same document went
    unnoticed;
  - [0116](0116-the-ai-asks-the-user-with-ask.md) item 2: only that a
    sign-in code is never asked for on a card.

## Context

After a [direct fill](0258-direct-secure-fill.md) the browser service hid the
filled document from the bot. `read`, screenshots and waiting for a text were
refused, and a snapshot kept the names of only a few common buttons.

Many sites go on in the same document. At Google's list of ways to verify, a
bot saw a row of controls without names. It had to ask the user which item
from the bottom was the authenticator app.

On every page the engine also withheld what looked like a credential. One
`code=` in an address hid the whole address, and a match across several lines
hid the whole page.

The next step often needs a one-time code. A user who typed one in chat was
turned away: the bot was told never to take a code, `/ask` refused to ask for
one, and the secret guard could refuse the message.

This doesn't show that a Google sign-in works. See
[0269](0269-one-call-sign-in-and-no-automation-flag.md#context).

## Decision

1. **The bot sees the filled page.** After a direct fill, `snapshot`, `read`,
   screenshots, `wait` for a text and the look after an action work as on any
   other page.
2. **Only filled passwords are masked.** The browser service keeps the values
   it filled into password fields per bot, only in memory, until its process
   ends. A password field is an input of type `password` or a target it
   marked `password`. It replaces each such value with `••••••` in all text
   the AI gets from that bot's default browser, on every page and tab, also
   where the value is percent-encoded, form-encoded, JSON-escaped or
   HTML-escaped. Values under 4 characters are not masked. Usernames, emails,
   one-time codes and every other field show as they are.
3. **The engine withholds nothing from a browser's answer.** Page text,
   changes, tabs, addresses, titles and dialogs reach the bot whole, from the
   default browser and from a node's. The secret guard still checks the bot's
   own actions and replies, stored text, `/ask`, and what `/run`, `/computer`
   and `/mcp` answer. The event log still gets no page text.
4. **The bot gets on by itself.** It reads the page, picks the way to verify
   and enters the code. In the user's private direct app chat it may ask for a
   one-time code, in a message or on an `/ask` card, or take one the user
   sends, and types it with an ordinary `/browser` `fill` or `type`. A code
   goes only into the site it is for. That is guidance, not a check.
5. **Checks that let codes through.** The secret guard accepts a code of 4 to
   8 digits, also written like `G-123456`, after a one-time, verification,
   login or sign-in code label. `/ask` accepts a question for a one-time
   code, OTP, or verification, login, sign-in, authentication or 2FA code,
   and for 인증번호, 인증코드, 확인코드, 로그인코드 and 일회용코드.
6. **Still not allowed in chat or on a card:** passwords, API keys, tokens,
   recovery codes, card security codes and croffle pairing codes. The guard
   still refuses codes with letters after those labels, and device, user,
   authorization and pairing codes. `/ask` still refuses "passcode" and
   "security code".
7. **Unchanged.** Profile protection, the Vault lock, consent cards, grants
   and approvals on Manual. A private POST puts nothing into the page, and
   nothing of it is kept for masking. Paired viewers see the page unmasked.

## Alternatives considered

- **Keep hiding and allow more labels.** Every site and language needs its
  own, and a label can hold what was just entered.
- **Let the service pick the way to verify from a fixed list.** It would work
  only for the pages someone had seen, and break when they change.
- **Mask every filled value but the username, codes for 10 minutes.** The
  first draft. It hides more than the bot can do without.
- **Have the engine send each field's kind for masking.** It changes the
  messages between the two, and the bot chooses the kind.

## Consequences

- A bot can read the choices after a password step and go on by itself. A
  CAPTCHA on a filled document is no longer hidden from the
  [sign-in notices](0269-one-call-sign-in-and-no-automation-flag.md#decision).
- **More reaches the AI provider:** the text and pictures of signed-in and
  half-signed-in pages and full addresses. **An API key, token or sign-in
  link on a page the bot reads goes there too.** Screenshots were never
  filtered.
- **A secret filled into a plain text field is readable by the bot
  afterwards,** such as an API key, or a password the user approved there.
  So is a one-time code that a saved login or a secure form filled in.
- **Masking is a filter, not a boundary.**
  - Screenshots aren't masked. A page that shows a password as text shows it
    to the model.
  - A site that splits, reverses or reformats a password gets past it.
  - A restart of the service forgets the passwords, while a page may still
    show them.
  - A password that is an ordinary word is masked wherever it appears. That
    can confuse the bot, and tells it something about the password.
  - Waiting for a text works on the real page. A bot, or a page steering it,
    could test guesses at a password that the page shows as text.
- **A code in chat isn't secret.** It stays in the chat history and its
  backups, reaches every paired device and goes to the AI provider. It must
  be used before it expires. Until then anyone who reads it could use it.
- **Phishing.** A malicious page can make the bot ask for a code. Only the
  guidance to use it on the site it is for limits that.
- **Update** the browser service image to see filled pages, and the engine for
  the codes and unfiltered answers, in either order. An older service still
  hides the page, and the engine still copes with that. The image pinned in
  the [Dokploy template](../../deploy/dokploy/compose.yaml) predates this.
- This record states the contract. It doesn't say that the contract is
  tested. It was **not tried with a real site**, Google included, or with a
  real AI model.

See [setup](../../README.md#one-time-codes-in-chat), the tool contracts of
[`/secrets`](../documents.md#agent-tool-secrets) and
[`/ask`](../documents.md#agent-tool-ask), and the
[security limits](../security.md#after-a-direct-fill).

## Open questions

None yet.
