To work on the app against a real engine, run `pnpm dev` from the
repository root: it starts the database and the engine in Docker and
this Vite server on the host, on `0.0.0.0:5173` for a trusted LAN (see
the [README](../README.md#development-with-pnpm-dev)).

`pnpm --dir web run dev` starts this Vite server alone, on
`127.0.0.1:5173` only and without an engine, so the app cannot pair or
chat there.

Nodes are managed in Settings → Connections → Nodes, and one live screen
floats over the open chat, showing a node's desktop or a bot's browser
with a switch between them
([ADR 0071](../docs/adr/0071-nodes-in-settings-and-a-floating-screen.md)
and [ADR 0082](../docs/adr/0082-one-screen-for-computer-and-browser.md),
proposed). `src/features/screen/` holds the floating screen and the "Add
node" dialog, `src/features/settings/` the Nodes page. In the former,
`ScreenPanel.tsx` is the "Screen" button, the idle popup, and the choice
of what to show, `lifecycle.ts` when it opens, follows, and closes on its
own, and `ViewerFrame.tsx` the frame shared by `ScreenViewer.tsx` (the
desktop) and `src/features/browser/` (a bot's browser). The floating
screen opens on its own only from an `ai_screen` event that arrives live,
never from replayed events or from the text of a tool call.

"Step screenshots in chat" under the live screen, off by default, shows in
the conversation what that screen showed at the ends of a bot's steps.
`src/features/screen/shots.ts` copies them from the picture already on this
page and keeps the newest 12 in page memory until the choice is cleared or
the chat is left; `src/features/chat/ShotStrip.tsx` shows them.

The chat list is `src/features/roster/`, and the new-chat draft with its
"To" picker is in `src/features/chat/` (`NewChat.tsx`, `useNewChat.ts`,
`RecipientPicker.tsx`). A chat is created only when its first message is
sent; until then the draft lives in page memory. The "Helper model" page
is `src/features/ai/HelperPage.tsx` and "Archived chats"
`src/features/settings/ArchivePage.tsx`
([ADR 0074](../docs/adr/0074-flat-chats-folders-and-a-helper-model.md),
proposed).

What is already loaded stays on screen while it is loaded again. A new
chat opens at once and stays open even if the chat list could not be
reloaded yet, and "No bots yet" shows only once the bots are known.
Checking a connected account's models again keeps the choices loaded
before in the chat and on the "Helper model" page until the answer comes.
Reads that get no answer while the app is online show an error until they
succeed; a lost connection shows only the strip at the top.

Coming back to a chat shows its latest messages at once. The page keeps
them in memory for the ten chats left last, at most 80 events and 100,000
characters each, and drops them on a reload or when the device is
unpaired; a chat whose kept messages no longer join the live ones loads
again. Earlier messages load while scrolling up, and the messages in view
stay in place. "Jump to latest" keeps the messages shown until the latest
ones have loaded. An open chat holds up to 240 events; the pieces of a
streaming reply do not count, so a long reply never pushes the messages
above it out.

Design preview (dev only, fixture data, no engine): open `/#design-preview`
on either server.
