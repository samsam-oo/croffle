# 0435 — Images in question cards and photo answers

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (H option A for both designs, 2027-01-01); backend fields, storage and compatibility details drafted

## Context

A card can hide the gallery or comparison immediately before it. The owner
approved H option A: large pictures below the question, small pictures
beside choices, a selection action in the enlarged view, and a separate
photo-answer question rather than a photo button on text answers. Cards
must compare pictures from several galleries, not only the latest six.
The owner permits changing `events_image_kind` but forbids a new table.
This change follows durable questions and late answers in
[0431](0431-questions-without-a-deadline.md), extending
[0116](0116-the-ai-asks-the-user-with-ask.md) and the existing image path in
[0113](0113-images-in-chat-in-both-directions.md).

## Decision

The approved design direction above is distinct from the following drafted
backend contract and [client details](#in-the-app).

- A question's `images` is an array of references such as
  `{"image":0,"gallery":1}`. Options of `single_select`, `multi_select`
  and `image_select` accept numeric `image` and optional numeric `gallery`.
  Both are zero-based integers; omitted `gallery` means 0/newest, 1 means
  the previous gallery, and so on. Only visible chat galleries sent by the
  same bot in the same chat and turn qualify, never channel-only galleries.
  The engine sets `image_cursor` on every referenced object, retaining the
  legacy question-level cursor on `image_select` when all image-bearing
  options share one gallery, irrespective of the header images' galleries.
  Several galleries and more than six references per card are allowed;
  each gallery still has at most six pictures and the prompt fits 256 KiB.
  Prompt pictures are not returned to the model with the answer.
- New type `photo` remains allowed in channel-only sessions, where
  illustrative gallery references are refused. It takes an answered submission
  `{"state":"answered","image_ids":["<32 lowercase hex upload ID>",…]}`.
  Each answered photo question has 1–6 IDs, distinct across the card,
  with at most six answer photos total. `skipped` and `delegated` keep
  their existing meaning. Upload at submission time through `ImageUpload`:
  PNG/JPEG, 4 MiB per picture, 8 MiB per card, full decoding, at most 8000
  pixels per side and 40 million pixels. Existing device ownership,
  single-use and ten-minute expiry apply.
- Shape errors, malformed or duplicate IDs and more than six photos return
  `400 {"error":"invalid"}`. After shape validation, a missing, expired,
  consumed or foreign upload, or more than 8 MiB of combined bytes, returns
  `400 {"error":"invalid_upload"}`. Neither refusal closes the card or
  partially consumes uploads. Consuming uploads, storing the answer and
  attaching pictures to the resolution commit together. Only an exact
  same-device retry of a successful photo submission succeeds again,
  including after transient full-answer cleanup; other retries conflict.
- Stored and model-visible photo answers replace upload IDs with
  `{"state":"answered","image_start":0,"image_count":2}`. Ranges are
  contiguous in prompt-question order, preserving submitted picture order
  within each question. Both providers receive every answer photo as image
  input, inline or in the existing late-answer continuation, only to the
  originally asking bot. Late photos load by resolution cursor before the
  continuation is claimed. Both adapters accept an ordered image list;
  the image-carrying CLI line cap grows from 13 to 24 MiB because Claude
  can echo the 8 MiB payload twice as base64 in one line. Answer photos
  are not screen observations and never enter live screenshot or focus
  capture. Answer JSON remains bounded by 32 KiB; bytes are separate.
  Photos are not eligible for remembered answers.
- `QuestionsGet` adds `photo_requests` for any prompt containing `photo`;
  ordinary `requests` and separate room-offer `cards` retain their meaning.
  Old clients need not parse an unknown photo question type.
- `ask_resolved` owns the retained photos. Its database `image_count` is
  the real count, but top-level wire/history `Event.image_count` stays 0.
  The existing JSON `text` adds `image_count:number` only for photo answers.
  There is **no new protobuf tag**: canonical decoders can reject unknown
  fields, and existing clients must not render a resolution as a normal
  image message. No bytes or upload IDs enter event text. `ImageDownload`
  reads photos by resolution cursor and zero-based index, authorized by
  that resolution's visibility. A visible question resolution from a
  hidden session does not grant access to that session's gallery events.
- Migration `0221` changes `events_image_kind` and adds a nullable retry
  digest to the existing `asking` row. There is no new table. The digest
  retains successful-submission identity after full-answer cleanup, not
  raw upload IDs or the original answer body.

See the [RPC contract](../rpc.md#questions-and-saved-answers),
[ask fields](../documents.md#agent-tool-ask) and
[privacy limits](../security.md#questions-to-the-user).

### In the app

As on the owner's sheets H-1 and H-2, option A:

- **Below a question** its pictures show whole at one height, 12rem, on a sunken
  ground. Several scroll sideways with the next one in sight and a count. Their
  room is taken before they load; a failed one offers a retry, and the question
  can be answered meanwhile. Pressing one opens the usual image viewer.
- **Beside an option** of a single or multiple choice a small picture stands at
  the end of its row. The row picks, the picture opens. `image_select` keeps its
  tiles.
- **The large view of an option** has its name, its place among the others and
  **Choose this one**, which picks it and goes back. It never sends the answer.
- **A photo question** has one tile to add photos, by the device's own picker
  with its camera, by dropping and by pasting anywhere on the card. Each tile
  opens its photo and has a way to take it out. Other formats become PNG or JPEG
  on the device, as for messages. The questions of a card share the limits.
- **Sending** uploads them one after another, with the state of each on its tile.
  The first failure stops it; what is filled in stays, and the next try goes on
  from that photo. Uploads are used again for four minutes only, and after
  `invalid_upload` all are uploaded anew. None of this changes the card's height.
- **Afterwards** the summary keeps small photos that open in the viewer.

Drafted, not on the sheets: an option with a picture makes a quick reply a
normal choice, and neither Inbox nor a notification answers a question with
pictures in place. Pictures are loaded only near the visible part of the log, and
tiles show small copies of them.

## Alternatives considered

- H option B, a photo button on a text answer, was not chosen by the owner.
- Keeping the newest-gallery-only rule cannot compare several sets of
  drafts and was explicitly rejected by the owner.
- A new photo-answer table is outside the owner's no-new-table constraint;
  existing image storage and the resolution event supply the association.
- A new protobuf image-count field would break canonical older decoders.
  Reusing top-level wire `image_count` would misclassify a resolution as an
  image message. The additive count therefore stays inside existing text.

## Consequences

Before upgrading, stop writers and back up the database including images,
with existing profiles and keys. Run migration `0221` after `0220` and keep
matching engine/assets. A pre-0221 engine must not serve a database with
photo resolutions; rollback restores the matching pre-upgrade backup and
engine together and loses later writes. See
[upgrade and operation](../../README.md#upgrade-and-operation).

Photos survive transient answer cleanup in clear in PostgreSQL and its
backups, and reach the answering provider and CLI session even when the
answer arrives later. Text secret checks do not inspect image contents,
strip metadata or prevent planted instructions. Counts, upload ownership
and retry digests are not a secure form, erasure guarantee or disclosure
grant; a digest can identify a guessed submission. Download authorization
remains bound to the visible resolution, not hidden source-chat history.

Not tried on a real iPhone or Android phone, in the native apps, with a
screen reader or with a real AI provider.

## Open questions

None yet. Scope and the separate client work are tracked in
[CONTEXT.md](../../CONTEXT.md#current-status).
