# 0231 — Check Mac screen permissions before asking

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (details pending)
- Amends [0051](0051-built-in-screen-on-macos-nodes.md) item 9 and
  [0153](0153-set-up-the-screen-with-the-node-on-a-mac.md) items 2–4 only.

## Context

A user reports repeated requests with the switches already on in System
Settings. A switch, what macOS allows the running app to do, and whether
Cua Driver has taken a picture successfully are different questions.

## Decision

1. Each authorized built-in viewer checks Screen Recording silently on open
   and Accessibility silently on its first takeover input. Only a missing
   permission can trigger a request, at most once per permission per running
   node. Each failed check still ends the stream without capture or input,
   respectively. Remember requests, never grants.
2. Keep explicit setup under [This computer](0171-this-computer-in-nodes-settings.md)
   and keep local confirmation for requests. Skip requests for access macOS
   already reports. If access still appears off after opening System Settings
   from Allow, offer a silent Check again, not another request.
3. Only missing or unconfirmed permissions can warrant the verified driver's
   guide. If the running driver reports both permissions but no successful
   direct capture, including a verification error, report `granted`, not
   `ready`. Neither state calls for the guide. Status checks never start the
   service, prompt or take a picture.

## Alternatives considered

Saving grants would miss revocations. Treating both driver switches as proof
of capture would hide failures.

## Consequences

After a missed prompt, use System Settings. If both the relevant switch and
app identity are correct but the check still fails, quit and reopen that app.
Starting a new node resets the request limits. Not verified on a real Mac.

## Open questions

None yet.
