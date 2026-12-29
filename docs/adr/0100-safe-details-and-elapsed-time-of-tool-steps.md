# 0100 — Tool steps name their target and how long they took

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the owner asked (summarized from Korean) why so much
  about the tool calls had disappeared from the chat. The assistant
  proposed compact rows that name the actual operation and its target, a
  click for more, including the time taken, and only such a summary in the
  shared log, without original inputs and outputs. The owner told it to go
  ahead. That direction is owner-directed. Everything else below (the
  fields and their limits, the form of the label, the fixed results, how
  the time is taken, and the wording) is drafted for this change and not
  approved by the owner.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0062](0062-mcp-servers-assigned-to-bots.md) item 8, only that events
    hold nothing but `/mcp tools` or `/mcp call` and `ok` or a fault code;
  - [0067](0067-natural-replies-and-quiet-memory-steps.md) item 5, only
    that a `/memory` label does not tell whose or which memory it was, and
    that a success writes no result;
  - [0079](0079-browser-for-bots-on-a-node.md) item 6, only that `ai_tool`
    holds nothing but the action's type and the node;
  - [0081](0081-tool-steps-in-plain-words.md) items 1 to 3, only that
    nothing from the request is put in a step and that a step with just an
    acknowledgment cannot be opened;
  - [0096](0096-tool-calls-always-counted-and-listed.md) item 4, only that
    a memory step does not say which memory it was.
- Superseded in part by:
  [0108](0108-tool-call-lists-closed-until-opened.md) (proposed), only in
  item 6 that the list of a run is open from the start: it starts closed.
- Superseded in part by
  [0285](0285-purpose-and-programs-of-shell-commands.md) (proposed), only in
  item 6 on shell commands: their label can also hold a purpose and program
  names.
- Amended in part by:
  [0111](0111-find-service-tools-by-query-before-the-browser.md)
  (proposed), only in item 1: `/mcp tools` with a `query` names the service
  and no page, and never the query.
- Extended by [0315](0315-bounded-mcp-results-with-queries.md) (proposed),
  only in item 1: the new label `/mcp query` names the service alone.
- Builds on: [0052](0052-date-dividers-and-event-times.md) (event times)
  and [0088](0088-shell-commands-kept-out-of-the-shared-log.md) (shell
  labels, unchanged).

## Context

Since [0081](0081-tool-steps-in-plain-words.md) and
[0096](0096-tool-calls-always-counted-and-listed.md) the chat lists every
call, but many rows read the same: "Called MCP tool" names neither the
service nor the tool, and "Read memory" does not say which memory. Much of
this is not hidden by the app. It was never in the event log.

The log is no place for everything, though. Every paired device receives
it, it is never changed or deleted, and no filter finds every secret
([0088](0088-shell-commands-kept-out-of-the-shared-log.md)). Arguments,
answers, and full addresses can hold private text that looks like nothing
in particular.

## Decision

1. **A label may carry a few named details.** For the calls below,
   `ai_tool` is the label used until now, one space, and a compact JSON
   object with only these fields:

   | Label | Details | Example |
   | --- | --- | --- |
   | `/mcp tools` | `service`, `page`, `continued` | `/mcp tools {"service":"Gmail","page":2}` |
   | `/mcp call` | `service`, `tool` | `/mcp call {"service":"Gmail","tool":"GMAIL_FETCH_EMAILS"}` |
   | `/memory read`, `edit`, `link` | `scope` | `/memory read {"scope":"user"}` |
   | `/doc context` | `scope`, always `context` | `/doc context {"scope":"context"}` |
   | `/browser open`, `new_tab`, also with `@<node>` | `host` | `/browser@3 open {"host":"example.com"}` |

   Every field is optional. One that is unknown or fails its check is left
   out, and a label without any stays as it was. There is no new event
   kind and no change to the wire schema. Every other label is unchanged.

2. **What each field may hold.**
   - `service`: the name a server was registered with (at most 64 bytes),
     or only the app's name for a connected account, such as "Gmail".
     Never the account's own label, address, or identity, its profile, a
     URL, or an ID. A name that looks like an email address or a URL, or
     holds hidden characters, is left out.
   - `tool`: the MCP tool name the bot asked for, 1 to 128 of
     `A`–`Z`, `a`–`z`, `0`–`9`, `_`, `.`, and `-`.
   - `page`: the page of the tool list as the bot reads it, from 1; the
     engine may cut one page of a server into several. `continued` is `true`
     instead when the call goes on from a cursor that does not tell its
     page.
   - `scope`: `soul`, `user`, `memory`, or `thread` (the notes of one
     chat). It comes from the turn's bot, as the label itself does. On
     `/doc context` it is the fixed word `context`, which tells nothing
     about the documents; it marks a call whose success is logged (item 3),
     since older ones, without it, logged none.
   - `host`: the host name of the address to open, only if it is a public
     DNS name of exactly two parts, such as `example.com`, or those after
     `www.`. Every longer name, such as `docs.example.com` or
     `example.co.uk`, is left out whole and not shortened, since the parts
     in front often name a person, a customer, or a machine. IP addresses,
     local and reserved names, and names that look like a credential, an
     ID, or an opaque handle are left out as well, and so are scheme, port,
     path, query, and fragment.

   Names pass the secret guard as well. Arguments, inputs, answers, page
   contents, titles, and what was read or saved are never added.

3. **Two fixed outcomes.** An MCP tool that reports a failure of its own
   (`isError`) is logged as `result` `MCP tool failed` instead of `ok`,
   without its message; the bot still gets the full answer. `/doc context`
   and the `/doc` calls logged as `/memory` now write `result` `ok` when
   they succeed, as `/thread` already did, so that their end has a time.
   Other `/doc` calls are unchanged.

4. **Elapsed time is a difference of two event times.** The app subtracts
   the time of the call's `ai_tool` from that of its `result` or `error`
   ([0052](0052-date-dividers-and-event-times.md) item 3). Nothing is
   stored for it. It is the time between two log entries, so it includes
   croffle's own work and waiting, for example until the user has chosen an
   account or returned control of the browser. It is not a measurement of
   the service. No time is shown when either event is undated or not
   loaded, when the difference is negative, or when it is not certain which
   outcome belongs to which call, for example because calls overlapped.

5. **The row and its details.** A row stays one compact line and names the
   service and tool, the page, the kind of memory, or the site where the
   log has it. A row with such details or a time can be opened, by click
   or keyboard, and then lists them with the status, as named values. The
   app reads only the fields of item 1 for these labels. It never shows a
   label's JSON; a malformed one falls back to the general phrase.

6. **What stays.**
   - Approvals: when one is asked for, its card and its text. A call that
     waited for one has no `ai_tool`, so it gets no such details or time.
   - Shell commands: only the fixed words of 0088. The app may say what
     such a word stands for, such as Git status, never the command.
   - Files, channel output, and the reasons of failures can be read in a
     step as before (0081 item 4).
   - The count above every run, its list open from the start, the pictures
     of steps, and what the bot receives.

7. **Nothing is filled in afterwards.** Records from before this change
   keep their general text, since what they concerned was not recorded.
   Where they have both times, the app can still show the time taken.

## Alternatives considered

- Storing arguments and answers with known secrets masked: not chosen; no
  pattern finds every secret or private text, and every device would keep
  a copy.
- The full address of a page: not chosen; paths and queries often hold
  tokens, names, or searches.
- Subdomains, or only the last two parts of a longer name: not chosen; the
  first can name a person or a customer, and the second could name a
  hosting service or a public suffix instead of the site.
- The account's label, such as "Gmail · Work": not chosen; it is free text
  and may be an email address.
- New event kinds or fields, or a duration measured by the engine: not
  chosen; the label and the two stored times are enough.
- Guessing the target of older calls from the reply around them: not
  chosen; a guess would read like a record.

## Consequences

- A list of calls can be told apart at a glance, and a slow one is seen.
- **The shared log tells more than before.** Every paired device, the
  database, and its backups now keep which services and tools a bot used,
  which sites it was told to open, and which kind of memory it touched.
  That can be private by itself, and it cannot be removed later.
- The checks go by form. A server name the user chose can itself be
  telling, and so can a site's own name. Many harmless sites, all those
  with a subdomain other than `www`, are missing from their steps.
- `tool` and `host` are what the bot asked for. They do not prove that the
  tool exists, that the call reached the service, or that the browser
  stayed on that site.
- A step still does not tell which mail, file, or text was involved. The
  user can ask the bot, but its answer is not a record.
- Anything that reads `ai_tool` texts has to accept the longer form.
- The changed steps need the first-view review of
  [0032](0032-at-a-glance-ui-and-first-view-review.md).

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether the user should be able to keep site or service names out of the
  log.
- Whether calls that waited for an approval should show a time as well.
