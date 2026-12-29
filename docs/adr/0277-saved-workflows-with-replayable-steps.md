# 0277 — Saved workflows with replayable steps

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (summarized from Korean): croffle should get
  something of this kind, scripted workflows that can be replayed, and it is
  designed in an ADR first.
- Only that is the owner's. Everything else below is a drafted recommendation
  and not approved: the step format, the names, every limit, the journal, the
  approval rules, storage, schedules, and what the first version leaves out.
- Implementation: none. No code, migration, or guide exists for this.
- Builds on: [0039](0039-agent-history-task-skill-and-node-tools.md) (skills
  and the agent's JSON actions),
  [0044](0044-scheduled-reminders-and-prompts.md) (schedules),
  [0053](0053-approval-settings-per-bot.md) and
  [0241](0241-approval-mode-for-all-nine-categories.md) (approvals), and
  [0117](0117-choose-which-bots-may-use-a-node.md) (node grants). It would add
  a field to `/schedule create` of 0044 and entries to the skill list that 0039
  gives each turn. Approvals and grants stay as they are.

## Context

A bot has two ways to do the same work again. A **skill** is prose
([`skill.rs`](../../engine/src/ai/tools/skill.rs)): the model reads it and
decides every call anew. A **schedule**
([`schedule.rs`](../../engine/src/ai/tools/schedule.rs)) starts a new AI turn
on a stored text. In both the model decides again before every call, which costs
time and money, can take another path each time, and cannot continue at the step
where the last attempt stopped.

What the code does today sets the frame:

- **Every tool call belongs to a running turn.** `tools::execute`
  ([`tools.rs`](../../engine/src/ai/tools.rs)) checks the turn, its lease and
  its device, asks for an approval where one is needed, then dispatches. A
  turn may run 61 minutes, and the CLI may not be silent for 2, a wait for a
  tool not counted ([`chat.rs`](../../engine/src/chat.rs),
  [`ai.rs`](../../engine/src/ai.rs)).
- **A restart repeats nothing.** `chat::recover` fails an open turn as
  `interrupted`. A due schedule is claimed once and lost if the engine stops
  right after.
- **A fault does not say that nothing happened.** After `unavailable` a
  command may have run. Even `invalid` can follow a command that ran, when
  `guard::check` refuses its output.
- **A node command is short.** The node kills a `/run` after 10 seconds, and
  with it everything left in its process group
  ([`shell.rs`](../../node/src/ops/shell.rs)).
- **Steps in one call exist for the browser only.** `/browser` `steps` runs 2
  to 10 actions on one page, stores nothing, and is refused on Manual because
  an approval is for one action
  ([`browser.rs`](../../engine/src/ai/tools/browser.rs)).
- **Loops of calls are limited.** A turn has at most 200 calls, and bursts are
  refused ([`runaway.rs`](../../engine/src/chat/runaway.rs)).

## Decision

A **workflow** is a list of steps that a bot saves once and runs again with
other inputs. The engine runs the steps and writes down each one. The model
starts a run and answers where a step asks for judgment.

### 1. Format: declarative steps in JSON

A workflow is one JSON object with `inputs`, `steps`, and `result`. Steps run
from top to bottom. The only control flow is `when`, which compares one value
with a fixed text and skips the step if they differ. No loops, expressions, or
nested workflows.

This needs no new dependency: `serde_json` parses it, also reads a value out
of a step's JSON answer (JSON Pointer), and the engine already has everything
that runs a step. There is no sandbox to maintain, because there is no code.
A person can read what will happen before approving it, and a run can continue
at step 7 because the whole state is a list of finished steps.

An embedded language needs all of this in addition: limits on time and memory,
a set of functions it may call, and a way to resume. A script's state cannot
be stored between two calls in general, so it would be run again from the
start with recorded answers, which only works if the script is deterministic.

| Option | New crates | Builds C with `cc` | License |
|---|---|---|---|
| Declarative JSON | 0 | no | |
| Rhai 1.28.0 (`std`, `sync` only) | 11 | no | MIT or Apache-2.0 |
| Lua through mlua 0.12.3 (vendored 5.4) | 7 | yes | MIT |
| JavaScript through rquickjs 0.15.0 | 3 | yes | MIT |
| JavaScript through Boa 0.22.0 | 48 | no | Unlicense or MIT |
| Starlark 0.14.3 | 68 | yes | Apache-2.0 |
| WebAssembly through Wasmtime 52.0.1 | 66 | yes | Apache-2.0 with LLVM exception |

The table counts crates that `Cargo.lock` does not have yet, from `cargo tree`
for each one alone on Linux x86-64 on 2026-12-29. Build time and binary size
were not measured. If loops or arithmetic turn out to be needed, Rhai is the
first candidate, and its scripts would call the same steps.

### 2. Inputs, outputs, and limits

- An input has a name and a type: `text` with a maximum length, `choice` with
  fixed values, or `node`. An unknown, missing, or oversized input is `invalid`
  before anything runs.
- `{{input.name}}` and `{{steps.id.text}}` stand for a value, as do
  `{{steps.id.exit}}`, `{{steps.id.choice}}`, and `{{steps.id.json/a/0/b}}`.
  A reference to anything but an input or an earlier step is refused when the
  workflow is saved.
- **Values never become shell syntax.** In a `run` step a value may only hold
  ASCII letters, digits, and `. _ - / @ : +`, and may not start with `-`. Any
  other value fails the step before it is sent. The engine does not quote,
  because the same command may go to `sh` or to `cmd.exe`. Longer text goes
  into a file with `write`, or into an MCP argument, where it replaces a JSON
  string and never JSON text.
- Output that a tool had to cut is marked. A step that refers to it fails
  instead of working with a part.

| Limit | Value | Why |
|---|---|---|
| Definition | 8 KiB | as a skill body, so one approval can show it whole |
| Steps | 20 | |
| Inputs | 16, 4 KiB each, 16 KiB together | |
| One finished action | 16 KiB | `MAX_CHAT_TEXT_BYTES`, the limit of the approval text |
| Kept output of one step | 32 KiB | the largest answer of `/mcp`; `/run` and `/read` have 12 KiB |
| Unfinished runs in a chat | 8 | |
| One call | 10 minutes, checked between steps, without waits for people | then the run pauses, and the bot can resume it |

### 3. What a step may call

| Step | Action | Needs, checked at every step |
|---|---|---|
| `run` | `/run` | the node's `shell` scope, for this bot |
| `read`, `write` | `/read`, `/write` | the node's `files` scope, for this bot |
| `mcp` | `/mcp call` | the server or account assigned to this bot; through a node also its `mcp` scope, and `shell` for a program entered as a command |
| `judge`, `ask` | none | see item 5 |

The engine builds the exact action and sends it through the gate that a call
of the AI takes: parsing, `guard::check`, the bot's policy, and the active
device. For a node, `Hub::execute_for_agent` then reads the grant from the
database again. A workflow stores no grant and adds none. If a scope is
withdrawn or the bot loses the node, the next step is `forbidden`.

A step must name its node, as a fixed ID or an input. Today an action without
one goes to the only node that fits, which can be another one next month. The
server and the tool of an `mcp` step are always fixed text.

Not allowed:

- **`/browser` and `/computer`.** Their refs and pixels hold only for what
  this turn has just seen ([`focus.rs`](../../engine/src/ai/tools/focus.rs)).
  Replaying them needs lasting selectors, which is a design of its own.
- **`/secrets`, `/manage`, `/friends`.** They need a person, or consent for one
  exact use.
- **`/skill`, `/schedule`, `/bots`, `/doc`, and `/workflow`.** A workflow must
  not change what the bot is told, or start more work.
- **`/discord`, `/slack`, `/webhook`** at first. They are the best candidates
  for a later step.

### 4. Journal, resume, and never twice

Two tables: one row per run (workflow, version, inputs, chat, bot, device,
state, current turn) and one per attempt of a step. For each step the engine

1. builds the action and gets the approval, if one is needed;
2. commits `started` in a transaction that checks the turn and locks the run;
3. sends the action once;
4. commits the outcome.

The key (run, step, attempt) is unique, so two calls or two engines cannot
both start a step. The row comes before the action, so a crash leaves a step
that *may* have run, never one that ran without a trace. Any fault after
`started` counts as unknown.

A run never continues by itself. When its turn ends for any reason, a restart
included, `tools::expire`, which every ending already calls, marks a run that
was still running as `interrupted`. A later turn may resume it:

| Last known of the step | On resume |
|---|---|
| not started, or its approval expired | it runs |
| `done` or `skipped` | kept, never sent again |
| `failed` or unknown, and the step is a `read` or says `"repeat":"safe"` | sent again as a new attempt |
| `failed` or unknown, any other step | the user decides on a card: **It's done, go on**, **Run it again**, or **Stop** |

- Everything but `read` counts as having an effect. `"repeat":"safe"` is the
  author's claim. It is part of the approved text, and a claim by an MCP server
  that a tool only reads does not count.
- The engine shows that card itself, and the answer goes from the device to
  the engine, not through the AI. "Go on" is offered only if no later step
  needs the missing output.
- A denied approval ends the run. Nothing is retried automatically.
- Starting the same workflow with the same inputs while such a run is
  unfinished in the chat is `conflict` and names that run.

This is "at most once unless the user says so", not "exactly once". Restoring
an old database backup can also forget a step that ran.

**What is kept.** Inputs, and a step's output only if a later step, a judgment
or `result` refers to it. When the run ends, or after 7 days without progress,
these texts are deleted. The states, times, exit codes, and approval IDs stay.

**What the chat shows.** Each step logs the events it has today, such as
`/shell tests`. The call itself logs `/workflow run` and its `ok` before the
first step, because results do not name their step
([0088](0088-shell-commands-kept-out-of-the-shared-log.md) item 5).

### 5. Pausing for the AI or the user

- **`judge`** returns the call to the bot with a question, the outputs named in
  `show`, and fixed `choices`, or a `text` of at most 4 KiB, or both. The bot
  goes on with `/workflow answer`. The answer is stored and is data for later
  steps. If the turn ends first, the run waits.
- **`ask`** shows the user an [`/ask`](0116-the-ai-asks-the-user-with-ask.md)
  card made by the engine. The answer goes into the journal, not through the
  AI. In a turn that nobody attends, such as a schedule, the run pauses, the
  bot's reply says what is missing, and the card appears when the user has the
  run resumed. A dismissed card or a message instead of an answer
  ([0271](0271-a-message-closes-a-waiting-question.md)) pauses it too.

Neither answer is an approval. No turn, lease, or CLI is held for a run that
waits.

### 6. Approval: the version to enable, the exact action to act

- **Enabling binds the exact version**, as for a skill. The approval text shows
  the whole definition. Any edit ends it. It follows the bot's "Skills"
  approval, so there is no tenth category.
- **Acting is approved per step**, with the policy of that step's category, read
  at that moment, for the exact action with its values filled in.

| | Auto | Manual |
|---|---|---|
| Enable a version | at once, with a stored approval | one card with the whole text |
| Start a run | no card | no card |
| `run`, `read`, `write` ("Commands and files") | runs | risky ones ask, ordinary ones run, as today |
| `mcp` ("MCP tools") | runs | every call asks |

Approving the version does not approve its steps. The text that was approved
holds placeholders, and what fills them, an input or the output of another
program, is known only later. Someone who chose Manual asked to see each exact
action, which is also why `/browser` `steps` is refused there. The price is
that an unattended run on Manual waits at its first card, and is
`interrupted` when its turn ends.

On Auto the version binding is not a review by a person. It makes sure that a
run or schedule does what the named version says, and nothing that was edited
in since.

### 7. Storage, versions, and editing

- A workflow is a document of the bot with `metadata.kind` `workflow` and the
  JSON as its content. It gets versions, conflicts, and history from the
  document store. A table like `croffle.skill_activations` binds the enabled
  version.
- `/workflow` has `create`, `update`, `list`, `read`, `enable`, and `disable`
  with the rules of `/skill`, and `run`, `answer`, `resume`, `status`, and
  `cancel`. Saving checks the whole definition. One changed through `/doc` is
  checked again when it is enabled.
- `run` names ID and version. A stale version is `conflict`. **An edit disables
  the workflow.** The step under way ends, no further one starts, and an
  unfinished run of the old version can only be cancelled.
- Skill Learning and bot imports never create or enable one. A skill can say
  when to use a workflow and name its ID and version.
- Enabled workflows appear with title and summary in the block that lists the
  active skills, within its limits of 32 entries and 8 KiB.
- Queries that leave out tasks and skills must leave out workflows too: the
  knowledge that connected apps can search
  ([`knowledge.rs`](../../engine/src/connect/tools/knowledge.rs)), the memory
  pages of a bot's profile, and automatic learning.

### 8. From a schedule

`/schedule create` gets an optional `workflow` with ID, version, and inputs
for `kind` `prompt`. The "Schedules" approval shows all three. When it is due,
the transaction that claims the occurrence also creates the run. The engine
runs the steps in that automatic turn before it starts the CLI, and the bot
then reports the result or answers a judgment. So an occurrence costs one model
call instead of one per step, and a crash after the claim leaves a run to look
at instead of nothing.

If the workflow was changed or disabled, or the last run of this schedule is
unfinished, the occurrence runs no step and the bot says why. Automatic turns
can run and resume workflows but not create, change, enable, or cancel them,
like schedules today.

### 9. Stopping, and processes that already run

- **Stop** ends the turn as today, within about 250 ms. No further step is sent
  and the run is `interrupted`. The step under way becomes unknown.
- **Stop does not reach the node.** The engine stops waiting, but the node link
  has no message to cancel a task. A command goes on until it ends or its 10
  seconds are over, an MCP call through a node for up to 5 minutes. An MCP
  server that the engine calls may finish its work too. Nothing is undone.
- `/workflow cancel` closes an unfinished run for good. Revoking the run's
  device or deleting the bot does the same.
- A step cannot leave a process behind in its own process group. One that
  detaches itself, or that a service manager starts, survives and is unknown to
  croffle. A workflow that starts one needs its own step to stop it.

### 10. Example

A weekly note from a repository. IDs are placeholders.

```json
{
  "inputs": {
    "node": {"type": "node"},
    "repo": {"type": "text", "max": 200},
    "page": {"type": "text", "max": 100}
  },
  "steps": [
    {
      "id": "log",
      "run": {
        "node": "{{input.node}}",
        "command": "git --git-dir={{input.repo}}/.git log --since=7.days --oneline"
      },
      "repeat": "safe"
    },
    {
      "id": "note",
      "judge": {
        "question": "Write a short note on these commits, or skip if there is nothing to say.",
        "show": ["{{steps.log.text}}"],
        "choices": ["post", "skip"],
        "text": 4000
      }
    },
    {
      "id": "post",
      "when": {"value": "{{steps.note.choice}}", "is": "post"},
      "mcp": {
        "id": "<MCP_SERVER_ID>",
        "name": "create_page",
        "arguments": {"parent": "{{input.page}}", "body": "{{steps.note.text}}"}
      }
    }
  ],
  "result": ["post"]
}
```

```text
/workflow {"op":"run","id":12,"version":3,"inputs":{"node":"4","repo":"projects/site","page":"team-notes"}}
```

If the engine stops while `post` is under way, `log` and `note` are kept, and
`post` is not sent again until the user has looked and decided.

### 11. Smallest useful first version

- `/workflow` with the operations of item 7, and a built-in guide for it.
- Steps `run`, `read`, `write`, `mcp`, and `judge`, with `when`.
- The journal. Resume works at a judgment, between steps, and at a step that
  may be repeated. Any other failed or unknown step closes the run, and the
  answer says which step to check.
- Direct and group chats in the app, started by a message of the user or by a
  scheduled prompt whose text names ID, version, and inputs. Not in channel
  answers, connected apps, or work for other bots.

Later, each on its own: `ask` and the card for an unknown step, `workflow` in
`/schedule`, a list of runs in the app, and channel steps.

### Threat notes

- **Text that a step reads.** File contents, command output, and MCP answers
  are untrusted and can reach later steps as values. They cannot add a step,
  choose another tool or server, or become shell syntax. They can still
  be wrong or malicious *content*, such as a path or a page that gets posted.
- **Judgments.** `show` puts untrusted text before the model, which can be
  talked into a choice. Fixed choices limit that to paths the author wrote.
  An answer with `text` does not have this limit.
- **A planted workflow.** A bot misled by a web page can save and, on Auto,
  enable and run one. It gains no right it did not have, but the plan stays.
  "Skills" on Manual puts a person before every version.
- **Less supervision.** Between judgments no model looks at what happens. A
  step that succeeds with a wrong result is followed by the next one. On Auto
  up to 20 actions run from one call, so each step counts toward the turn's
  limit of 200.
- **Secrets in inputs.** There is no secret input type, and Vault values cannot
  be used. Inputs, definitions, and answers pass `guard::check`, which knows
  secrets by shape only. Short or unusual ones pass.
- **Secrets in journals.** Under 0088 the database does not hold the output of
  an unapproved command. Item 4 stores some of it in clear in PostgreSQL until
  the run ends, and in backups for longer. It never enters the event log. An
  output that `guard::check` refuses is not stored, and its step is unknown.
- **What the AI provider gets.** Only `show`, `result`, and states. That is less
  than today, where every output goes there.

## Alternatives considered

- **An embedded script language.** Not chosen, see item 1: more power than the
  known cases need, a sandbox to maintain, and harder to resume and to review.
- **A script on the node.** Possible today: the bot writes a file and runs it.
  It needs nothing new, but ends after 10 seconds, reaches only what that
  node's shell reaches, knows no approvals per action, and cannot pause.
- **Recording a chat's calls and replaying them.** Not chosen: recorded calls
  hold values of that day, and the log deliberately leaves out commands and
  arguments. The bot can write the workflow from what it just did.
- **Longer skills with a checklist.** Not chosen: the model still decides each
  step, and nothing outside its text knows which ones ran.
- **Running outside a turn, in a worker of its own.** Not chosen for now: every
  check, approval, event, and Stop is bound to a turn. A second kind of
  authority would have to repeat all of it.
- **An external workflow service.** Not evaluated in depth. It would be one more
  service to run beside the engine and PostgreSQL.
- **One approval for the version that also covers all its steps.** Not chosen:
  see item 6.
- **One card per run, with every action that is already fixed by the inputs.**
  Not chosen for the first version. It would make Manual more practical, and
  steps that use an earlier output would still ask. Left to the owner.
- **Repeating a failed step automatically.** Not chosen: the engine cannot tell
  a step that failed from one whose answer was lost.
- **Workflows as skills with a JSON body.** Not chosen: a skill is text that the
  model follows, and every place that treats it so would need an exception.

## Consequences

- Repeated work gets cheaper and more even, and after a failure it is known
  which steps ran.
- **Long commands do not fit.** A build or test suite over 10 seconds cannot be
  a `run` step. Many real workflows need that first, as a job on the node that
  can be started, polled, and stopped. That is a change of the node and its own
  ADR.
- Web pages and desktop programs are out of reach at first.
- A third kind of stored procedure needs explaining: a skill says how, a
  schedule says when, a workflow does exactly this.
- Implementing it needs a point between approval and dispatch in `tools.rs`
  where `started` is committed. Committing earlier would turn an expired
  approval into an unknown step.
- Cost for the engine: a migration with three tables, a new module, a guide, and
  tests that stop the engine between `started` and the outcome.
- Not verified: anything about how well models write such definitions or answer
  judgments.

## Open questions

For the owner:

- Is a workflow without loops, browser, and long commands useful enough, or do
  long node jobs come first?
- On Manual: a card for each step as drafted, or one card per run for the
  actions that are already fixed?
- Should enabling follow "Skills", or get a category of its own? On Auto, should
  the first enabling of a workflow ask anyway?
- May command output be kept in the database while a run is unfinished, and are
  7 days right?
- When it is unknown whether a step ran, may only the user decide, or also the
  bot after checking, on Auto?
- Should a scheduled run without a judgment or failure end without any model
  call and post only its result?
- Is "workflow" the right word in the app and in Korean?

Technical:

- Whether the node link should get a message that cancels a task.
- Whether 20 steps and 8 KiB fit real cases.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
