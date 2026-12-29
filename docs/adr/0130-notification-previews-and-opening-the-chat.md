# 0130 — Notification previews and opening the chat

- Status: proposed
- Date: 2026-12-23
- Deciders: project owner
- Owner direction: show who replied and a plain-text excerpt of the actual
  reply or waiting question, up to 120 characters, without asking an AI.
  Previews start on, can be hidden per device, and clicking opens the chat.
  Encrypt Apple previews end to end, including through the gateway.
- Drafted, not agreed individually: wording, limits other than the excerpt
  length, routes, storage, encryption format, signing and click handling.
- Supersedes in part [0127](0127-notifications-on-mac-iphone-and-web.md)
  items 2–5 (fixed alerts, local command, payloads and click behavior),
  [0107](0107-phone-notifications-without-an-account.md) items 1, 2, 5,
  8 and 9, [0116](0116-the-ai-asks-the-user-with-ask.md) item 11 and
  [0121](0121-send-tokens-that-carry-the-phones-address.md) item 7 (fixed
  text and send contract only). Amends
  [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6 for the
  Apple commands. Uses [0078](0078-one-engine-secret-key.md) for storage.
- Superseded in part by [0131](0131-automatic-notification-previews.md)
  (proposed): the owner clarified that previews come with notifications,
  not a second choice. The preference routes and conditional omission of
  text in items 1 and 3–5 no longer apply. The original text follows.
- Note (2026-12-24): the proposed [0139](0139-notification-quick-actions.md)
  adds optional alert fields and quick actions to items 3, 4, 6 and 7. A
  plain click still only opens the chat.
- Note (2026-12-24): the proposed
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md) adds
  alerts for waiting approvals, with the optional field `approval` and
  session `0` for requests from channels.
- Note (2026-12-24): the proposed
  [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md)
  supersedes item 5 on the Mac only in how the app and extension share the key:
  through a file in an App Group, not the Keychain. The text below is unchanged.
- Note (2026-12-29): the proposed [0309](0309-previews-show-the-last-message.md)
  spells out which message is “the final visible reply text” of item 2.

## Context

“Reply finished” does not distinguish two bots, two chats, or a scheduled
reply. Opening the app still leaves the user looking for the conversation.
The Apple gateway needs to know where to deliver a push, not what was said
or which chat to open. A closed app cannot fetch that information on demand
from an engine that may only be reachable on the user's LAN.

## Decision

1. **Two separate choices.** “Replies and questions” stays off until the
   user enables it. “Show previews” starts on, including for existing
   pairings. Hiding previews removes both the title and the excerpt, not
   the notification or the destination. Permission, renewal, eligible
   events, acknowledgment and replay rules stay as in 0127. Neither choice
   is an AI operation.
2. **One formatter in the engine.** Use the bot's name, prefixed by the
   chat title in a group. Append “· Scheduled” for a scheduled or check-back
   reply (not the prompt) or “· Answer needed” for a waiting question.
   Limit the title to 96 Unicode scalar values. Use the final visible reply
   text or the first question, not a summary, prompt, tool output or list of
   choices. Use an image caption or an image label for an image-only reply.
   Remove Markdown formatting, controls and invisible characters, collapse
   whitespace and keep at most 120 Unicode scalar values in the body. Send
   plain text only, not attachments or markup. This is **not** redaction.
3. **One alert per destination.** Paired `GET /api/notifications/preferences`
   returns `previews` and `binding`; `POST` takes only the boolean `previews`
   and returns the same shape. The binding is a random, unique 32-character
   lowercase hex value stable for that pairing, not a credential. An alert
   contains `kind` (`reply_finished` or `answer_needed`), `session_id` (a
   positive decimal string), `binding`, and, only with previews, `title`
   and `body`. Migration `0075` keeps the choice and binding on the device.
4. **Live and browser delivery.** For opted-in, live WebSocket events only,
   a running Mac or HTTP tab asks the engine for the alert with paired
   `POST /api/notifications/preview` and a positive decimal `cursor` string.
   The engine checks eligibility, not a caller-supplied chat or text.
   `macos_notify` takes the kind, `sessionId`, binding and optional title
   and body; a local alert needs a bundle but no push key. A Mac app
   without a signed push entitlement remains local-only even if built with
   a gateway. HTTPS browsers use Web Push
   instead. The encrypted payload is the alert plus the opaque `id`.
5. **Apple key.** The signed app and Notification Service Extension share
   a Keychain access group. For an opted-in push registration, the active
   engine page in the main window can call `notification_key` with its
   binding over HTTPS or trusted loopback only. The app generates a random
   32-byte key, replaces it for a new binding and clears it on disable,
   disconnect or server change. The page passes it as `preview_key` (64
   lowercase hex characters) alongside a non-null `send_token` in the
   paired `POST /api/notifications`. No web storage, logging or gateway
   handoff of the key. The engine seals it with that registration. Without
   a key, send the old generic push. Hiding previews is not disabling push:
   keep the key to protect the destination.
6. **Apple envelope.** Keep the bearer token and `kind` and `id` of 0121.
   `POST /v1/notifications/send` optionally adds `sealed`. Encode the
   alert as UTF-8 JSON, right-pad with ASCII spaces to 1,536 bytes, and
   encrypt with AES-256-GCM. Authenticate the UTF-8 string
   `croffle.notification.v1:<kind>:<id>` as associated data. `sealed` is
   `v1.` followed by unpadded base64url of a fresh 12-byte random nonce,
   1,536-byte ciphertext and 16-byte tag, concatenated (2,089 characters
   including the prefix). The gateway forwards `kind`, `id` and `sealed`
   as top-level APNs fields with `aps.mutable-content` set to `1` and a
   generic `aps.alert`. It receives no title, excerpt, pairing binding,
   session ID or preview key in the clear. The extension authenticates and
   validates the alert before replacing the generic text. A missing key,
   unavailable extension, failure or timeout leaves the generic alert.
7. **A chat, never a URL from a push.** For an Apple push the app itself
   authenticates and opens the envelope again on a tap. No plaintext
   routing fields from a remote push are trusted. A local Mac click can
   use its local destination. `notification_open` takes a pending click
   from the app, including on launch. Browser clicks return to the same
   origin. Check the destination against the current pairing before
   opening `/chats/<session_id>`; a previous pairing or server must not
   select a chat. An old generic push without a destination can open only
   the app. A click does not answer a question, authorize an action or
   bypass pairing.

## Alternatives considered

- Keep fixed text everywhere: protects content on screen but leaves every
  chat indistinguishable. Keep this as a device choice instead.
- Forward text or a chat link in the clear through the Apple gateway:
  reveals private content or correlatable chat identifiers to a relay.
- Generate summaries with another model: changes the text, adds cost and
  sends content to another processor.

## Consequences

- Names and excerpts may appear on a lock screen and remain in notification
  history. Turning previews off is not a recall. Encryption protects the
  push path, not a compromised engine, its page, or the receiving device.
  The Apple gateway still sees delivery metadata, including kind and ID.
- Upgrade the gateway before sending envelopes. Apple push previews need
  the signed extension and matching profiles. Remote plain HTTP does not
  provision a preview key; Apple push there remains generic, without chat
  routing. Live Mac and HTTP notices remain possible on an unprotected LAN.
- See [setup](../../README.md#notifications-optional),
  [security](../security.md#notifications) and [coverage](../quality.md).
  This record does not establish signing, delivery or tap handling on real
  devices or at a deployed gateway.

## Open questions

None yet.
