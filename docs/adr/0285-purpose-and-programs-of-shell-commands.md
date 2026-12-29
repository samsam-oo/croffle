# 0285 — Purpose and programs of shell commands

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 (summarized from Korean): every command shows
  as "Ran a command", which is very uncomfortable to read; they cannot tell
  what it is or what it does. That is a complaint. How it is answered below
  (the purpose line, the fixed program names, the limits, and the wording)
  is drafted, not approved.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Supersedes, in part (their texts are not changed beyond a note):
  - [0088](0088-shell-commands-kept-out-of-the-shared-log.md) item 2, only
    that the label holds nothing but a fixed word, and item 5, only that a
    step says no more than that word and that a compound or unlisted command
    is never named;
  - [0100](0100-safe-details-and-elapsed-time-of-tool-steps.md) item 6, only
    that shell steps have nothing but the fixed words of 0088.
- Unchanged: the engine puts neither the raw command, its arguments and
  paths, the node, nor the output into these events, as in 0088.

## Context

A `/run` of the AI that needs no approval is logged as `/shell <op>`
([0088](0088-shell-commands-kept-out-of-the-shared-log.md)). Only a single,
simple command that the engine knows gets a specific word. Bots mostly send
compound commands or ones that are not listed, and all of these are
`/shell command`. A chat with ten such steps says "Ran a command" ten times.

The app cannot repair this, because nothing else was recorded. The reason for
0088 also still holds: every paired device gets the event log, nothing is
ever removed from it, and no filter finds every secret. The label therefore
has to say more without copying anything from the command.

## Decision

1. **The bot may say what a command is for.** An optional first line that is
   a shell comment, with the command below it:

   ```text
   /run@3 # Install the web dependencies
   cd web && pnpm install
   ```

   This counts only for the AI's own `/run` and `/run@<id>`, and only if the
   command text starts with `# `, has a line break, and something that is not
   blank follows that line. Otherwise nothing is removed; `#!/bin/sh` is not
   a purpose. The bot is told to write one short sentence in the user's
   language, without secrets. A `/run` the user types is unchanged.

2. **The engine takes the line out first.** The secret guard checks the whole
   original action. Then the line is removed, before classification,
   approval, and dispatch, also when item 4 leaves the purpose out of the
   label. The risk classifier, the approval card, and the node see exactly the
   command below it. The purpose decides nothing and is not on the card.

3. **The label carries up to three fields.** For a command that needs no
   approval, `ai_tool` is `/shell <op>`, or `/shell <op>`, one space, and a
   compact JSON object in the style of
   [0100](0100-safe-details-and-elapsed-time-of-tool-steps.md):

   ```text
   /shell command {"purpose":"Install the web dependencies","programs":["pnpm install"]}
   ```

   `<op>` keeps its eight values and their meaning. The fields are `purpose`,
   `programs`, and `more`, in this order. Each is optional, and a label with
   none has no JSON. Old labels stay valid. Results are the fixed texts of
   0088 item 3. There is no new event kind.

4. **`purpose` is the bot's sentence, checked by form.** One line, trimmed,
   1 to 240 bytes of UTF-8. It is left out whole if it holds one of these:
   - a control, format, or hidden character;
   - `://`;
   - something like an email address (`\S@\S`);
   - 64 hex digits in a row;
   - an opaque run of 24 or more characters that mixes upper case, lower
     case, and digits.

   After these checks, a longer one is cut between characters to at most 240
   bytes, including the `…` at its end. File names such as `package.json` are
   allowed.

5. **`programs` come from a fixed table in the engine.** 1 to 4 different
   names, in the order in which they first appear, such as `git commit`,
   `pnpm install`, `docker compose up`, `rm`, `curl`, or `python3`. The engine
   looks up what it recognizes in the command and writes the name from its
   table; it never copies text from the command. A name has at most 40 bytes
   and matches `^[a-z0-9][a-z0-9+._-]*(?: [a-z][a-z0-9_-]*){0,2}$`.

   `more` is only ever `true`, and only next to `programs`: a part of the
   command is not named there, because its program is unknown or there are
   more than four.

6. **The chat shows it.** A row reads the phrase used until now, then the
   purpose or, without one, the programs joined by ", ", with ", …" at the
   end if `more` is set. Opened, it lists Purpose, Programs, Status, and Time,
   each where known. The app never shows the JSON itself.

## Alternatives considered

- **The full command in the log.** Not chosen: on 2026-12-22 the owner asked
  whether secrets could be exposed this way. The log is append-only and goes
  to every paired device, and no pattern finds every secret.
- **The command with known secrets masked.** Not chosen for the same reason:
  what the mask misses stays for good. Long commands would also be hard to
  read again.
- **Only more fixed words from the engine.** Not chosen: they can say what
  kind of command ran, but not what for.
- **An extra parameter of the tool.** Not chosen: it changes the tool's schema
  for both CLIs, while a comment line works in the text form they already use.

## Consequences

- Steps can be told apart, and most say what they were for if the bot writes
  the line. Without it, the programs remain, and a command with neither still
  reads "Ran a command".
- **The purpose is the bot's claim, not proof of what ran.** It can be wrong
  or missing, and text the bot read can steer it to describe something else.
  The engine does not compare it with the command.
- **The purpose can itself hold private text** that the checks do not
  recognize, such as a name or a path the bot repeats from the command, like
  any reply of the bot. It then stays in the log and on every paired device.
- Arguments cannot leak through `programs`, since every name comes from the
  table. But the names tell what kind of work ran, and the list can be
  incomplete, which `more` marks. A name does not prove that the program
  started or succeeded.
- A command that waits for an approval gets no purpose or programs. Its card
  and its log entry hold the exact command, as before.
- Earlier commands stay "Ran a command", since nothing else was recorded.
- The exact command still cannot be read later.
- Engine and app can be updated in any order. An older app shows the general
  phrase without details for a label with JSON, and a newer one still reads
  labels without it. Nodes are not affected.
- Not tried with a real AI model: how often bots write the line, and how well,
  is unknown.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether the exact command should be readable somewhere on request (still
  open from 0088).
