# 0020 — Pairing requests name the expected kind

- Status: proposed
- Item 1 extended by [0440](0440-active-account-links.md) (proposed):
  a claim ID for device requests.
- Date: 2026-12-20
- Deciders: project owner
- Item 1 amended by [0180](0180-member-invitations-in-settings.md)
  (proposed): only a member invitation accepts profile fields. Ordinary
  device and node links keep the exact request shape below.
- Item 1 further amended by [0183](0183-first-owner-setup.md)
  (proposed): the first owner's setup link also accepts profile fields.

## Context

A pairing token is bound to its kind, `device` or `node`
([0016](0016-m2-core-pairing-events-chat-approvals.md) item 1). Until now
the client posted only `{"token": "..."}` to `POST /api/pair`, the engine
redeemed the token atomically, and the client checked the returned kind
afterwards. Pasting a node link into the app, or giving a device link to
`croffle-node pair`, therefore spent the token and created an active
device or node whose key the refusing client discarded. That credential
stayed active, held by nobody, until someone revoked it, and the operator
had to issue a new link.

croffle is pre-release: the engine, the web client, the native shell (which
runs the web client), and the node ship from one repository, and no
released client depends on the old request.

## Decision

1. `POST /api/pair` takes exactly `{"token": "...", "kind": "device"}` or
   `{"token": "...", "kind": "node"}`. `kind` is mandatory and names the
   kind the client expects. There are no aliases, no default, and no
   compatibility mode: a body without `kind`, with another value, or with
   any other field is malformed, like any body that breaks the JSON rules.
2. The engine redeems the token only if its stored kind equals the
   expected kind, in the same atomic statement that deletes the token and
   creates the credential. A token of the other kind gets the same `401`
   `unauthorized` as an unknown, used, or expired token; the token stays
   unused and no device or node is created.
3. A wrong-kind attempt counts against the pairing rate limits (per source
   and in total) like every other redemption attempt.
4. The success response is unchanged: `{"id", "key", "kind"}`. Clients
   still check that the returned kind is the one they asked for and treat
   anything else as a broken answer.
5. The web client and the native shell send `device`; `croffle-node pair`
   sends `node`. All clients and the engine change together.

This supersedes only the request shape `{"token"}` of
[0016](0016-m2-core-pairing-events-chat-approvals.md) item 1; the rest of
that item (token format, lifetime, hashing, limits, keys) stands.

## Alternatives considered

- **Consume the token, then check the kind in the client** (the previous
  behavior). Not chosen: a mistake spends the link and leaves an active
  credential that nobody holds.
- **Consume the token, then have the engine revoke or roll back a
  wrong-kind credential.** Not chosen: it still spends the link, and the
  redemption is no longer one atomic step.
- **Optional `kind` with the old behavior when it is missing, or aliases
  such as `app`.** Not chosen: pre-release, every client updates at once,
  and a compatibility path keeps the bug reachable.
- **A distinct error for a wrong-kind token.** Not chosen: it would tell
  whoever holds a token that it is valid and of the other kind. Not
  evaluated in depth.
- **Separate endpoints per kind.** Obvious alternative, not evaluated in
  depth; a field in the one existing route is smaller.

## Consequences

- A link used with the wrong program stays valid until it is redeemed by
  the right one or expires after 5 minutes. A misplaced link is therefore
  still sensitive for that time; the operator can let it expire.
- Clients cannot tell a wrong-kind link from an invalid, used, or expired
  one; their messages name all of these causes.
- Older clients that send only `{"token"}` are refused as malformed. This
  is a breaking change, acceptable only because croffle is pre-release.
- Nothing here is deployed; the change ships with the pre-release code.

## Open questions

- Owner acceptance of the mandatory field over consuming the token first
  (question 27, 2026-12-20). Tracked in [CONTEXT](../../CONTEXT.md#undecided-and-proposed).
