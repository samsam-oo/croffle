# 0148 — Upload a screenshot the AI just took

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24 (summarized from Korean): a screenshot the AI
  took should go to Discord directly, without being saved as a file first.
- Drafted for this change and not approved by the owner: everything specific
  below, namely the `screenshot` source and its number, the one picture kept
  per reply, what replaces it, the faults, Slack as well as Discord, and the
  shared permission with its new label.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Amends, in part:
  - [0086](0086-continue-work-in-the-same-window-and-tab.md) items 4 and 5:
    for the running reply the engine keeps the last picture the AI got, no
    longer only its digest. A picture is still not sent to the model twice
    in a row, and item 10 is unchanged; and
  - [0132](0132-per-bot-channel-actions-and-file-transfer.md) items 1 and 2:
    `upload` takes one more source, under `files.source.image`.
- Unchanged: the engine stores no screenshot the AI took
  ([0113](0113-images-in-chat-in-both-directions.md)), and approvals
  ([0053](0053-approval-settings-per-bot.md)) work as before.
- Amended in part by:
  [0157](0157-show-a-screenshot-the-ai-just-took-in-the-chat.md) (proposed):
  the AI can also show the picture in an app chat with `/images`, and it is
  then stored as a chat image, the alternative not chosen here. Uploads still
  store nothing.

## Context

The AI sees a screenshot only as a picture in the answer to its tool call.
`upload` ([0132](0132-per-bot-channel-actions-and-file-transfer.md)) takes
text, base64, an address, a file on a node, or a chat image, and a screenshot
is none of these. To send one, the AI would have to take it again with a
shell command and save it on the node, which needs more access and leaves a
file behind. The engine already has the bytes when it passes them to the AI,
but kept only a digest of them.

## Decision

1. **A source of its own.** A file of `/discord` or `/slack` `upload` can be
   `{"name":"screen.png","screenshot":123}`. `screenshot` is the positive
   whole number of one capture. As with the other sources, a file has exactly
   one. It works in app chats and in answers to people in managed Discord and
   Slack channels.
2. **The number comes with the picture.** The answer to a call that gave the
   AI a picture also names the file entry to use, with that call's event
   cursor as the number and a name that fits the format: `screen.png` for
   PNG, `screen.jpg` for JPEG. This holds for `/computer` `screenshot`,
   `get_window_state` with its picture, and `zoom`, and for `/browser`
   `screenshot`. There is no form for "the latest": the AI always names the
   capture it means.
3. **One picture, one reply.** The engine keeps only the last picture the AI
   got, in memory, until the reply ends. The next one replaces it, of
   whichever screen or browser. An input, a failed look, or a look without a
   picture does not. A capture left out as identical (0086 item 5) replaces
   nothing: the number given first stays valid, the note repeats it, and the
   repeated call's own number never works.
4. **The same bytes.** What is uploaded is the picture the AI got, not taken
   again, converted, or masked. Nothing is written to the database, a node,
   or a file. Approvals, events, and logs hold no picture; an approval shows
   the file name and the number.
5. **Permissions and approvals.** The source needs `files.upload` and
   `files.source.image`, now labelled "Use chat images and screenshots".
   Taking the picture follows "Computer use", uploading it "Channel
   messages". The upload needs no access to files on the node. The picture is
   looked up after the approval, so one replaced meanwhile is not sent.
6. **Faults.** `invalid` is a malformed request, such as a number that is not
   positive or a second source. `conflict` is a number that is unknown, was
   replaced, or belongs to another reply. `forbidden` is a missing permission
   or a refusal, by croffle or the platform. Nothing is uploaded a second
   time by itself, and after `unavailable` the file may have arrived.
7. **Only when asked.** The guidance tells the AI to upload a screenshot only
   when the user asks for it, and not to go around a fault with a shell
   command, a saved file, or base64. This is guidance, not a control.

## Alternatives considered

- **Saving the screenshot on the node and uploading the file.** Not chosen:
  it needs file or shell access and leaves a copy behind.
- **Passing it as base64.** Not chosen: the model would have to write out the
  whole picture.
- **Storing it as a chat image.** Not chosen: it would stay in the database
  and its backups, which 0086 and 0113 avoid.
- **An implicit "latest screenshot".** Not chosen: after another look it
  could send a different picture than the one the user meant.
- **Keeping several pictures.** Not chosen: more memory, and private screens
  kept longer, for little use.
- **A permission of its own.** Not chosen for now: it would add a switch, but
  see the open questions.

## Consequences

- A screenshot can be sent without shell or file access and without a saved
  copy. Anyone who can see the channel can then see it, and Discord or Slack
  keeps it under its own terms.
- Pictures are not filtered. Passwords, mail, or codes on the screen are sent
  too, and the approval does not show the picture.
- Where `files.source.image` is already on, which is the default, it now also
  covers screenshots. Where it is off, they are blocked with chat images.
- Each running reply can hold one picture of at most 4 MiB in the engine's
  memory, about a third more as base64.
- To send two screenshots the AI has to upload the first before it takes the
  second. A picture from an earlier reply has to be taken again.
- Not run with a real AI CLI, screen, Discord, or Slack.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether screenshots should have a permission of their own, and whether the
  approval should show the picture.
