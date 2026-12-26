# 0123 — Paginate and search stored channel messages

- Status: proposed
- Date: 2026-12-23
- Deciders: project owner
- Owner direction, 2026-12-23 (summarized from Korean): the AI must be able to
  see and search more than 10 channel messages already received and stored.
- Drafted for this change and not approved by the owner: the optional limit,
  query and cursor fields, their bounds and semantics, and the page shape.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Amends [0076](0076-channel-connections-owned-by-one-bot.md) and
  [0023](0023-agent-channel-tools.md) only for `recent` on managed Discord
  and Slack connections. It does not change the legacy `/recent` command.
- Superseded in part by [0128](0128-answering-bot-reads-stored-channel-messages.md)
  (proposed): item 1 and the permission statements only; the answering bot
  no longer needs the `read` grant. Paging and search behavior stay.


## Context

The `recent` operation of a managed Discord or Slack connection returns at
most 10 messages croffle has already received and stored. That prevents an
agent from reviewing a longer stored conversation or finding a phrase in it.
`history` and `search` in [0115](0115-read-older-discord-and-slack-messages.md)
read from the platform and are separately permissioned; this change is for
stored messages only.

## Decision

1. `recent` continues to require the answering bot's `read` grant ("Read
   recent"). It takes the required `channel`, the existing optional
   `connection_id`, and optional `limit`, `query`, and `cursor` fields.
2. `limit` defaults to 20 and must be from 1 through 40. A nonblank `query`
   is a case-insensitive literal substring filter over all eligible stored
   messages, applied before the page limit. `cursor` is an opaque string
   from the previous result, pointing before that page's oldest match; a
   malformed or otherwise invalid cursor is refused rather than treated as
   a new search.
3. Each page contains eligible matches in oldest-first order, in the same
   untrusted recent-message string format. Its existing JSON includes
   `next_cursor`: a string for fetching older matches, or `null` when none
   remain. With no query, all eligible stored messages are matches.
4. The existing channel access, grant, restriction, retention and trimming
   rules are unchanged. This does not fetch platform history or recover
   messages no longer stored, and it does not change `history`, `thread`,
   `message`, `around`, `search`, the legacy `/recent`, or the UI.

## Alternatives considered

- **Use platform history or the history `search` operation.** Not chosen:
  that changes the data source and requires the separate `history` grant.
- **Return only the first matching page from the newest messages.** Not
  chosen: a query must look across all eligible stored messages before
  limiting results.
- **Change the legacy `/recent` helper at the same time.** Not chosen: this
  change is only to the managed-connection operations.

## Consequences

- An agent can search and page through the stored messages it is allowed to
  read, while the result remains untrusted data.
- More already-stored channel text can reach the AI vendor when the agent
  requests it. Retention and trimming still bound what is available; older
  platform messages not received and stored remain unavailable through
  `recent`.
- The permissions and restrictions of `read` remain distinct from the
  `history` permission used to read messages from Discord or Slack itself.
- Not verified: no real Discord or Slack was used.

## Open questions

- Whether this ADR is accepted.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
