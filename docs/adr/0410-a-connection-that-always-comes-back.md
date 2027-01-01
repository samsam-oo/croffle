# 0410 — A connection that always comes back

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner
- Owner directions, 2027-01-01 (summarized from Korean):
  - Reconnecting sometimes fails and the spinner turns forever. Find the cause
    and fix it.
  - The engine may be away for a few seconds while it is updated; clients
    reconnect by themselves.
- Drafted details, not individually owner-approved: every time limit below, the
  attempts after a protocol mismatch, and the update notice for a page that can
  no longer connect.
- Amends [0375](0375-typed-rpc-and-rest-retirement.md) in part: an `invalid`
  protocol error still ends its connection, but no longer ends reconnecting, and
  the 30-second limit of a subscription counts per attempt.

## Context

The causes that were found, each now reproduced by a test:

1. **An outage of more than 30 seconds ended the log for good.** The time limit
   for catching up with the log went on while there was no connection. When it
   passed, the page dropped its subscription and nothing started another one,
   not even the browser's `online` event. This also hit a computer that slept,
   whose timers fire at once when it wakes.
2. **A phone app came back to a dead connection.** Going to the background
   closes the connection. What ran right after that, such as telling the engine
   that the chat is no longer on screen, opened another one. It was suspended
   with the app and still looked open later. The page then waited for it until
   the time limit of cause 1 passed.
3. **A page that did not understand the engine gave up.** After an update the
   engine can send what an older page does not know. That ended the connection
   for good, without a way to the newer page.
4. **A slow engine could sign a device out.** When the key was not checked
   within 10 seconds, for example because the database was busy or the page had
   been suspended, the engine answered `unauthorized`, and the page forgot its
   key.
5. **A connection that died without a word** was noticed only by the next
   regular ping, up to 35 seconds later, also right after waking.

## Decision

1. **Every step has a limit that leads to the next attempt.** Connecting and
   signing in take at most 10 seconds, catching up at most 30 seconds for each
   attempt, a ping 10 seconds. After each the page tries again, with pauses of 1
   to 30 seconds. An outage has no limit. What was already received is not read
   again.
2. **Being used again counts at once.** On `online`, `focus`, `pageshow` and
   when the page is shown, a pause ends and an attempt starts. A connection that
   looks open has to answer a ping within 5 seconds. What is overdue by the
   clock is replaced, whatever its timer says.
3. **A phone app in the background opens no connection.** Calls made there wait
   for the next one, within their own time limit. Coming back always starts a
   new connection.
4. **No refusal but that of the key is final.** After any other error the page
   starts over after 30 seconds, or at once when it is used again. Only
   `unauthorized` forgets the key and `forbidden` shows the suspended account,
   as before.
5. **A page the engine no longer understands looks for a newer one.** It checks
   at each such failure, and shows the existing update notice with **Reload**.
6. **Late is not unauthorized.** The engine answers `unavailable` when signing in
   took too long.

Actions are still never sent twice: a call that may have reached the engine
fails when its connection is lost.

## Alternatives considered

- **Reload the page by itself after a protocol mismatch.** Not chosen: it would
  lose what is being written.
- **Poll the engine's health over HTTP.** Not chosen: a second opinion about the
  same connection, with its own ways to be wrong.
- **Keep the connection of a phone app in the background.** Not chosen: the
  system suspends it at a time of its own.

## Consequences

- The engine and the page it serves are enough. No new app build, protocol
  change or migration is needed.
- A page from before this change still gives up after 30 seconds. Reload it, or
  reopen the app, once after the update.
- Checked with simulated connections and with a real engine that was stopped and
  started under a page in Chromium. A real iPhone, and a computer that really
  sleeps, are unverified.

## Open questions

None yet.
