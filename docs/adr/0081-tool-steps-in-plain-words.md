# 0081 — Tool steps in plain words, without internal commands

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the user showed an opened "Used computer" step with
  "By" and the node, `/computer@7 {"type":"screenshot"}`, "Output · for
  you", and "Screen observed", and asked (summarized) for a more
  descriptive step, without "By" and the like, that does not present
  croffle's internal commands as commands that were run. Everything else
  below (which steps still open, what they show, and the wording) is
  drafted while implementing it and is not owner-approved.
- Supersedes, in part:
  [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md)
  item 5, only that every tool step is a disclosure and that opening it
  shows who ran it and the exact command. Its phrases in progress, done,
  and failed, its rules for calls without a result, and pending approvals
  staying open stand.
- Amends, in part: [0073](0073-grouped-tool-steps.md) item 4 (the open
  list holds the steps as described here). Grouping, the closed line, and
  the rest of 0073 stand.
- Superseded in part by:
  [0088](0088-shell-commands-kept-out-of-the-shared-log.md) (proposed),
  only for the AI's `/run`: its step no longer opens to the command and
  output (item 4), also for older logs, and one that ran without an
  approval is logged as a label and a fixed outcome (item 5). The text
  below is not rewritten.
- Superseded in part by:
  [0100](0100-safe-details-and-elapsed-time-of-tool-steps.md) (proposed),
  only items 1 to 3: a step may name a service and tool, a page, a kind of
  memory, or a site, and one with such details or a known duration can be
  opened. That no step shows croffle's internal command or raw request,
  who ran it, or the node stands.
- Amended in part by:
  [0154](0154-ai-screenshots-inside-their-tool-call.md) (proposed), only
  items 3 and 4: a step with a picture the AI got can be opened and shows it
  there.
- Amended in part by [0433](0433-tables-tool-steps-questions-and-pictures-in-chats.md) (proposed): an opened step
  says only what its line does not, on one line.

## Context

[0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md) item 5
lets every tool step open to who ran it, the exact command, and its
output. For most steps that adds nothing: the bot is already named by the
reply around it, the command is croffle's internal request and not
something that ran on a computer, and the output is a fixed
acknowledgment such as `ok`, `Screen observed`, or `Browser action done`.
"Used computer" and "Used browser" also do not say what the bot did.

A few steps do hold something to read: a shell command and its output, a
file, messages from outside, or the reason a call failed.

## Decision

1. **Say what happened (user-directed; phrases drafted).** Computer and
   browser steps name the action like every other step: a screenshot
   reads "Checking the screen…", then "Checked the screen" or "Couldn't
   check the screen". An action the app does not know, or cannot read,
   gets a general phrase. The phrases are fixed: nothing from the request,
   such as typed text or an address, is put in them.
2. **No internals (user-directed; extent drafted).** A tool step never
   shows croffle's internal command or its raw request, who ran it, or
   the node it ran on, neither in the line, its tooltip, nor inside.
3. **A plain line when there is nothing more to read (drafted).** A step
   with nothing listed in item 4 is a line of text without a chevron and
   cannot be opened. That covers, for example, a computer, browser, or
   schedule step while it runs and once it is done with only an
   acknowledgment, and an answer that went only to the AI.
4. **Steps that still open (drafted).** A step stays a disclosure, closed
   at first, when it has something to read. The first three open while
   they run as well:
   - a shell command: the command itself, without croffle's `/run`
     prefix and with hidden characters revealed, and its output;
   - a file action: the path, the contents written, and any output;
   - a message sent to a linked room: its text;
   - other output that is more than an acknowledgment; text from a channel
     is still marked "External, untrusted";
   - a failure with a recorded reason: that reason. For computer input
     this includes an error the node reported as its result; the result
     of a shell or file action is always shown as it is, even when its
     text reads like an error. A look at the screen or a browser action
     logged only as failed is a plain "Couldn't …" line;
   - a call without a recorded or loaded result: what is known about it.
     It never reads as done.
5. **Display only (drafted).** This covers the AI's tool steps in the web
   app's chat, alone or in a group. Approval cards, pending or decided,
   and node actions typed in chat keep what they show. Events, the wire
   schema, HTTP routes, logs, and what the AI receives are unchanged, and
   older logs show the same way.

## Alternatives considered

- Keep the exact command inside the opened step: not chosen; it is what
  the user asked to remove.
- Remove the opened view from every step: not chosen; a shell command,
  its output, untrusted text, and the reason of a failure would no longer
  be readable in the chat.
- Put details of the request in the line, such as the address opened or
  the text typed: not chosen; it can hold private text, and browser
  requests are not logged in full
  ([0079](0079-browser-for-bots-on-a-node.md) item 6).

## Consequences

- Steps read as what the bot did, and a chevron means there is something
  to read.
- With automatic approval the chat no longer tells which node a step used
  or the details of a computer action, such as where it clicked. The event
  log still holds what it held before, and with Manual approval the card
  still shows the action before it runs.
- A new computer or browser action needs its own phrase; until then it
  shows the general one.
- The changed chat screens need the first-view review of
  [0032](0032-at-a-glance-ui-and-first-view-review.md).

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether a step should name its node when a bot has several.
