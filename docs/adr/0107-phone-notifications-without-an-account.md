# 0107 — Phone notifications without an account

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean):
  - notifications go through an anonymous gateway of croffle's own,
    without accounts and apart from OLLO;
  - the gateway is a small on-demand service with PostgreSQL, and its
    notification routes live under `/v1/notifications`, so that others can
    be added later;
  - the OLLO push is removed, and finished replies come first.
- Drafted for this change and not approved by the owner: everything else
  below, namely how a phone registers, the two tokens, what counts as a
  finished reply, when a phone counts as having seen it, limits and
  lifetimes, storage, the native command, and wording.
- Implementation: this record states the contract. It does not say that
  the contract is tested, or that a gateway is available.
- Supersedes, in part:
  - [0007](0007-pairing-and-authentication.md), only that push needs an
    OLLO account login;
  - [0009](0009-channels-and-push.md), only that push comes from an
    OLLO-hosted server;
  - [0019](0019-m5-channels-hosted-push-and-telemetry.md) item 6, and its
    routes and mock in items 8 and 9. The OLLO login, the push for approval
    requests, `/api/hosted*`, and `CROFFLE_OLLO_URL` are removed without an
    alias.
- Amends, in part:
  - [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6: one
    more native command, on iOS only;
  - [0026](0026-settings-window-and-autosave.md) items 1 and 4: the page
    "Notifications" in General instead of "OLLO" in Connections;
  - [0078](0078-one-engine-secret-key.md): one more kind of file encrypted
    with a key derived from the engine secret key;
  - [0104](0104-the-ai-manages-croffle-itself.md) items 2 and 4: the
    operations `hosted`, `hosted_login`, and `hosted_logout` are gone, and
    turning notifications on stays with a person.
- The texts of these ADRs are not rewritten beyond a note.
- Superseded in part by:
  [0121](0121-send-tokens-that-carry-the-phones-address.md) (proposed,
  owner-directed): the gateway no longer stores the phone's push token, not
  even encrypted; the encrypted send token carries it. That changes the form
  of the tokens, the confirmation, and what is stored (item 9), the end of a
  registration, now 90 days after it was confirmed (item 10), and the
  replacement of an earlier one, which the app now ends itself (item 3).
  `ios_notifications` gains the action `renew` (item 4).
- Amended in part by:
  [0114](0114-choose-the-server-in-the-iphone-and-mac-app.md) (proposed):
  the app can change its engine without a new build. Items 4 and 7 stand:
  one gateway per build, and a registration for one paired device. Once
  another engine has opened in the app, the app ends the registration made
  for the earlier one.
- Amended in part by:
  [0116](0116-the-ai-asks-the-user-with-ask.md) (proposed), items 2, 5, 6,
  and 9: a waiting question of a bot also notifies, as `answer_needed`, which
  the gateway has to accept. The text below is unchanged.
- Superseded in part by [0127](0127-notifications-on-mac-iphone-and-web.md)
  (proposed): instead of the iOS-only switch in item 12, Mac also has
  local alerts and Apple push, and browsers have Web Push on HTTPS or
  in-page notices on HTTP. Items 5 and 6 describe Apple push, not Web Push.
- Superseded in part by [0130](0130-notification-previews-and-opening-the-chat.md)
  (proposed): items 1, 2, 5, 8 and 9 gain an optional encrypted preview and
  chat destination. The gateway still sees no chat content. This also
  answers the question below about opening the chat.
- Superseded in part by [0308](0308-hold-phone-alerts-while-using-a-computer.md)
  (proposed), items 6 and 10: a computer in use holds alerts for the phone.
  An open browser alone still does not, and held alerts wait in the database.

## Context

Under 0019 a push needed a login at an OLLO service that never existed, and
was sent only for approval requests. Since
[0046](0046-automatic-approval-by-default.md) approvals are automatic by
default, so it would hardly ever have been sent. What people wait for is an
answer.

Forces:

- Only the publisher of an app can send to it: Apple and Google accept
  notifications for an app only with its publisher's credentials. These
  cannot be shipped with an engine that anyone runs, so something hosted
  has to stand between the engine and the phone.
- croffle has no user accounts, and a notification is no reason to start.
- That hosted service sees traffic from everyone's engines. It should learn
  as little as possible, and nothing about a chat.
- Without accounts, something else must keep strangers from sending to a
  phone.
- The page in the app window comes from the engine, possibly over plain
  HTTP. It must not decide where the phone's push token goes.

## Decision

1. **A hosted notification gateway, without accounts (owner-directed).** It
   holds the credentials for Apple's and Google's push services and passes
   on fixed notifications. It is a separate service and not part of this
   repository. The engine contacts none by default: `CROFFLE_GATEWAY_URL`
   names its HTTPS origin, and unset or empty turns the feature off.

2. **One notification: a finished reply (owner-directed).** The phone shows
   the title "Croffle" and the text "Reply finished." There is no
   notification for approval requests, reminders, channel messages, or
   failed, stopped, or partial replies.

3. **The phone proves that it is that phone.** The iOS app asks for iOS's
   permission, gets the phone's push token, and registers it with a random
   `nonce`. The gateway answers through Apple with that `nonce` and a
   random `proof`. Only an app that gets the notification can send both
   back, and only then does the gateway issue two tokens:
   - `send_token` can only send this one notification to this one phone.
     The app hands it to the engine;
   - `revoke_token` ends the registration. It stays in the phone's
     Keychain; neither the page nor the engine gets it.

   A new confirmed registration of a phone replaces its earlier one. An
   unconfirmed one changes nothing.

4. **The app is built for one gateway.** The gateway's address is fixed when
   the iOS app is built, also with `CROFFLE_GATEWAY_URL`. If the engine
   names another one, the app refuses instead of sending the push token
   there. The page gets a single native command, `ios_notifications`, with
   `enable`, `disable`, and `sync`. It returns the send token or `null`,
   never the push token or the revoke token.

5. **What the engine sends.** For every finished reply and every device with
   a send token, `{"kind":"reply_finished","id":"…"}`. The `id` is a hash
   that means nothing outside the engine and stays the same when the
   request is repeated, so that a reply is shown once. There is no text,
   bot, chat, or device name, or number.

   A finished reply is a stored, visible answer of a bot in a direct or
   group chat, including one to a scheduled prompt. Conversations in Slack
   and Discord, and work that one bot does for another, send nothing.
   Replies from before the engine started send nothing.

6. **No notification for what the phone already has.** After a finished
   reply the engine asks each open connection to confirm what it received.
   A phone that confirms within 3 seconds gets no notification. A
   connection that is merely still open, as with an app in the background,
   does not count. Other devices do not matter: an open browser on the
   desktop does not silence the phone. One that arrives while croffle is
   open in front is not shown.

7. **It ends with the device.** Notifications belong to one paired device.
   Revoking it deletes its registration in the engine at once, and every
   attempt checks that again. Turning them off, or disconnecting the
   phone, works from both ends, and either is enough: the engine forgets
   its token, and the phone revokes the registration at the gateway, later
   if it is offline.

8. **Routes of the engine,** for paired devices only and about the calling
   device alone:

   | Request | Body | Answer |
   |---|---|---|
   | `GET /api/notifications` | none | `{"gateway":"<ORIGIN>"\|null,"enabled":true\|false}` |
   | `POST /api/notifications` | `{"send_token":"<TOKEN>"}`, or `null` to remove it | the same |

   The send token is a file encrypted under the engine secret key in
   `notifications/` of the AI home and bound to its device and gateway.
   PostgreSQL holds the device, the gateway's origin, and the file's name
   (migration `0061`).

9. **Routes of the gateway,** as the engine and the app use them. All tokens,
   `nonce`, `proof`, and `id` are 64 lowercase hex characters:

   | Request | Credential and body | Answer |
   |---|---|---|
   | `POST /v1/notifications/registrations` | `{"platform":"apns"\|"fcm","environment":"sandbox"\|"production","token","nonce"}` | `202`, and the proof as a notification |
   | `POST /v1/notifications/registrations/confirm` | `{"nonce","proof"}` | `200` `{"send_token","revoke_token"}` |
   | `DELETE /v1/notifications/registrations` | revoke token | `204`, also when already gone |
   | `POST /v1/notifications/send` | send token; `{"kind":"reply_finished","id"}` | `204`, also for a repeated `id`; `410` no longer registered; `429` too many; `502` or `503` try again |

   Credentials are sent as `Authorization: Bearer`. The gateway keeps the
   two tokens as hashes and the push token encrypted.

10. **Limits.** At the gateway: 5 registrations of a phone in 10 minutes and
    120 of all phones in a minute; 30 notifications a minute and 1,000 a
    day for a phone; a proof counts for 10 minutes; a registration ends 90
    days after its last notification. The app registers again when it is
    opened and its registration is over 30 days old, the push token changed,
    or the engine lost its token. In the engine: up to four attempts
    over about three minutes, a longer wait only if the gateway asks for at
    most five minutes, and at most 64 notifications waiting, in memory
    only. After that a notification is dropped. Apple and Google keep one
    for at most an hour for a phone that is offline.

11. **A person turns it on.** iOS asks on the phone itself, so the AI has no
    `/manage` operation for it. It can open the page in the app.

12. **iPhone first.** Settings → Notifications has the switch in the iOS app
    only; elsewhere it says so. The gateway can deliver through Google's FCM
    too, but there is no Android app that registers: the Android shell
    cannot pair at all yet (0018 item 6).

## Alternatives considered

- The OLLO login of 0019: replaced by the owner.
- An account or an installation credential for every engine: not chosen; the
  proof from the phone does the same without knowing anyone.
- Letting the engine register the phone: not chosen; the engine would then
  hold the push token and the right to end the registration.
- The name of the bot or the start of the reply in the notification: not
  chosen; the gateway and Apple would see it.
- Web push for browsers: not evaluated in depth.
- Retrying from a durable queue: not chosen; a late "Reply finished." is of
  no use.

## Consequences

- The gateway sees each registered phone's push token, the network
  addresses of the phone and the engine, and when a reply finished. It can
  tell how often bots answer, not what they say. Apple sees the
  notification itself.
- Notifications are a convenience, not a guarantee. The gateway, Apple, or
  iOS may delay or drop one, and a restart of the engine loses those that
  wait.
- Whoever gets a send token can make that phone show "Reply finished." up
  to the limits, and nothing else. Script on the engine's page can read it
  while the app hands it over.
- Whoever knows a phone's push token can make a registration notification
  appear on it, within the limits, but not complete the registration.
- Anyone can use up the shared registration limit without an account, and
  so keep others from turning notifications on for a while. Existing
  registrations go on working.
- Self-built iOS apps need a gateway that has credentials for their own
  bundle identifier and Apple team. The gateway's code is not published;
  the contract of item 9 is enough to write one.
- An engine moved to another gateway stops using its old send tokens, and
  the app has to be built again.
- Someone who used `CROFFLE_OLLO_URL` can delete it; it is ignored.
- Not verified: delivery to a real phone, any real Apple or Google service,
  and a deployed gateway.

## Open questions

- Whether this ADR is accepted.
- Whether approval requests, reminders, or failed replies should notify
  too, and whether a chat or bot can be muted.
- Whether the gateway should ask for proof that a genuine app registers
  (for example Apple's App Attest) before it is widely used.
- Android, once its key store exists
  ([0018](0018-m4-app-client-shell-and-device-credentials.md)).
- Whether opening a notification should lead to the chat. It names none
  today.
