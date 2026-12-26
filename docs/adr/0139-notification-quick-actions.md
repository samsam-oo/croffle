# 0139 — Notification quick actions

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24: put “Answer needed” and similar labels on
  their own line above the name, and offer quick actions, including typing
  a reply directly in a Mac system notification.
- Drafted, not agreed individually: which questions qualify, fields,
  labels on buttons, checks before sending and behavior after a failure.
- Amends:
  - [0130](0130-notification-previews-and-opening-the-chat.md) items 3, 4,
    6 and 7: optional alert fields, and actions besides opening the chat;
  - [0116](0116-the-ai-asks-the-user-with-ask.md) item 11: some questions
    can be answered from the notification;
  - [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6: the
    Apple commands below carry more.
- Unchanged: opting in, permissions, eligible events, receipts, retries,
  the envelope's size and encryption, the gateway contract
  ([0127](0127-notifications-on-mac-iphone-and-web.md),
  [0131](0131-automatic-notification-previews.md)), and approvals.
- Amended in part by:
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  (proposed): approvals notify too, with "Review" as their only action
  besides "Dismiss" in Web Push. The text below is unchanged.

## Context

An alert already shows who wrote and what, but every response needs the
app. “Bot · Answer needed” also hides the most important part at the end
of a title that the system may cut off.

A notification is a poor place for a decision that needs context: it shows
at most 120 characters, may be old, and may belong to an earlier pairing.
A reply typed there must not end up in the wrong chat, count as an answer
by accident, or be sent twice.

## Decision

1. **The label above the name.** Where croffle controls the layout (the
   notice in an HTTP tab and Mac alerts), “Answer needed” or “Scheduled”
   stands on its own line above the name. The tab's notice also marks other
   replies as “New reply”; on a Mac they look as before. The alert's `title`
   keeps its suffix from 0130 for browsers and older apps. A client removes
   only the one suffix that matches the alert's type, so a bot or chat whose
   name contains “ · ” keeps it. On a Mac the label is the alert's title and
   the name its subtitle; the system decides how they look.

2. **Actions by platform.**

   | Where | Finished reply | Question fit for a quick answer | Any other question |
   |---|---|---|---|
   | Notice in an open HTTP tab | Reply inline | Text, Yes / No, or the choices | Open the chat |
   | Mac alert, local or authenticated Apple push | Reply inline | Text or Yes / No; choices open the chat | Open the chat |
   | Web Push over HTTPS | “Open chat” and “Dismiss” where the browser supports actions | Same | Same |
   | iPhone | Tap to open the chat, as before | Same | Same |

   Web Push offers no text field and no answer buttons: its worker has no
   device key and gets none. A click on the alert itself still only opens
   the chat, everywhere.

3. **Which questions qualify.** The engine decides, not the client. The
   request has exactly one question, as `form` or `quick_reply`, without a
   description, reason, recommendation, default or screen, and of one of
   these types:
   - `text` or `textarea` that accepts at least any length from 1 to 120
     characters;
   - `boolean`;
   - `single_select` with 2 to 5 options, without descriptions or details
     on them and without `allow_other`.

   The body of such an alert is “Card title · Question”, or only the
   question if both are the same, so that “Continue?” does not stand alone.
   If that exceeds 120 characters, would lose text with its formatting, or
   is refused by the secret guard, the question does not qualify. Every
   other question keeps the body of 0130 and is answered in the chat.

4. **Two optional alert fields.** `scheduled: true` marks a scheduled or
   check-back reply. `question` is
   `{"request_id":"<32 LOWERCASE HEX>","mode":"text"|"boolean"|"choice"}`,
   only with `answer_needed` and only under item 3. Both are in the paired
   lookup, the encrypted Web Push payload and the encrypted Apple envelope,
   never in the clear. Without them, an older engine's reply alert can
   still be replied to, and its question alert opens the chat.

5. **From the Mac alert to the app.** `macos_notify` also takes the two
   fields. `notification_open` keeps `binding` and `session_id` and may add
   one `response`:

   | `response` | Meaning |
   |---|---|
   | `{"type":"reply","text":"…"}` | A chat message |
   | `{"type":"answer","request_id":"…","text":"…"}` | The text answer to that question |
   | `{"type":"answer","request_id":"…","value":true}` | Yes or no |

   The app creates a response only from an action that fits an alert it
   showed itself or an authenticated envelope; a generic push has no reply
   action, nor has one whose visible text differs from its envelope. The app,
   its shell and the page each validate it. The event that wakes the page
   carries no content, and responses are never accepted from page events,
   URLs or the browser's worker. Answering does not bring a running app to
   the front. Responses wait in memory, in order, until the page is
   connected, and each is taken once. Quitting the app or changing the
   server discards them.

6. **Sending.** The paired page sends, over its existing connection, with
   no new engine route and no credential in the notification. Directly
   before sending it checks that the binding belongs to the current pairing
   on the same engine.
   - A reply is an ordinary message in that chat. One that may be a `/`
     command is refused and belongs in the chat.
   - An answer goes to `POST /api/asking` for that exact request in that
     chat, after reading the open question again and checking the answer
     against it. Never the chat's newest question instead. If it is closed,
     the answer is refused and **does not become a chat message**.
   - An action never approves anything, chooses a recommendation or default,
     or ticks “Remember”.

7. **Failure is shown, not retried.** A failed send reports an error without
   repeating the text: in the tab's notice, which keeps the draft, or for a
   Mac alert as a card in the app window with a button to open the chat.
   Nothing is sent again without a new action of the user, since the first
   attempt may have arrived. Typed text is not logged or put in web storage
   by croffle.

## Alternatives considered

- **Answering from the browser's system alert.** Not chosen: support for
  text fields varies, and the worker would need a credential to send.
- **Sending from the Mac shell or notification extension.** Not chosen: a
  second client with the device key, for the same result.
- **Treating a typed reply as the answer to a waiting question.** Rejected
  as in 0116: it may be about something else.
- **Every question type in the notification.** Not chosen: 120 characters
  are not enough to judge a form, a comparison or an upload.
- **Removing the suffix from the title.** Not chosen: older apps and
  browsers would no longer mark questions.

## Consequences

- Short replies no longer need a switch to the app. The Mac app must run
  and reach the engine to send; an action on an alert can start it.
- A failed response from a Mac alert is easy to miss: the card waits in a
  window that may be hidden, and the typed text is gone from the alert.
- Someone at an unlocked Mac can reply as its user, as they could in the
  open app. Text typed in an alert passes through the operating system.
- A question may be answered without reading the chat around it. Item 3
  limits this; it cannot rule out a misleading question.
- Which buttons appear, and whether they need a hover, a click or a longer
  look, is up to the system, its notification style and the browser.
- Not verified: system alerts and their actions on a real Mac, signed Apple
  push, and browser push services.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether the iPhone app should get the same actions.
- See [setup](../../README.md#notifications-optional),
  [security](../security.md#notifications) and [coverage](../quality.md).
