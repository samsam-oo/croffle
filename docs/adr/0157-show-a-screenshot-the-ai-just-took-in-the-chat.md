# 0157 — Show a screenshot the AI just took in the chat

- Status: proposed
- Amended in part by [0358](0358-images-from-nodes-and-every-bot.md)
  (proposed): the rejected alternative "Reading a picture from a file on a
  node" is chosen for files that are on a node already. Screenshots stay as
  they are here.
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24 (summarized from Korean): after one bot reply
  made 138 `/run` calls in 24 seconds, apparently to copy a screenshot off a
  node in small pieces, the user approved the proposed fixes. One of them is
  a direct way to show a screenshot in the chat; storing a screenshot they
  asked for is fine; and this must never happen again, for whatever reason.
- Drafted for this change and not approved by the owner: everything specific
  below, namely the `screenshot` entry of `/images`, its faults, what an
  approval shows, and the guidance.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0113](0113-images-in-chat-in-both-directions.md): items 8 and 10 gain a
    source, and its statement that the AI's own screenshots are never stored
    no longer holds for one that a bot sends with `/images`;
  - [0086](0086-continue-work-in-the-same-window-and-tab.md) item 10: such a
    screenshot also reaches the event log, as a count, and the database; and
  - [0148](0148-upload-a-screenshot-the-ai-just-took.md): its rejected
    alternative "Storing it as a chat image" is now chosen for `/images`. Its
    uploads to Discord and Slack still store nothing.
- Unchanged: where the pictures of tool steps show
  ([0154](0154-ai-screenshots-inside-their-tool-call.md)), and approvals
  ([0053](0053-approval-settings-per-bot.md)).

## Context

`/images` took an `https` address or a small `data:` URL. A screenshot the AI
just took is neither: it is on no public site and usually too large to write
out. A bot asked to send one into the chat had no direct way. It could save
the picture on the node and copy it out with `/run`, which answers at most
12 KiB per call, so in a script that means many calls. The engine already
holds the picture for the running reply (0148).

## Decision

1. **One call (user-directed).** An entry of `images` can be the object
   `{"screenshot":123}`, for example
   `/images {"images":[{"screenshot":123}]}`. The number is the one `upload`
   takes (0148 item 2), and the answer that brings the AI the picture names
   this request too. Entries of all kinds can be mixed and keep their order.
2. **The same picture, bounded as before.** The engine takes the bytes it
   holds for the reply, unchanged. The limits of 0113 apply: 6 images, 4 MiB
   each, 8 MiB together. Only the newest picture of the same reply works.
3. **Stored only when sent.** A screenshot is written to `chat_images` only by
   a successful `/images` call that names it, in one transaction with the
   gallery, and is then kept as long as the chat. Every other screenshot
   stays live only, as in 0086 item 10.
4. **Approvals.** Taking the picture follows "Computer use". Showing it
   contacts nobody and asks nothing more, like a `data:` URL. Beside an
   address that waits for approval, the approval names it `screenshot`, never
   with image data. The picture is looked up after the approval and before
   any address is fetched, so one replaced meanwhile is not shown.
5. **Faults.** `invalid` is a number that is not a positive whole number, or
   another field beside it. `conflict` is a number that is unknown, was
   replaced, or belongs to another reply. `limited` is too much data. After any
   fault nothing is shown, and no other picture stands in.
6. **Only when asked (guidance).** The guides tell the AI to show a screenshot
   only when the user asks to see it; not to rebuild one with a shell command,
   a file, or base64; not to move a large file in pieces or call actions in an
   open-ended loop; and to say instead that something is too large. This is
   guidance, not a control. The control is the limit on calls in one reply
   ([0156](0156-stop-replies-that-run-away-with-tool-calls.md)).

## Alternatives considered

- **Live only, in the opened tool step (0154).** Not chosen for a screenshot
  the user asks for: it is gone after leaving the chat, and a device that
  opens the chat later never sees it. The user accepted storing it.
- **Storing every screenshot.** Not chosen: most are the bot's own work, and
  0086 and 0113 keep them out of the database.
- **Reading a picture from a file on a node.** Not chosen: it needs file
  access and leaves a copy there.
- **Larger `data:` URLs.** Not chosen: the model would have to write out the
  whole picture.
- **An implicit "latest screenshot".** Not chosen, for the reason in 0148.

## Consequences

- A screenshot reaches the chat with one call, without shell or file access,
  and stays after a reload and on devices that open the chat later.
- **Whatever is visible on that screen stays in the database and its
  backups**, in clear and unfiltered: passwords, mail, and codes included.
  Every paired device can open it. Archiving the chat does not delete it, and
  there is no way yet to delete one image.
- The user is not asked before it is stored, unless "Computer use" is on
  Manual, and then only before the picture is taken. That a bot shows one only
  when asked is not enforced.
- To show two screenshots the AI has to show the first before it takes the
  second. A picture from an earlier reply has to be taken again.
- Nothing here stops a runaway script. That is the part of 0156.
- Not run with a real AI CLI, screen, or browser.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether chat images, these included, should be deletable or expire
  ([0113](0113-images-in-chat-in-both-directions.md)).
