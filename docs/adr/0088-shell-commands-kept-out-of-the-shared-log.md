# 0088 — Shell commands the AI runs on its own, kept out of the shared log

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the owner said (summarized from Korean) that long
  commands in the chat are impossible to read, asked whether secrets could
  be exposed this way, and asked to look at how OpenMausBot shows
  commands. That is a complaint and a question, not an approval:
  everything under Decision is drafted in answer to it and is not
  owner-approved. OpenMausBot is a methodology reference only (short
  action labels); no code is taken from it.
- Supersedes, in part:
  - [0081](0081-tool-steps-in-plain-words.md) item 4, only that a shell
    command's step opens to the command and its output, and item 5, only
    that events and logs are unchanged and that older logs show the same
    way. Both only for the AI's `/run`;
  - [0046](0046-automatic-approval-by-default.md) item 3, only that
    `ai_tool` holds the exact action and that `result` holds the output,
    and only for the AI's `/run`. What runs without asking stands.
- Superseded in part by
  [0285](0285-purpose-and-programs-of-shell-commands.md) (proposed): in items 2
  and 5, the label and the step can also hold a short purpose written by the
  bot and program names from a fixed list. The command stays out of the log.

## Context

Under [0081](0081-tool-steps-in-plain-words.md) a shell step showed the
command and opened to its output. A long command pushed aside the words
that say what happened.

Hiding it in the app alone would not answer the question about secrets.
The engine stored the exact command and up to 16 KiB of its output in the
event log, which every paired device receives and which is never changed
or deleted. The secret guard
([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 12)
refuses text shaped like a known credential. It misses short, encoded, or
unknown formats, and private text that is not a credential at all.

## Decision

1. **Scope.** This covers a `/run` of the AI that runs without an
   approval: every one while the bot's "Commands and files" is Auto, and
   in Manual those not classified as risky. Nothing else changes (item 6).

2. **The log holds a label, not the command.** `ai_tool` is
   `/shell <op>`, where `<op>` is one of `tests`, `build`, `lint`,
   `status`, `diff`, `search`, `list`, or `command`. The engine picks a
   specific one only for a simple, single command it knows, such as
   `git status`; anything else is `command`. The command, its arguments,
   and the node are not in the event. `/shell` is only a label: neither
   the user nor the AI can run anything with it.

3. **The outcome is a fixed text.** `result` is one of:

   | Text | When |
   | --- | --- |
   | `Command succeeded` | the node's answer ends with exit status 0 |
   | `Command failed` | another exit status, a command that was terminated, or an error reported by the node |
   | `Command finished` | no status that the engine recognizes |

   An `error` is still a fault code. No output is stored, not even when
   the command failed.

4. **Execution and the AI's answer are unchanged.** The same command runs
   on the same node after the same checks, and the AI still gets the
   output that passes the secret guard.

5. **The chat shows only what happened.** A step reads "Ran tests",
   "Built the project", "Ran lint checks", "Checked Git status",
   "Reviewed changes", "Searched files", "Listed files", or "Ran a
   command", with matching words while it runs, when it was stopped, and
   when its result is missing or unclear. The result `Command failed`
   reads, for example, "Tests failed" or "Command failed"; an `error`, such
   as a refusal or no node, reads "Couldn't run tests" and opens to a
   general reason. A failed command never reads as done. Steps from before
   this change read as the general command and do not show the command or
   its output; item 7 names the limits.

   Results do not name their step. When a command ran at the same time as
   another step of the same turn, the app does not guess: all of these
   steps read "· outcome unknown", even if they succeeded, and none shows
   its result, a file's text included. Those steps stay that way. Steps
   that start later show their results again once every result has arrived,
   or, after a command from before this change, from the next turn on. The
   log is not affected.

   With a command from before this change, the same applies when an earlier
   step of the turn may have logged the outcome instead: a memory step any
   outcome, a document step or reading a linked room only an error. The
   command and the later steps of that turn then read "· outcome unknown",
   even if they ran one after another. A command simply followed by a file
   action still shows the file's result.

6. **What stays as it is.**
   - A `/run` the user types: the message and its output are stored and
     shown.
   - A `/run` that waits for an approval: the card shows the exact command,
     because the user decides on it, and the command and its output are
     stored.
   - File actions, channels, MCP, computer, and browser actions keep their
     own rules. `/read` and `/write` still store paths and contents.
   - The AI's replies: a bot can quote a command or its output in what it
     writes, and that is stored and shown like any reply.

7. **Old records are not rewritten or deleted.** The event log stays
   append-only. Commands and output stored before this change stay in the
   database and its backups, are still sent to paired devices, and may
   already be kept there. The app only avoids showing them in tool steps,
   and old output can still appear when a step of that turn is not in the
   loaded history: on its own if the command is not loaded, or, when steps
   overlapped, under a loaded step. Output logged only after its turn had
   ended, for example when the reply was stopped as the command finished,
   also shows on its own, because it looks like the result of a typed
   command.

## Alternatives considered

- Shortening or hiding the command only in the app: not chosen; every
  device would still receive it, and the database would still keep it.
- Masking recognized secrets inside the command and output: not chosen;
  no pattern finds every secret, and the long command would remain.
- Storing the command where only one device or the operator can read it:
  not evaluated in depth.
- Removing the old records: not chosen; it was not asked for, cannot be
  undone, and would not reach copies on devices or in backups.

## Consequences

- New records of these commands no longer carry a secret from a command
  or its output to other devices or into the database. This is not a
  promise that no secret gets there: item 6 lists the ways left.
- The command and its output still go to the AI vendor and can stay in
  the CLI's session files in the account's profile directory.
- **The app no longer tells which command ran, or on which node.** The
  user can ask the bot, but its answer is not a record. Finding out why a
  command failed also takes asking the bot or running it by typing it.
- Manual shows the exact command beforehand only for risky ones. An
  ordinary command still runs without asking and leaves only its label.
- A secret that was in an earlier command or output should be treated as
  exposed to every paired device and replaced at its source.
- "Couldn't run …" does not prove that nothing ran: when the secret guard
  refuses the output, or the node's answer is lost, only a fault code is
  logged although the command may have run.
- The label still tells the kind of work, for example that tests ran.
- The changed steps need the first-view review of
  [0032](0032-at-a-glance-ui-and-first-view-review.md).

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether the exact command should be readable somewhere on request, for
  example to check later what a bot did.
- Whether the AI's `/read` and `/write` should be kept out of the log in
  the same way.
- Whether the user should be able to delete old records.
