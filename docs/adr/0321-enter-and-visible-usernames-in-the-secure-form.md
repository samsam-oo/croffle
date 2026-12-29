# 0321 — Enter and visible usernames in the secure form

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (in chat, summarized from Korean): in the secure
  form Enter must go on to the next step, and the username field isn't a
  secret, so it must not be a password input.
- Drafted, not approved individually: everything else below, including what
  Enter does at each step, the pause, and which fields count as a username.
- Extends [0237](0237-vault-and-secure-forms.md),
  [0259](0259-one-time-login-for-another-site.md) and
  [0265](0265-ask-for-the-account-first.md) (all proposed). The separate
  confirmation of 0259 and the trust of
  [0260](0260-trusted-sites-for-secure-input.md) stand.

## Context

The form ignored Enter on purpose: "Enter in a field is not consent". It had no
submit button and dropped the submit event, so signing in took a click at each
step. Only the search box took Enter.

Every requested value was a password input, except a username that the form had
filled in from the bot's proposal. A bot chooses the kind of each field, so a
text field can stand for something sensitive.

The form opens by itself, possibly while the user types in the chat. The focus
therefore goes to the dialog, not to a field or button.

## Decision

1. **Enter in a field goes to the next field.** In the last one it does what
   the form's main button does, under the same checks. If a value is missing,
   it goes to that field instead. It does nothing while a request runs.
2. **Enter outside a field does the same for the step shown:**
   - **Sign in as …?** It uses the account.
   - **Search.** It searches. Once there are results it submits the login if
     one is chosen, else it goes to the list.
   - **List of logins.** Enter opens it and picks, as in every list. After a
     pick the focus goes to what is left: the first field, the confirmation or
     the main button.
3. **Enter never checks a box.** A login of another site needs its
   confirmation by Space or a press, and so does trust. Until then Enter only
   goes to that box.
4. **Enter that is not meant for the form doesn't count:** one that an input
   method takes, a held key, and in a multi-line field, where it breaks the
   line. On the dialog itself it counts only 0.7 seconds after the step
   appeared and after the last other key, since that may be typing for the
   chat. The same pause keeps a second press from submitting a login that was
   just found or picked.
5. **Emails and usernames are plain inputs**: kind `email`, or kind `text` with
   the ID `username`, `email`, `user` or `login`, in any case. That is the
   engine's rule for an account name. If the page's own input is a password
   input, the field stays masked. All other requested fields stay masked, other
   text fields too.
6. Phone keyboards show "next" or "go" to match.

The engine and the wire format are unchanged. In Vault and the 1Password item
editor the username already was a plain input.

## Alternatives considered

- **A submit button and the browser's own handling of Enter.** Not chosen: it
  never moves to the next field, and Enter on a checkbox differs per browser.
- **Focusing the first field or the main button when the form opens.** Not
  chosen: what the user types for the chat would land in a secret field or
  press the button.
- **Ignoring Enter until the user has pressed something in the form.** Safer
  against a slip, but "Sign in as …?" would still need a click first.
- **Showing every text field.** Not chosen: a bot can label a sensitive value
  as text.

## Consequences

- A sign-in can be done with the keyboard alone.
- **Enter is now consent.** Somebody who looks at the chat and presses Enter
  more than 0.7 seconds after the form opened, with no other key before it,
  answers the form.
- Checkboxes in this form no longer change with Enter, only with Space.
- Usernames are visible to anyone who sees the screen.
- The engine reports the type of the page's input only for a direct fill. For
  a separate POST a username is always visible.
- To repeat a search that already found something, use **Search**.
- Not tried: real phones, their keyboards, and real input methods.

## Open questions

- Whether the owner accepts the drafted details, above all the 0.7 seconds.
