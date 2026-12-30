# 0292 — The bot enters emails and names itself

- Status: proposed
- Item 8 amended by [0382](0382-security-notifications.md) (proposed):
  default-off workspace notices can include successful reads.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): `read` in every turn.
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29 (translated from Korean):
  "values that are not passwords, such as an email, may be typed by the AI
  directly even when they are managed in the vault."

  Everything else below was drafted by an agent and is not approved
  individually: the `read` operation, which kinds of field it returns, its
  conditions, and the wording of the bot's guides.
- Amends in part (all proposed):
  - [0237](0237-vault-and-secure-forms.md) items 1 and 6: values of a saved
    item never reach the bot;
  - [0265](0265-ask-for-the-account-first.md): when the bot proposes an
    account. What a proposed account does is unchanged.

## Context

The bot's guides sent everything on a sign-in page through `/secrets`. A form
could open for an email the bot already knew, although nothing in the code
kept it from typing the email with `/browser`. For a saved item it could see
names and field labels, never a value. Only
[1Password Login usernames](0257-onepassword-usernames-and-item-edits.md)
were visible to it.

## Decision

1. **The bot types what is no secret.** It enters an email, user name, name,
   address, URL and the like with ordinary `/browser` `fill` or `type`, on any
   site it works on for the user, also when Vault has the value. No
   `/secrets` form or card for these. Passwords, keys, tokens and recovery
   codes still go only through `/secrets`.
2. **Two-step sign-in.** Where a page asks only for an account the bot knows,
   it fills and submits that and calls `login` for the password. Where account
   and password are on one page, `login` fills both as before.
3. **`account` only when a choice is needed.** Passing it always brings up a
   card, even for a sole match. The guides now say to pass it only if the user
   wants a particular or different login or several may fit, not because the
   bot filled that email.
4. **Reading saved values.** `/secrets` gets
   `{"op":"read","origin":"https://…","item_id":"…"}` for one item from
   `search`. It answers only the fields of kind `email`, `text` and `url`:

   ```json
   {"fields":[{"id":"email","label":"Email","kind":"email","value":"alex@example.com"},{"id":"note","label":"Note","kind":"text","withheld":true}]}
   ```

   Fields of any other kind (`password`, `concealed`, `otp`, `api_key`,
   `ssh_key`, `file`, `custom`) aren't mentioned.
5. **`withheld`.** A value is left out if the
   secret guard takes it for a credential, alone or after
   the field's ID or label, or if it is over 1 KiB. The secure form can still
   fill it.
6. **Conditions.** The same turns as for `search`, an unlocked Vault, the
   exact HTTPS origin, an unexpired item granted to this bot with automatic
   approval, and Computer use on Auto. An item set to ask each time can't be
   read. There is no card: what doesn't fit is refused. All of it is checked
   again after the values were read, before the bot gets them.
7. **Linked items.** Each field has a reference of its own, so only those of
   the three kinds are asked of the provider. If one fails, the whole answer
   is `unavailable`. Live 1Password and Dashlane logins can't be read so.
8. **Record.** Vault activity gets the site and the outcome `read`, never a
   field or value; a refused attempt is `denied` or `failed`. There is no
   Inbox notice, since nothing was sent to a site.

## Alternatives considered

- **Values in the `search` answer.** Every search would open every matching
  item and ask providers, also when the bot needs no value.
- **Guidance only.** The bot could type only an email it knows from
  elsewhere, not one that is just in Vault.
- **`custom` fields too.** The kind says nothing about the content, and the
  item editor offers it for anything.
- **A setting per item.** It would be one more step for what the owner wants
  to work directly. The existing automatic approval is used instead.
- **An Inbox notice for each read.** It would alert for an email as for a
  password. Left open below.

## Consequences

- **These values reach the AI provider**, and with it whatever it keeps. The
  AI command line keeps tool calls and answers in its session files on the
  engine, not redacted.
- **They can end up in the chat history**: the bot can repeat one in a reply,
  which is stored like any text. The engine itself stores neither the
  `/secrets` call nor its answer in the event log, the database or its logs.
  An ordinary `fill` is logged without its text, and an approval on Manual
  shows only its length.
- **It applies to existing items without a new consent.** After the upgrade a
  bot can read the emails, texts and URLs of every item it may already use
  automatically, including existing 1Password links with a website. Someone
  the bot answers in Discord or Slack can make it read and repeat them.
- **The kind decides, not the content.** A secret saved in a field of kind
  "Text" or "URL" is readable unless the guard recognizes it. The guard knows
  English names only and misses short or unusual secrets.
- A page can mislead the bot into entering such a value. "Only what the task
  needs" is guidance, not a check.
- The engine opens the sealed file of an item as a whole, so the other values
  are in its memory for a moment and are wiped as before.
- Activity keeps 100 entries, reads included, so many reads push out older
  ones.

**Implemented** as described, with migration `0130` for the new outcome.
**Not tried live:** a real AI model following the new guides, a real site, a
real 1Password account and the app showing the new entry.

## Open questions

- Whether reads should show in the Inbox.
- Whether answers in Discord and Slack should be able to read these values.
- Whether to warn in the item editor that text fields are readable.
