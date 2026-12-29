# 0326 — Folder heads with faces and a line under the pinned chats

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction, 2026-12-30 (summarized from Korean): from rendered variants
  of the chat list the owner picked closed folders as closed cards, with small
  faces of the bots inside, and asked for a visible divider between the pinned
  chats and the rest. After seeing the cards in the app, the owner changed one
  thing: a folder that isn't selected must not have a highlighted color. An open
  folder stays a card, as chosen for 0300.
- Drafted for this change and not approved individually: everything else below,
  above all the sizes and gaps, which faces show, the fill of a folder closed
  over the open chat, and where the line stops.
- Supersedes in part [0300](0300-calm-floating-chat-layout.md) (proposed, its
  text unchanged): item 7, where closed folders and chats formed one tight list
  and a closed folder looked unlike the head of an open one, and item 8, where
  nothing but a gap stood under the pinned chats.
- Unchanged: the number on a folder
  ([0169](0169-unread-messages-on-folders.md)), its unread messages only, and
  what a drop does ([0224](0224-private-folders-for-shared-rooms.md)).

## Context

In 0300 a closed folder was a quiet line of text and an open one a card. The
two did not look like the same thing, opening one moved what stood around it,
and a closed one told nothing about who is inside.

The line under the pinned chats showed only while a chat was dragged. At rest
only a gap told the pinned chats from the others.

## Decision

1. **Closed, a folder is only its head, without a fill.** It stands on the tone
   of the list, or of the card it is in, like a chat that isn't open. It gets a
   fill when a chat's row would: under the pointer, with keyboard focus and as
   the target of a drop.
2. **Open, it is a card** that groups its chats. The card adds its fill and the
   rows below, and moves nothing in the head. This holds for a folder and for
   one inside it. Deeper ones have the same head but no card, as in 0300.
3. **The head** has the title at the left. At the right are the faces, the
   unread number or the dot of a busy chat, and the chevron. It is 36px high on
   wide screens, 32px in Compact Mode and 48px on phones. A folder keeps a gap
   of 4px to what is around it, open or closed.
4. **Faces.** A closed folder shows up to three small faces of the bots in it
   and in its subfolders, each once, in the order of its chats. Nothing tells
   how many more there are. A shared room adds its bots or, without one, its
   first person. The faces barely overlap and keep a thin gap in the tone
   behind them. An open folder shows none, as its rows have them.
5. **Actions.** With a mouse, the actions button takes the place of the faces on
   hover and keyboard focus. The number and the chevron stay beside it. On touch
   and on phones it always shows, after the chevron.
6. **The open chat in a closed folder.** The folder takes the fill of the open
   chat, whose own row is hidden, and says "Holds the open chat" to screen
   readers.
7. **The line.** While there are pinned chats and anything below them, a thin
   line in the tone of borders stands between, with 8px on either side, from
   edge to edge of what the rows hold. This is the same on wide screens, on
   phones and in Compact Mode. It gets stronger while a chat is dragged, and
   again when a drop would pin or unpin it. With only pinned chats it shows just
   while one is dragged.

## Alternatives considered

- **A closed folder as a filled card.** Picked from the variants, built and
  dropped the same day: every folder looked highlighted without being selected.
  It also needed a lighter fill for the open chat to stand out from the cards.
- **A closed folder like a chat,** with a tile of faces and the latest message.
  Rendered, not chosen.
- **A closed folder as one line with a folder icon.** Rendered, not chosen.
- **More overlap between the faces.** The variant the owner saw had it. It cut
  visible pieces out of the pastries, whose outlines differ.
- **"+2" after the faces.** It would tell how many are inside, which the owner
  ruled out for folders.

## Consequences

- Several closed folders take more room than before: 40px each instead of 28px
  on wide screens.
- A folder's icon now shows only on the copy that follows a drag.
- In light, fills inside an open card are a little darker, so the head of the
  card under the pointer doesn't take the tone of the list.
- No engine, wire or API change.
- Looked at in headless Chromium only, on sample data. Not verified: a real
  phone, Safari or any other WebKit view, and faces of real shared rooms.

## Open questions

- Whether the drafted details are accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
