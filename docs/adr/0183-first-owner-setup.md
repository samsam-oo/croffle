# 0183 — First owner setup

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (details pending)
- Owner direction: let the first owner sign up from a link, choosing a
  username and display name and pairing the first device just as a new
  member does.
- Extends [0163](0163-local-accounts-and-friends.md) items 1 and 2.
  Supersedes [0180](0180-member-invitations-in-settings.md) item 3 in
  part: the profile step also applies to first owner setup. Amends
  [0020](0020-pairing-request-expected-kind.md) item 1 accordingly.

## Context

The first user has a workspace in the original database before anyone
pairs. Pairing straight into a default profile makes the owner go back
and edit it later. Inviting a member instead would create a second
workspace, and nobody is signed in yet to issue that invitation.

## Decision

1. On an unclaimed installation the operator's `croffle-engine pair device
   [origin]` issues a link for the first owner. `pnpm dev:pair` uses the
   same command. Only the latest setup link works, once, for five minutes
   from issue. There is no public claim page or role choice.
2. Use the same `#pair=` link, [native address field](0152-pair-with-the-server-address.md)
   and profile form as for a member invitation. A valid setup link gets
   `422` on the initial device request. Opening the link neither claims
   the account nor extends its life. Submit both names to the same
   endpoint with the same token. Only the server determines what it grants.
3. In one transaction, spend the link, set the original owner's username
   and display name, and pair the first device. Keep the account ID, role,
   workspace and existing data. Create no additional account or database.
4. A node does not count as the first device. Once a device has paired,
   the command issues ordinary device links for the original account,
   even after all devices are revoked or ownership changes. Never reopen
   setup based on an empty active-device list. On upgrade, treat ambiguous
   [revoked credentials](0042-device-list-details.md) as prior device use.
   Member invitations and pairing one's own additional devices do not change.

## Alternatives considered

- Let the first visitor choose the owner profile: anyone who can reach
  a fresh engine could take it over.
- Ask the operator to supply the names: the person installing the server
  need not be the person who will own it.

## Consequences

Whoever redeems the setup link first gains the owner's authority. Deliver
it privately. Reissuing it cannot undo a completed pairing. The engine
and its page must agree on the [profile step](../security.md#pairing-with-a-profile);
no new native input is needed. See [setup and upgrade](../../README.md#local-accounts)
and [review targets](../quality.md#shared-room-checks).

## Open questions

None yet.
