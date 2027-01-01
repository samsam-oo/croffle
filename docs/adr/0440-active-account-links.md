# 0440 — Active account links

- Status: proposed
- Date: 2027-01-02
- Deciders: project owner (direction, 2027-01-01); limits and protocol drafted
- Supersedes in part [0007](0007-pairing-and-authentication.md),
  [0163](0163-local-accounts-and-friends.md) item 2 and
  [0180](0180-member-invitations-in-settings.md) item 2 on expiry and reuse.
  Extends [0020](0020-pairing-request-expected-kind.md) item 1 for device
  claims and changes Disconnect in [0138](0138-desktop-menu-and-linked-node.md).

## Context

A device link grants access to the issuer's account. A member invitation
creates a different account. A longer-lived link must be cancellable even
when its original address is no longer available.

## Decision

The owner chose five minutes and one use by default, with one hour, one day,
seven days, a custom local date or no expiry, independently of reuse. Both
kinds allow reuse without expiry. List only usable links, never an address
or past history. Everyone manages their own sign-in links. All owners and
admins manage all member invitations. Cancellation does not undo completed
pairings or registrations. Operator and node links remain single-use for
five minutes.

Draft details: cap permanent sign-in links at five per account and app
issuance at 100 open links per kind and scope. Accept a custom instant up to
366 days ahead. A reusable claim needs a fresh random ID; keep only its
digest until the link ends. Replays get no second credential. See the
[wire contract](../rpc.md#active-account-links).

## Alternatives considered

Keeping a 90-day history was rejected. Invalidating every link on any
revocation would also destroy unrelated long-lived links. Invalidate links
issued by that device and legacy links with unknown issuers instead.

## Consequences

Migration `0223` adds columns to the two existing tables. Back up the
shared database first. Disconnect revokes the active device and its linked
node. A permanent reusable link is a standing bearer credential; protect it
like a device key. The digest set grows with successful uses until the link
ends. [Security](../security.md#pairing-and-devices) describes the boundaries.
This change adds the engine contract and client claim/logout behavior, not
link management screens.

## Open questions

None yet.
