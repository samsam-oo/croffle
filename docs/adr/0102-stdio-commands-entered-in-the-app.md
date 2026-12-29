# 0102 — Stdio MCP servers entered as a command in the app

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Superseded in part by [0233](0233-node-home-and-bot-import.md)
  (proposed): the starting directory in item 6 is the node user's home.
- Owner request, 2026-12-22 (summarized from Korean): why does a stdio
  server need environment variables? It should be possible to enter it
  directly on the web.
- Owner instruction, 2026-12-22 (summarized): under "Stdio" the app offers
  only the command and its arguments, with no choice to use a name set up on
  the node.
- Drafted for this change and not approved by the owner: everything else
  below, namely that a command also needs the scope `shell`, the forms and
  limits of a command, the approval for listing tools, offering `mcp` by
  default, what stays of the names set up on a node, and labels.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0099](0099-mcp-servers-called-from-a-node.md) items 2, 3, 4, 6, and 7,
    and its rejected alternative "Type the command in the app": a
    registration may hold a command, which needs `shell` as well as `mcp`,
    and a node offers `mcp` unless its operator says otherwise;
  - [0062](0062-mcp-servers-assigned-to-bots.md) items 1, 2, 5, and 9: a
    registration has a `url` or a command, and listing the tools of a
    command follows the bot's approval;
  - [0053](0053-approval-settings-per-bot.md) item 1: the `commands`
    category also covers that listing;
  - [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) item 4,
    [0022](0022-node-onboarding.md) item 4, and
    [0051](0051-built-in-screen-on-macos-nodes.md) item 4: the default of
    `CROFFLE_NODE_SCOPES` gains `mcp`.
- Superseded in part by: [0104](0104-the-ai-manages-croffle-itself.md)
  (proposed), only in item 8: with `/manage` the agent can propose a command
  and read the registered ones, with a person's approval each time. `/mcp`
  still tells it only ID and name.
- Unchanged: servers the engine calls, HTTP servers on a node, how the node
  and `/api/mcp` treat the names an operator sets up in
  `CROFFLE_NODE_MCP_STDIO` (`stdio://<alias>`), entries already registered
  with such a name, and that no scope is granted by itself. Only the app's
  form no longer offers these names.
- Amended in part by:
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  (proposed): listing and calling follow the approval category `mcp` instead
  of `commands`. The text below is unchanged.
- Amended in part by:
  [0143](0143-nodes-with-everything-on-by-default.md) (accepted): the
  approval of a node preselects MCP and Shell together, so a node approved
  as offered can run commands entered in the app. The text below is unchanged.
- Superseded in part by: [0273](0273-edit-mcp-servers.md) (proposed), only in
  item 1: the command of a registered server can be edited, with the checks
  for adding one. The text below is unchanged.

## Context

Under 0099 a stdio server has to be written as JSON into an environment
variable of the node, `mcp` has to be added to the node's own scopes, and
the node has to be restarted, all before the app can offer the server. For
someone with a Mac and one `npx` command that is most of the work.

0099 kept commands out of the app because any paired device could then run
any program on the node, without the `shell` scope. A device can already do
that through chat on a node that has `shell`. The objection is about nodes
without it, not about the app.

## Decision

1. **A command in the registration (owner-directed).** In "Add MCP server",
   choosing a node and "Stdio" asks for a command and its arguments, and
   offers nothing else. No variable has to be set and the node is not
   restarted. The command, like name and URL, never changes: remove the
   server and add it again.

2. **It needs `shell` as well as `mcp`.** Both scopes must be granted when
   the server is added, and granted and offered whenever it is used. The
   engine and the node each check this. Losing either scope makes the next
   use fail; the entry stays listed. HTTP servers and `stdio://<alias>`
   need only `mcp`, as before.

3. **The names set up on a node stay, but not in the form.** The app has no
   "Set up on node" choice and does not offer the names (owner-directed). The
   node and the API still support them: `CROFFLE_NODE_MCP_STDIO` is read as
   before, `POST /api/mcp` still accepts `stdio://<alias>` as `url` with
   `node_id`, and `GET /api/mcp/nodes/{id}` still answers the names. Entries
   already registered with a name stay listed in the app, keep working, and
   can be assigned and removed there. The variable is optional. It is for
   operators who do not grant `shell` and still want to allow chosen
   programs, or whose program must not be shown in the app.

4. **`mcp` is offered by default.** An unset `CROFFLE_NODE_SCOPES` means
   `shell,files,mcp`, on macOS `shell,files,mcp,screen`. A value set by the
   operator is used exactly as written, so one without `mcp` still turns it
   off. In the app MCP stays unselected when a node is approved, and no
   existing grant gains it. A node still offers `mcp` only to an engine that
   announces it. The first-boot script of the VM image sets `shell,files`
   itself and so does not offer `mcp`.

5. **What a command may be.** `command` is an absolute POSIX path, an
   absolute Windows path with a drive, or a bare name matching
   `[a-zA-Z0-9_][a-zA-Z0-9_.+-]*`, such as `npx`. Relative paths,
   surrounding whitespace, and shell syntax are not accepted. `args` holds
   up to 64 strings, which reach the program exactly as they are. Together
   they are at most 2048 bytes as compact JSON, without control or
   bidirectional characters. Text that looks like a credential, and a value
   given to an option or variable with a secret name such as `--token`, is
   refused. There is no field for environment variables or a working
   directory.

6. **How the node starts it.** As in 0099: directly and without a shell, once
   per operation, in `CROFFLE_NODE_ROOT`, with a cleared environment but for
   a fixed `PATH`. A bare name is looked up in that `PATH` only, never the
   node's own: `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`, `/bin`,
   `/usr/sbin`, and `/sbin` on macOS and Linux; the system directories and
   `C:\Program Files\nodejs` on Windows. On Windows only `.exe` programs
   start, because batch files such as `npx.cmd` would need the shell. The
   engine never starts a program.

7. **When it runs, and approval.** Adding, assigning, or showing a server
   runs nothing. `/mcp tools` and `/mcp call` each start the program anew.
   Both therefore follow the bot's "Commands and files" approval: in Manual
   each asks and shows the node, the exact command, and the exact arguments;
   in Auto, the default, neither asks. `/mcp tools` of every other server
   still never asks.

8. **Who sees the command.** Every paired device, in Settings and in manual
   approvals. It is stored in clear in PostgreSQL. Agents get only ID and
   name of a server and cannot enter or change a command, and the events of
   ordinary calls do not contain it.

9. **Route and node link.** In `GET` and `POST /api/mcp` and in
   `croffle/mcp.open` an entry has either `url` or
   `"stdio":{"command":"npx","args":["-y","…"]}`, never both and never
   `null`. `args` may be left out of a request and is always in an answer.
   `node_id` is required with `stdio`. A node without both grants is
   `forbidden`. There is no migration.

## Alternatives considered

- **Keep environment variables only.** Not chosen: the owner asked for the
  app.
- **Allow commands with `mcp` alone.** Not chosen: the scope would then
  silently mean the same as `shell`.
- **Offer "Set up on node" beside the command in the form.** Not chosen: the
  owner wants only direct entry under "Stdio".
- **Remove the names set up on a node from the node and the API too.** Not
  chosen: they are the only way to allow one program without `shell`, and
  entries that use them would stop working.
- **One command line, split by the app.** Not chosen: quoting rules differ,
  and one argument per line shows exactly what will run.
- **Fields for environment variables.** Not chosen for now: they are mostly
  used for secrets, which would then be in PostgreSQL and on every device.
- **Run the login shell to find programs.** Not chosen: its start files can
  do anything, and what runs would depend on them.

## Consequences

- On a Mac a stdio server takes two permissions and one form.
- On a node without `shell` the app's form cannot add a stdio server. A name
  set up on the node has to be registered through the API, or with `/manage`
  (0104).
- **An assigned bot can start the program without anyone looking**, with
  Auto approvals also in scheduled turns. It has the rights of the node's
  user and is not confined to `CROFFLE_NODE_ROOT`.
- `npx` and `uvx` download and run code from the internet, by default
  whatever version is current. The first start can outlast the 25 seconds
  allowed for the handshake.
- Programs installed elsewhere, for example by nvm, need their full path.
  A script that looks for `node` in `PATH` does not find it there either.
- Servers that need a token in a variable cannot be entered this way.
- Updated nodes without `CROFFLE_NODE_SCOPES` begin to offer `mcp`. Nothing
  can use it until someone grants it.
- An unusable `CROFFLE_NODE_MCP_STDIO` now also stops a node that does not
  set its scopes; before, it was ignored there.
- An engine from before this change cannot read a registry that contains a
  command. Remove those entries before going back to one.
- Not run against a real MCP server.

## Open questions

- Whether this ADR is accepted.
- Whether listing the tools of a command should ask in Manual each time, or
  only once per server.
- Whether a node should hold secrets for servers (also open in 0099).
- Whether the VM image should offer `mcp`.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
