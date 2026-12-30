# 0387 — Live MCP Logins follow the bot's permission

- Status: accepted
- Date: 2026-12-31
- Deciders: project owner
- Supersedes in part: [0380](0380-saved-secrets-in-commands-and-mcp.md),
  only the unconditional paired approval for live MCP Logins in item 5 and
  the corresponding after-approval wording in item 4. The other decisions in
  0380 remain proposed; accepting this override does not accept them.

## Context

ADR 0380 originally said that a live 1Password or Dashlane Login always
requires approval in an MCP call. On 2026-12-31 the owner explicitly overrode
that requirement: using a live Login must not itself prompt when the
connection grants the bot access and the exact HTTPS origin matches.
The original 0380 text is retained as history, with a supersession notice.

## Decision

1. **No approval solely for a live Login.** An eligible live 1Password or
   Dashlane Login in an MCP call runs without asking when the bot has access
   to that connection, the direct engine HTTPS server's exact canonical
   origin matches, and the bot's MCP tools permission is not Manual.
2. **Keep explicit review choices.** MCP tools on Manual still requires one
   paired approval for the exact server/tool and argument templates. Keep
   saved-item approval defaults and effective Ask behavior unchanged: an
   effective Ask saved item in the same call still requires approval.
   An explicit ask-each-time choice for a connection/item, if such a choice
   exists, must still ask. Live connections currently have no such setting;
   this amendment does not introduce one or infer one from unrelated saved
   items.
3. **Keep every other boundary.** Preflight reads metadata, not values.
   Discovery happens fresh at execution, after any required approval, and
   must find one unambiguous eligible exact-site Login from the authorized
   connection. Existing lock, revision, freshness, expiry, grant, revocation,
   device, turn and unchanged-destination checks remain. No cross-site,
   raw-reference, node-relay, connected-account, HTTP or stdio fallback is
   added. Values resolve only at execution; known raw, joined and transformed
   echoes remain masked before projection or held-result storage.
4. **No new UI.** This changes live-MCP-Login approval policy and its model
   instructions and documentation, not saved-item defaults, browser sign-in
   policy, command grants or command-consent visuals.

## Alternatives considered

- Keep 0380's live-Logins-always-ask rule: explicitly overridden by the owner.
- Treat automatic live use as permission to bypass origin, grant, freshness
  or revocation checks: not authorized by the override.

## Consequences

A bot with MCP tools on Auto can send a live Login to its granted exact-origin
HTTPS server without a paired-device prompt. Granting connection access
therefore permits that use without a separate per-call human review; trust
in the whole destination matters. Manual remains available for review.

All of [0380's threat-model limits](0380-saved-secrets-in-commands-and-mcp.md#threat-model-and-limits)
remain: trusted components and recipients see plaintext, exact masking does
not prevent onward disclosure or partial/re-encoded echoes, and revocation
after dispatch cannot recall values or undo effects.

Acceptance records the owner's permission decision, not a passing check or
real-provider result. Engine policy, regression coverage and model-facing
copy must agree with it; real providers, MCP servers, nodes and model behavior
remain unverified by this record. Command-consent UI still awaits design
confirmation.

## Open questions

None for this override. The unrelated drafted syntax, grants, destination
limits and command-grant UI questions in
[0380](0380-saved-secrets-in-commands-and-mcp.md#open-questions) remain open.
See [CONTEXT.md](../../CONTEXT.md#current-status).
