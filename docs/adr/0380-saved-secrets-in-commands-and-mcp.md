# 0380 — Saved secrets in commands and MCP calls

- Status: proposed
- Live-MCP-Login approval requirement in items 4–5 superseded in part by
  [0387](0387-live-mcp-logins-follow-permission.md) (accepted):
  owner override, 2026-12-31. A live Login alone no longer requires approval;
  MCP tools on Manual still asks. The original text below is retained as
  history; the other drafted decisions remain proposed.
- Date: 2026-12-31
- Deciders: project owner (details pending review)
- Owner direction: let node commands/jobs and MCP tool arguments refer to saved
  secrets, including encodings, concatenation and authorization formats,
  without giving the values to the model. Syntax, grants and limits are drafted.
- Extends [0237](0237-vault-and-secure-forms.md),
  [0240](0240-vault-provider-browsing-and-device-approval.md),
  [0062](0062-mcp-servers-assigned-to-bots.md) and
  [0303](0303-background-commands.md). Browser forms and
  [0266](0266-typing-vault-values-on-a-nodes-desktop.md) stay separate.

## Context

A model cannot safely paste a credential into a command or tool argument: it
would have to learn it first, and its request could enter transcripts, cards,
logs and the database. Shape-based credential detection also misses short,
unusual or encoded secrets. Existing saved values and on-demand provider
readers offer a resolution path without importing another secret store.

## Decision

1. **Templates, never literal credentials.** Resolve marked string values only
   at execution. Use `<vault:ITEM:FIELD>`, where ITEM is the saved item's
   32-lowercase-hex public revision, never a provider's raw reference. Literal
   text may surround or concatenate placeholders. A changed revision is stale,
   not a reason to silently select another item.
2. **Small transforms.** A single field supports `|base64`, `|url` or `|bearer`
   (`Bearer VALUE`). A two-field expression, such as
   `<vault:ITEM:username:password|basic>`, supports `|basic`
   (`Basic base64(username:password)`), `|join` (`username:password`) or
   `|base64` of that joined value. No arbitrary program, recursive template
   expansion, shell interpolation or model-side transform is introduced.
3. **Two different destinations.** Nodes accept only explicitly granted,
   originless saved items. A separate `commands` consent is off by default;
   desktop typing consent never grants command use. A site-bound saved item
   cannot be repurposed for a node. MCP accepts secrets only for the verified
   exact canonical HTTPS server origin, not a connected app account, stdio
   program, node relay or plain HTTP endpoint. MCP placeholders are accepted
   only in nested argument string values, never object keys, IDs or tool
   names. MCP assignment and network/TLS checks still apply; a server name is
   not destination proof.
4. **Live Login references are narrower.** For an eligible HTTPS MCP server,
   `<login:PROVIDER:password>` and the same transforms use a fresh, unambiguous
   exact-site Login from that authorized 1Password or Dashlane connection.
   PROVIDER is the public 32-lowercase-hex provider revision returned by
   `/secrets catalog`, not a raw provider item reference. Supported fields are
   `username`, `password` and `code`. Discovery happens fresh after approval,
   not in preflight. There is no live Login lookup for nodes, fallback to
   another connection, cross-site trust shortcut or
   implicit choice among several matches.
5. **Authorize the template and exact target.** Perform metadata, epoch,
   revision, expiry and grant checks without reading values. Ask once on a
   paired device if Commands/MCP tools is Manual **or** any effective item
   requires asking; live logins always ask. Show templates only. Resolve values
   after approval, then under the final dispatch transaction recheck the
   current Vault state, devices,
   bot, turn and destination immediately before dispatch. A changed item,
   provider, server address/caller/sign-in, expired grant, lock or revocation
   fails closed. Approval covers only the displayed template and that exact
   execution target, not later calls or arbitrary destinations. Literal inputs
   retain the existing credential guard; placeholders do not exempt unrelated
   text from it.
6. **Direct node programs.** A secret command is a JSON argv array, for example
   `/run@2 ["client","<vault:00000000000000000000000000000000:key>"]`.
   `/job start` carries that JSON array as its command string. The executable
   must be nonempty and literal, without a placeholder. The node uses
   `shell_private {argv,masks}` or
   `shell_start_private {id,argv,masks,seconds}`, with argv instead of a shell
   command; an older node fails closed, never falling back to ordinary shell.
   Unmarked commands retain existing shell behavior. Private argv is limited
   to 8 KiB including separators, the RPC JSON to 32 KiB. Windows runs native
   `.exe` programs only, without script fallback. This avoids implicit shell
   parsing, not explicitly selecting an interpreter: its code can still use or
   disclose values. Node scopes, bot grants and process limits still apply.
7. **Keep secret material out of persistence.** Store or display templates,
   not resolved arguments, in approvals, command rows and tool history.
   Provider output, resolution failures and process errors must not log a
   value. Malformed or unsupported expressions, unavailable private RPCs and
   failures to establish authorization refuse dispatch rather than substituting
   literal placeholder text or retrying by a weaker path.
8. **Mask before capture or projection.** Deduplicate exact masks for raw
   fields, joined intermediate pairs and final transformed values. Send all
   masks to the node, including raw fields even if argv uses only an encoding.
   The node replaces matches with `[redacted]` before foreground capture or
   the background output tail; chunk-split matches are withheld until they can
   be decided. Polling and persistence see only scrubbed output. For MCP,
   scrub before projection and held-result storage, including echoes in keys,
   numeric values and escaped JSON text; preserve safe sibling data. Apply the
   ordinary credential guard afterwards. Errors use fixed fault codes, never
   diagnostics containing values. Resolved inputs and masks never enter
   approvals, events, logs or PostgreSQL.

## Alternatives considered

- Give the model the credential and ask it to hide it: disclosure has already
  happened, and model guidance is not access control.
- Reuse desktop grants or website permissions for nodes: grants have different
  recipients and threat models.
- Let the model send a raw provider reference: bypasses stable saved-item and
  connection grant/revision boundaries.
- Accept secret-bearing shell strings: introduces quoting and interpolation
  ambiguity; direct argv makes the reviewed program arguments explicit.
- Treat an allowlisted HTTP or stdio MCP endpoint as an HTTPS origin: network
  reachability is not an authenticated site identity.

## Consequences

### Threat model and limits

- **Trusted components see plaintext.** The engine, Vault readers and their
  hosts, and the destination receive values. A node and its link are trusted
  too. TLS and encrypted saved files do not make this end-to-end encryption
  against these components or the operator. **The node sees raw masks even
  when the process receives only a transformed value.** Plaintext node links
  expose both; protect the link as well as the computers.
- **The whole destination is trusted.** An exact origin authenticates where
  croffle sends a request, not what that server or tool does afterwards. The
  approved program has the node user's privileges. Either can write files,
  upload data, make purchases, change accounts or send the secret onward.
  An argument naming another URL is not independently constrained to the
  saved item's origin. Use limited credentials and trusted programs/servers.
- **No process-list secrecy.** Direct argv avoids shell expansion, not process
  inspection. Secrets can be visible in process listings, debuggers, crash
  dumps, OS audit trails, child processes and application logs. A node's user
  or administrator and other sufficiently privileged local software may read
  them. Programs can copy or persist them independently of croffle.
- **Prompt injection still matters.** A model steered by text can request a
  harmful permitted action, or supply attacker-controlled ordinary arguments.
  A harmless purpose/name is not evidence. Review the exact program, target
  and template on an approval, not just its label. Automatic grants deliberately
  remove that human check; category policy alone never creates a missing
  secret grant.
- **Echo handling is not a sandbox.** Exact masks cover known raw, joined and
  transformed echoes, not arbitrary substrings, partial or disjoint pieces,
  re-encodings or other transformations chosen by
  the recipient, later network requests or a follow-up file/browser/MCP read
  of data already written elsewhere. Croffle cannot promise that a hostile
  destination will never reveal a value to the model. Suppressing one call's
  echo cannot revoke plaintext already sent or undo side effects.
- **A failure is not proof of no effect.** A timeout, disconnect, Stop or
  revocation after dispatch cannot recall the arguments or guarantee the
  process/tool did nothing. Do not automatically resend a secret action to
  recover a lost answer. Existing background-job lifetimes and stop limits
  still apply. Short common secrets can also redact unrelated output.
- **Metadata remains visible.** Names, field labels, public revisions,
  templates, target programs and permission choices can disclose which
  services are used. Keep sensitive descriptions out of names and purposes.
  Existing saved-value encryption and provider-reader trust limits remain.

There is no new visual design in this change. Command consent is initially a
[paired Vault API capability](../../README.md#secrets-in-commands-and-mcp);
a control in the app needs design confirmation.
Real provider, node, MCP and model behavior is not verified by this record.

## Open questions

Whether the owner accepts the drafted syntax, grant and destination limits;
the command-grant UI awaits design confirmation. See
[CONTEXT.md](../../CONTEXT.md#current-status).
