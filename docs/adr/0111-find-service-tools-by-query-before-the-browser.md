# 0111 — Bots know their services and find a tool by query

- Status: proposed
- Account choice superseded by [0235](0235-use-assigned-app-accounts-by-id.md)
  (proposed); search still targets one assigned account.
- Item 1 amended in part by
  [0312](0312-skill-and-service-lists-only-when-they-change.md) (proposed): a
  resumed session gets the names only after a change or a compaction, and the
  latest block counts.
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the user reported (summarized from Korean) that a
  bot asked for GitHub pull requests tried `/browser` first and then read
  many pages of tools. A fix with service names in every normal turn,
  services before the browser, and a tool query was then approved. The
  details below (names, limits, matching, cache, faults, and wording) are
  drafted for this change and not approved one by one.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0062](0062-mcp-servers-assigned-to-bots.md) item 8: `tools` also takes
    a `query`, and one such request may read several server pages;
  - [0070](0070-optional-integration-providers.md) items 8 and 9: tools of
    one account can also be searched, through Composio's tool catalog;
  - [0100](0100-safe-details-and-elapsed-time-of-tool-steps.md) item 1: the
    label of a `tools` request with a `query` names only the service.
- Unchanged: which bot may use which server or account (0062, 0070), the
  approvals of calls, the account choice, and that listing the tools of a
  command asks in Manual
  ([0102](0102-stdio-commands-entered-in-the-app.md)).

## Context

A bot learned which services it has only by asking `/mcp list`, so nothing
in a turn spoke against opening a website first. And `/mcp tools` could
only be read page by page. A server or app with hundreds of tools took many
steps, each filling the model's context with schemas it did not need.

Forces: names, descriptions, and schemas come from third parties; a search
at an outside provider sends it words the model chose; every paired device
reads the event log; and a search must not say "no such tool" when it only
stopped early.

## Decision

1. **Service names in every normal turn.** When the acting bot has any
   service, its turn carries a `<croffle-services>` block right before the
   message: a fixed line and one JSON array of names, such as
   `["Issue Tracker","Gmail"]`. They are the names of its MCP servers and
   the apps of its connected accounts, those that need a new sign-in
   included. IDs, URLs, commands, account labels, identities, and profiles
   never enter.
   - It is read anew from the engine's own registries for each direct,
     group, scheduled, check-back, and bot-to-bot turn, in new and resumed
     sessions. No server or provider is contacted. Automatic learning,
     helper runs, and isolated channel answers get none.
   - At most 32 names and 2 KiB of JSON. Names that look like credentials
     or hold an email address, a URL, a host name, an IP address, or control
     or invisible characters are left out, as are repeats. This also drops
     harmless ones such as "Node.js"; `/mcp list` still has them.
   - Without names, or when the registries cannot be read, there is no
     block and the turn goes on. An earlier block no longer counts.
   - The names are an untrusted hint: no instruction, no permission, and
     perhaps incomplete. `/mcp list` says what can be used, and every
     request is checked as before.

2. **Services before the browser.** For data or actions in a service, the
   built-in guidance has the bot use `/mcp` `list`, then `tools` with a
   `query`, then `call`, before `/browser` or `/computer`. The browser or
   screen comes first only when the user asks for it or for the site
   itself, when the task is visual, or when no assigned service has a
   suitable tool. A denial, a missing sign-in, or a failed call is no
   reason to go around it. This is guidance, not a block in the engine.

3. **`/mcp tools` with a `query`.**
   `{"op":"tools","id":"…","query":"list pull requests"}` searches one
   server or account and answers
   `{"tools":[…],"nextCursor":null,"truncated"?:true}`: the up to 5 best
   matches in the same bounded and filtered form as a page.
   - `query` is 1 to 256 bytes with at least one letter or digit and no
     control or invisible characters, else `invalid`. `query` with `cursor`
     is `invalid` except in item 5.
   - The words are matched against a tool's name, title, and description.
     Generic verbs or the service's own name alone are no match when the
     query says more.
   - `truncated` says that more matched than fit, or that not every tool
     was looked at. No match is `"tools":[]`.
   - Without `query`, pages and cursors work as before. The guidance keeps
     them for when one or two more queries did not settle it.

4. **Bounded reading and a cache for one turn (MCP servers).** The engine
   reads the server's pages itself: at most 32 pages and 1 MiB of tools,
   and no new page after 60 s. At a limit, or at a cursor that repeats or
   is too long, it answers what it found with `truncated`. A fault on the
   first page is the answer's fault. On a later page `forbidden`,
   `unauthorized`, and `conflict` are too; any other gives the matches so
   far with `truncated`.
   - What was read stays in memory for that turn only, for at most 4
     servers, and only for servers the engine calls itself, never for a
     node's servers or for accounts. It holds for exactly that registration
     and sign-in. A search cut short by a fault or by time is not kept.
   - A hit rechecks the turn, device, assignment, URL, and sign-in, so a
     removal or reassignment applies at once. Pages without `query` neither
     use nor fill it.

5. **Approvals stay per request.** A `query` needs no approval where
   `tools` needs none. For a server entered as a command, in Manual, every
   page still starts the program and so asks each time, with the same text.
   There one request reads one page and answers its matches with that
   page's `nextCursor`; the bot goes on with the same `query` and that
   `cursor`. In Auto the engine reads on by itself, and stops with
   `truncated` if the category is set to Manual meanwhile.

6. **Accounts: Composio's catalog, then the account's own session.** The
   engine asks
   [Composio's tool list](https://docs.composio.dev/reference/api-reference/tools/getTools)
   once for that app, with the search words, and takes only the slugs of at
   most 20 tools. It then opens the usual closed session of 0070 item 9,
   limited to that app, that connection, and those tools, and answers only
   what the session offers. The session's own search, its meta tools, and
   multi-execute stay off. A tool of another app or a `COMPOSIO` tool is
   `forbidden`. If Composio refuses the catalog request, the answer is
   `unavailable`; the engine does not start reading pages instead.

7. **What a query tells others.** An MCP server gets no query: the engine
   reads its list and matches the words itself. Composio gets up to 8 words
   with the app and the profile's user there, also when no tool is called
   afterwards. Before that the engine refuses a query that looks like a
   credential or holds the profile's key or IDs, and drops words with
   digits or signs, such as email addresses, links, and numbers. It cannot
   recognize a person's name or other private words, so the guidance asks
   for a few generic English words, never anything from the user's content.

8. **Nothing of it in the log.** No event, log, or approval holds the
   query. The event is `/mcp tools {"service":"GitHub"}` without a page.

## Alternatives considered

- Every tool of every service in the prompt: not chosen; it costs context
  in each turn, contacts every server, and puts third-party text there.
- Composio's session search or its other meta tools: not chosen; 0070
  item 9 keeps them off because they reach beyond one account.
- One query over all services: not chosen; it would contact servers the
  request has nothing to do with, and send the words to each provider.
- Refusing `/browser` while a service fits: not chosen; the engine cannot
  tell whether the user wants the site itself.
- Reading all pages of an account instead of the catalog: not chosen; large
  apps have hundreds of tools with long schemas.
- A cache across turns: not chosen; it would have to follow changes at
  servers that croffle does not see.

## Consequences

- Finding a tool usually takes one step and at most 5 schemas instead of
  page after page.
- The names of a bot's services now reach its AI provider in every normal
  turn, not only after `/mcp list`. They are free text, so nothing private
  belongs in a server's name.
- Composio learns what kind of action a bot looks for, even if it then
  calls nothing.
- Matching is by words. A query in another language or with other terms
  than the tool's can miss it; the bot then tries again or reads pages.
- Not verified: with a real Codex or Claude Code model, whether it follows
  the order in item 2; with a real MCP server; and with a real Composio
  project or For You account, how its catalog matches. The Composio part is
  written from its documentation.
- No migration and no change in the app or its API.

## Open questions

- Whether this ADR is accepted, and whether the limits fit real servers.
- Whether the data notice in Settings should name the search words.
- Whether servers called by a node should get the cache too.
