# 0121 — Send tokens that carry the phone's address

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean): the notification
  gateway is stateless about phones. The send token is encrypted and carries
  what is needed to reach the phone, and the gateway's database holds no
  phone's address and no permanent registration.
- Drafted for this change and not approved by the owner: everything else
  below, namely the form and length of the tokens, the fields of the
  confirmation, the fixed lifetime, how a registration ends, what the gateway
  still stores and for how long, the answers `401` and `410`, and the way
  over from the earlier tokens.
- Implementation: this record states the contract. It does not say that
  the contract is tested, or that a gateway is available.
- Supersedes, in part:
  [0107](0107-phone-notifications-without-an-account.md)
  - item 3, only that a new confirmed registration of a phone replaces its
    earlier one;
  - item 9: the form of the two tokens, the body of the confirmation, when
    the gateway answers `401` and `410`, and what it stores;
  - item 10, only that a registration ends 90 days after its last
    notification.
- Amends, in part: 0107 item 4 (`ios_notifications` gains the action `renew`)
  and items 7 and 8 (when the engine forgets a token, and which form of token
  it takes).
- Unchanged: the proof through the phone, one gateway per build, who gets
  which token, when a notification is sent, its two kinds
  ([0116](0116-the-ai-asks-the-user-with-ask.md) item 11) and fixed texts,
  the limits, and that a new server in the app ends the earlier one's
  notifications ([0114](0114-choose-the-server-in-the-iphone-and-mac-app.md)).
- The text of 0107 is not rewritten beyond a note.
- Note (2026-12-23): the proposed
  [0130](0130-notification-previews-and-opening-the-chat.md) extends item 7
  with an optional `sealed` field on send. The two fixed texts become the
  fallback; the tokens and registration lifetime are unchanged.
- Note (2026-12-24): the proposed
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md) keeps
  the revoke token of item 2 in a private file on the Mac, not in the Keychain.
  The text below is unchanged.

## Context

Under 0107 the gateway kept a row for every registered phone, with its push
token (the address at Apple's or Google's push service) encrypted, for as
long as notifications kept coming. That made a lasting list of phones out of
a service that is meant to know as little as possible.

Forces:

- To send, the gateway needs the phone's address each time. If it does not
  keep it, whoever asks it to send has to bring it along.
- The engine and its page must not learn that address (0107 items 3 and 4).
- A token that is valid by itself cannot be deleted. Ending one early needs a
  record, and so does refusing a repeated or excessive request.

## Decision

1. **The send token carries the address (owner-directed).** After the proof,
   the gateway encrypts the phone's address and an end date into the send
   token, with a key that only the gateway has. It keeps no copy. For each
   notification it opens the token, sends, and forgets the address again. A
   token that was changed, or made with another key, does not open.

2. **Two tokens that cannot stand in for each other.** For the engine, the
   page, and the app both are opaque text:

   | Token | Form | Who has it |
   |---|---|---|
   | `send_token` | `s1.` and 64 to 6144 characters | the app and the engine |
   | `revoke_token` | `r1.` and 64 to 256 characters | the app only, in the Keychain |

   The characters are `A`–`Z`, `a`–`z`, `0`–`9`, `-`, and `_`, without
   padding. No other form is accepted. The revoke token does not contain the
   address. `nonce`, `proof`, and `id` stay 64 lowercase hex characters.

3. **The proof counts only for what was asked.** The confirmation repeats
   `platform`, `environment`, `token`, and `nonce` of the request, along with
   the `proof`. In between, the gateway holds only hashes of the proof and of
   those fields, for 10 minutes. A proof works once. A confirmation that does
   not match is refused and does not use it up.

4. **A fixed lifetime.** A registration ends 90 days after it was
   confirmed, however many notifications it has carried. The app registers
   again when it is opened and the registration is over 30 days old, as in
   0107. The other reasons given there stay too.

5. **The app ends the earlier registration itself.** Registering again
   replaces nothing at the gateway. Once the app has new tokens it revokes
   the earlier registration, and tries again later if it is offline. Until the
   gateway has been told, the 90 days are over, or Apple or Google reports
   that the phone's address is gone, the earlier send token goes on working.
   A `401` for a revoke token counts as done: the gateway has another key by
   then, which ended the registration too. The app keeps at most 8 revoke
   tokens to try again and drops the oldest first. It hands out no send token
   whose 90 days are over.

6. **What the gateway stores.** Only hashes made with its key, and what
   belongs to them, each with an end:

   | Stored | Counts until |
   |---|---|
   | The proof and the request it belongs to | it is used, or 10 minutes |
   | Counters for the limits | their time window is over, at most a day |
   | IDs of notifications sent or being sent | 48 hours after the last attempt |
   | Registrations that were revoked, or whose phone is gone | they would have ended anyway |

   There is no row for a registration that is in use. Rows past their end are
   deleted bit by bit while the gateway handles later registrations and
   notifications, so an idle gateway can hold them longer. The limits of 0107
   count per phone, not per registration, so registering again does not raise
   them.

7. **Routes of the gateway,** in place of the table in item 9 of 0107.
   Credentials are sent as `Authorization: Bearer`:

   | Request | Credential and body | Answer |
   |---|---|---|
   | `POST /v1/notifications/registrations` | `{"platform":"apns"\|"fcm","environment":"sandbox"\|"production","token","nonce"}` | `202`, and the proof as a notification |
   | `POST /v1/notifications/registrations/confirm` | the same four fields and `"proof"`, all required | `200` `{"send_token","revoke_token"}` |
   | `DELETE /v1/notifications/registrations` | revoke token | `204`, also when already revoked or expired; `401` not a revoke token of this gateway |
   | `POST /v1/notifications/send` | send token; `{"kind":"reply_finished"\|"answer_needed","id"}` | `204`, also for a repeated `id`; `401` not a send token of this gateway; `410` expired, revoked, or no longer known to Apple or Google; `429` too many; `502` or `503` try again |

8. **A refused token is forgotten.** On `401` and `410` the engine deletes
   the send token. The next time croffle is opened on the phone, the page finds
   that the engine has none and calls `ios_notifications` with `renew` instead
   of `sync`. If notifications are on in the app, it registers again and never
   hands out the earlier token; if they are off, nothing happens. Like `sync`,
   `renew` neither asks for iOS's permission nor turns notifications on; only
   `enable` does. After any other answer the engine keeps the token.

9. **No way back to the old form.** The gateway deletes the registrations it
   had stored and accepts no earlier token. The engine deletes the ones it has
   when it is updated (migration `0071`) and never sends one again, and the app
   does not try to revoke one. A phone that had notifications on proves itself
   again when the updated app is opened with the updated engine; the user does
   not have to turn them on again.

## Alternatives considered

- **Keeping the encrypted address in the database,** as in 0107: replaced by
  the owner.
- **A record of the current registration of each phone,** so that a new one
  ends the earlier one at once. Not chosen: it would be a lasting list of
  phones again, if only of hashes.
- **Extending the lifetime with each notification.** Not chosen: the end date
  is inside the token, so the gateway would have to hand out a new token or
  keep a record.
- **Letting the engine keep the address.** Not chosen, as in 0107: the engine
  and script on its page could read it.

## Consequences

- Someone who gets hold of the gateway's database finds no phone's address
  there. Without the gateway's key the hashes cannot even confirm an address
  that somebody already knows.
- The gateway still sees the address, while a phone registers and with every
  notification. "Stateless" is about what it keeps, not about what it
  learns. The network addresses and the times that 0107 names are seen as
  before.
- The engine now holds the phone's address in a form it cannot read.
  Whoever has both a send token and the gateway's key can read it.
- **A registration can outlive its use.** If the app loses a revoke token
  or never gets to the gateway again, that registration's send token stays
  valid until its 90 days are over. It can do no more than before: make that
  phone show the two fixed texts, within the limits.
- **Notifications alone do not keep a registration alive.** On a phone where
  croffle is not opened for 90 days they stop, without a message, until it is
  opened again. Under 0107 every notification extended the time.
- **The gateway's key decides over all registrations.**
  - Lost or replaced, it makes every token invalid at once. Each phone gets
    notifications again only after croffle was opened on it. Nothing is left
    to revoke then, as the earlier send tokens are dead too.
  - Leaked, it lets others read the address in any send token they have, and
    make valid tokens for addresses they know. Only replacing it helps.
- **The gateway's database decides over revocations.** If its records are
  lost, or restored from an older backup, revoked tokens work again until
  they expire, unless the key is replaced as well.
- The operator of the gateway cannot list the registered phones, and can end
  all registrations at once but not those of one phone.
- After the change, engine, app, and gateway have to be updated together.
  With one of them still older, no phone gets notifications. The app needs a
  new build.
- Backups of the gateway's database from before the change still contain the
  encrypted addresses until they are deleted.
- Not verified: a deployed gateway, any real Apple or Google service, and a
  real phone.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether 90 days, and renewing after 30, fit people who rarely open the app.
- Whether the gateway should accept an earlier key for a while, so that its
  key can be replaced without ending every registration.
- The open questions of 0107 stay open.
