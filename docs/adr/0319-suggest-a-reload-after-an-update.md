# 0319 — Suggest a reload after an update

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (in chat): when an engine update brings a new web
  client, a notice should suggest a reload, in the same place where "Organized
  chats" and archived notices show.
- Drafted, not approved individually: everything else below, including when the
  page looks, how it tells two clients apart, the wording, and what counts as
  unsent.
- Extends [0126](0126-chat-list-and-live-viewer-controls.md) (proposed), item
  4, with a notice that does not go away by itself.

## Context

The engine reads the web client once at startup and serves it from memory. A
page that is already open keeps the client it started with, also after the
engine came back with a newer one. It then lacks new features, and parts it has
not loaded yet, such as diagrams, are gone from the engine. Nothing told the
user.

A new client can only come with a restart of the engine, and a restart always
drops the page's connection.

## Decision

1. **The page looks when its connection is ready again after a break**, not on
   the first connect and not on a timer. It fetches `/` from its own origin,
   uncached and without the device key. The next break ends a check that still
   runs, so there is one at a time.
2. **The names of the built files tell the clients apart.** Names under
   `/assets/` hash what is in the file. If the served document names a script
   or stylesheet that the running document does not, the client is newer. The
   running document may name more, since parts loaded later add stylesheets.
3. **Anything unclear means no notice**: no answer within 15 seconds, a
   refusal, another type than HTML, and a document without built files, as from
   the Vite dev server.
4. **The notice is at the bottom of the chat list**, with the look of the
   notices there: "Croffle was updated", "Reload" and a dismiss button. It has
   no strip, stays until dismissed and is announced once, politely.
   - A notice with "Undo" shows above it. Neither replaces the other.
   - On wide screens it takes its own room below the list instead of floating
     over the last chat, because it can stay for long.
   - Dismissing hides it until a still newer client is served.
   - "Reload" is off while the engine is away, when the page could not load.
5. **The page never reloads by itself.** "Reload" reloads the address as it is,
   so the open chat stays open.
6. **It says "Reloading clears unsent messages." while there are any.** They
   are in the memory of the page only: text, images and files not sent yet, in
   private chats and the new chat, uploads still running, text in shared rooms,
   and sent messages that the engine has not confirmed or that failed.
7. **Replies need no warning.** The engine writes them whether or not a page is
   connected ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md), item
   8), and the page reads them from the log after the reload.

The engine and the protocol are unchanged.

## Alternatives considered

- **A version in `Ready`.** Not chosen: it needs a protocol field and a version
  that the build of the client and the engine agree on. The document already
  tells.
- **Looking on a timer.** Not chosen: a new client cannot appear without a
  break of the connection.
- **Reloading by itself when nothing is unsent.** Not chosen: it would take the
  reading position and open panels from somebody who did nothing.
- **Letting "Undo" hide the notice while it shows.** Not chosen: "Reload"
  would vanish under the pointer or the keyboard focus and come back.
- **Keeping drafts across a reload.** Not chosen here: it would store unsent
  text on the device, which is a decision of its own.

## Consequences

- An open page learns of an update within a moment of its reconnect.
- A check that fails is not repeated until the next break, so an update can go
  unnoticed until then.
- A page that was offline from its start until after the update does not look,
  since that was its first connect.
- A change to the document alone, without a changed script or stylesheet, is
  not noticed.
- The warning does not cover other input that a reload clears: answers not sent
  yet to a bot's question or a private question to a friend's bot, the "New
  bot" page with a running import, and forms in Settings.
- Pages open during the update that first brings this change do not have it yet
  and show nothing.
- Not tried: a real engine update, and the iPhone, Android, Mac and Windows
  apps, which load the same page.

## Open questions

- Whether the owner accepts the drafted details.
- Whether the warning should cover the other unfinished input as well.
