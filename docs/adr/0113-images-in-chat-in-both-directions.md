# 0113 — Images in chat, in both directions

- Status: proposed
- Extended by proposed
  [0435](0435-images-in-question-cards-and-photo-answers.md): existing
  uploads also supply photo answers, retained under `ask_resolved`.
  Its database count, text-only wire count, retry and privacy contract
  amend these image rules only for question answers; no new table or UI.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): Codex's image generation and `/images` also in channels and chats
  of connected apps.
- Amended in part by [0358](0358-images-from-nodes-and-every-bot.md)
  (proposed): items 8 and 10, pictures made by every bot through the Codex
  accounts chosen for it, Codex's own tool only where the answering account is
  the first of them, and `/images` with image files from a node.
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the owner asked (summarized from Korean) to be able
  to send images to the AI and to have the AI show images in the chat, as
  in OpenMausBot, several at once in both directions. Only that is decided.
  Everything else below (formats, limits, storage, routes, the `/images`
  action, and the wording in the app) is drafted for this change and not
  approved by the owner.
- Amended in part by [0335](0335-same-tools-and-prompt-for-every-run-of-a-session.md)
  (proposed): item 8, Codex's image generation also in automatic turns of the
  user's own chats.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Amends, in part (their texts are not rewritten):
  - [0016](0016-m2-core-pairing-events-chat-approvals.md) item 5: a chat
    message can carry images and can then be without text;
  - [0065](0065-steering-a-running-reply.md): a steering message can carry
    images too;
  - [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md): Codex's own
    image generation is no longer switched off in every turn (item 8);
  - [0103](0103-compact-mode-for-the-chat-list.md): `last_message` can carry
    `image_count`, and then its text can be empty.
- Unchanged: Markdown images in messages stay source text and load nothing
  ([0041](0041-chat-markdown-and-formatting.md) item 3), and the AI's own
  screenshots stay live only and are never stored
  ([0086](0086-continue-work-in-the-same-window-and-tab.md) item 10).
- Amended in part by:
  [0157](0157-show-a-screenshot-the-ai-just-took-in-the-chat.md) (proposed):
  `/images` can also show a screenshot the AI just took, and one sent that
  way is stored. Other screenshots are still never stored.
- Note (2026-12-29): proposed [0318](0318-files-in-chat.md) adds files to
  messages. Images and files are at most 6 together, both can be dropped or
  pasted anywhere in the chat, and the app turns WebP, HEIC where the browser
  can open it, other formats it can open, and images that are too large into
  JPEG on the device. What the engine takes is unchanged.
- Amended in part by [0433](0433-tables-tool-steps-questions-and-pictures-in-chats.md) (proposed): a tile paints
  a small copy of its picture; the viewer shows the original.

## Context

A chat message was text only. A user who wanted to ask about a photo, a
design, or an error on screen had to describe it, and a bot that found or
made a picture could only write its address. The only images in a chat were
the screenshots the AI took itself, which are not kept.

Forces: event and WebSocket frames are capped at 64 KiB and every paired
device replays the log, so image bytes do not belong there; the log is
append-only, so a file name or a private address in it stays for good; both
CLIs take images as input of their own; an image file is untrusted input;
and a picture address that a model picks is a network request that a model
picks.

## Decision

1. **Both directions, several at once (owner-directed; limits drafted).** A
   message to a bot and a gallery from a bot each hold 1 to 6 images in a
   fixed order. Each is a PNG or JPEG of at most 4 MiB, together at most
   8 MiB. This holds in direct and group chats, new and existing. Images in
   Discord, Slack, webhooks, and connected apps are not part of it.
2. **Sending (drafted).** "Attach images" in the message field takes
   several files; pasting and dropping work too. Each image shows as a
   preview with "Remove image N". A message can be images alone, without a
   made-up caption in the log. Nothing is uploaded before the message is
   sent, and a failed upload keeps the draft with its images. A node action
   such as `/run` cannot carry images.
3. **Upload, then send (drafted).** `POST /api/chat/images` takes one image
   as the raw body, with `Content-Type` `image/png` or `image/jpeg`, from
   an active device, and answers `{"id":"<32 lowercase hex characters>"}`.
   An ID works for that device only, for one message, and for 10 minutes,
   and a device can have 24 uploads waiting. `SendChat` names them in order in
   `image_ids`. The engine takes over all of them in the transaction that
   stores the message, or none. Expired uploads are deleted at the next upload
   of any device, those of a revoked device with it.
4. **The engine checks the image, not its name (drafted).** It decodes the
   whole image, which must match the declared type and have at most 8000
   pixels per side and 40 million in all. A JPEG with damaged image data may
   pass, as in browsers. It stores the bytes unchanged, metadata included. No
   file name is sent or kept.
5. **What the log holds (drafted).** Only a number: `image_count` on the
   `user` event, and on the new event kind `assistant_images`, a gallery
   from the bot with an optional caption as its text. A gallery does not end
   the turn: an `assistant` event still follows, with empty text when the
   answer was images alone. Bytes, addresses, file names, and upload IDs are
   never in events, logs, or browser storage, except the host names of item
   10. `Ready` announces `chat_images`; without it the app does not offer to
   send images.
6. **Storage and reading (drafted).** The images are stored in PostgreSQL
   with the event they belong to and are kept as long as the chat.
   `GET /api/chat/images/<event cursor>/<index from 0>` answers one, only
   to an active device, with its own type, and with `no-store`. It takes no
   query string.
7. **To the model (drafted).** Codex and Claude Code get the images as
   image input before the text, not as text, in the user's order. That
   also holds for a fallback account, for every bot that answers in a group
   chat, members brought in later included, and for a message that steers a
   running reply. For images without
   text the model is asked to describe them; the log does not show that.
   Where earlier messages are quoted to a model, in a group chat or for an
   automatic turn, the images are not passed again; a group chat's quote says
   how many there were.
8. **From the model (drafted).** A picture that a CLI itself reports as
   part of its answer becomes a gallery at that place in the reply.
   Screenshots, tool results, and echoes of the user's images do not. For
   this, Codex's image generation is on, but only in turns that answer a
   message a paired device sent in the app, by members brought in included,
   and with the instruction to use it only when
   the user explicitly asks to create or edit an image. It stays off for
   schedules and other automatic turns, connected apps, channels, reviews, and
   the helper model. Claude Code has no image generation. One attempt of an
   account takes at most 24 pictures and 32 MiB from the CLI; a picture that
   is no PNG or JPEG or too large is left out and the reply goes on. A bot
   can also show pictures on purpose with the `croffle` action
   `/images {"images":[…],"caption":"…"}`: 1 to 6 entries, each the direct
   public `https` address of a PNG or JPEG, or a small `data:` URL. The
   caption is optional.
9. **Fetching an address (drafted).** The engine fetches it, not the app,
   under the rules for outgoing webhooks: public addresses only, the
   connection pinned to the address that was checked, no redirects, no
   proxy, no credentials, and a size limit while reading. The result is
   stored, so the app never contacts the site.
10. **Approval (drafted).** `/images` with an address follows the bot's
    "Commands and files" setting, because it makes a network request. With
    `data:` URLs alone it never asks. The approval shows the caption and the
    host name of each image, left out when it looks sensitive, never the
    address; the tool step is only `/images send`.
11. **Showing (drafted).** Images appear in order in the message, "Open
    image N" enlarges one, and the chat list says that a message has images
    when it has no text. An answer of images alone counts as a finished reply
    for phone notifications ([0107](0107-phone-notifications-without-an-account.md)),
    whose fixed text stays the same.

## Alternatives considered

- **Image bytes in `SendChat` and in events.** Not chosen: they do not fit
  in 64 KiB, and every device would replay them with the log.
- **Loading Markdown images.** Not chosen: a message could then make every
  device contact an address of its author's choice (0041).
- **Passing on the address the model gives and letting the app load it.**
  Not chosen for the same reason; the picture could also change or
  disappear later.
- **Files on a volume instead of PostgreSQL.** Not evaluated in depth: a
  second place to back up and to keep in step with the log.
- **Keeping the AI's screenshots as well.** Not chosen: they are taken
  without a decision to share them, and 0086 keeps them out of storage.
- **WebP, GIF, HEIC, or PDF, or shrinking images that are too large.** Not
  part of this change.

## Consequences

- Images go to Anthropic or OpenAI under the account that answers, in a
  group chat to each answering bot's, and also stay in the CLI's session
  files in that account's profile directory. Codex also keeps the pictures it
  generates there, and they count against that account's own image limits.
- The secret guard reads text only. A password or code in a picture is
  neither found nor hidden, and the location in a photo's metadata reaches
  the AI vendor.
- A proxy that someone puts in front of croffle must allow bodies of 4 MiB.
- The database and its backups grow by up to 8 MiB per message. Archiving
  a chat deletes nothing, and there is no way yet to delete one image.
- Every active device can open every image of the chats it sees. On plain
  `http` they cross the network in clear.
- With "Commands and files" on Auto, the default, a bot can have the engine
  request any public address, and the address itself can carry information
  out. The bot's browser already allows the same.
- Engine and app must be updated together: an older app does not show
  galleries.

## Open questions

- Whether the limits and the two formats fit everyday use, such as photos
  from a phone.
- Whether location and other metadata in a photo should be removed.
- Whether images should be deletable, or expire.
- Whether `/images` needs an approval category of its own.
- What the real CLIs do with several images in one message, in a resumed
  session, and while steering. The tests use fake CLIs.
