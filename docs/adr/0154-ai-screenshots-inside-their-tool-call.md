# 0154 — The AI's screenshots inside their tool call

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24 (summarized from Korean): when the AI takes a
  screenshot, do not put the picture into the chat; keep it inside the
  tooling, visible once that is opened, even if it takes opening twice.
- Drafted for this change and not approved by the owner: the closed line in
  an approval card, and that pictures are hidden again when a list or step is
  closed.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0086](0086-continue-work-in-the-same-window-and-tab.md) item 10, only
    where a picture shows: no longer openly at its tool step or approval, nor
    below the line of a closed list; and
  - [0108](0108-tool-call-lists-closed-until-opened.md) item 4, only that
    the pictures of steps stay visible while a list is closed.
- Amends, in part: [0081](0081-tool-steps-in-plain-words.md) items 3 and 4:
  a step with a picture can be opened, also when it has nothing else to read.

## Context

Tool calls are closed until the user opens them
([0108](0108-tool-call-lists-closed-until-opened.md)), but the pictures the AI
took stood in the chat all the same. A bot that looks at a screen many times
fills the chat with pictures meant for its own work.

## Decision

1. **Inside the tool call (user-directed).** A picture the AI got from
   `/computer` or `/browser` shows only in the opened step of exactly that
   call. The user opens the list of tool calls, then the step. Nothing opens
   by itself when a picture arrives.
2. **In an approval card (drafted).** A picture from an approved call stands
   in its card under a line of its own, closed at first. The request, the
   decision, and the outcome stay visible as before.
3. **Hidden again when closed (drafted).** Closing the step or the list hides
   the picture, and a list opened again starts with its pictures hidden.
4. **What stays.**
   - A click enlarges an opened picture as before.
   - Which devices receive the pictures and when, and how long a page keeps
     them (0086 item 10). Opening a step loads nothing and brings back no
     picture that the page does not have.
   - Images that people send or a bot shows on purpose
     ([0113](0113-images-in-chat-in-both-directions.md)), and the picture
     beside a question ([0116](0116-the-ai-asks-the-user-with-ask.md)).
   - Approvals, scopes, events, what the AI receives, and uploads to Discord
     or Slack ([0148](0148-upload-a-screenshot-the-ai-just-took.md)).

## Alternatives considered

- Showing the pictures as soon as the list is open: not chosen; the user
  accepted opening twice, and a long list would fill with pictures again.
- A setting for showing them openly: not evaluated in depth.

## Consequences

- The chat stays short however often a bot looks at a screen. Seeing what it
  saw takes two clicks, or one in an approval card.
- This is not a privacy control. Every paired device that shows the chat
  still receives the unfiltered pictures, opened or not.
- The changed chat screens need the first-view review of
  [0032](0032-at-a-glance-ui-and-first-view-review.md).

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
