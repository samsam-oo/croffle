# 0180 — Member invitations in Settings

- Status: proposed
- Item 2 superseded in part by [0440](0440-active-account-links.md)
  (proposed): optional reuse and configurable expiry.
- Item 1 superseded in part by [0210](0210-friends-across-engines.md)
  (proposed): Friends replaces Other engines for new conversations.
- Date: 2026-12-26
- Deciders: project owner (details pending)
- Owner direction: move account invitations out of Friends and into an
  admin-only Settings page. Let the person joining choose their username
  and display name during setup.
- Supersedes [0167](0167-friends-and-asking-a-shared-bot.md) item 1 in
  part (where invitations and member management live). Extends
  [0163](0163-local-accounts-and-friends.md) items 2 and 3 and
  [0168](0168-settings-navigation.md) item 2. Amends the request shape in
  [0020](0020-pairing-request-expected-kind.md) item 1 for invitations only.
- Item 3 superseded in part by [0183](0183-first-owner-setup.md)
  (proposed): first owner setup uses the same profile step.

## Context

A friend request connects two existing accounts. Inviting a new person
instead authorizes creation of a private workspace on this engine. The
person sending the invitation need not know what handle or name the
recipient wants. An unused link should not claim either a name or a
workspace.

## Decision

1. Keep **Add friend** for requests by exact local handle. Only the owner
   and admins see **Settings → Administration → Members** or find it in
   search. Keep `/settings/members`; knowing it grants no access. Keep
   independent rooms under **Settings → Connections → Other engines**.
2. **Invite member** issues a single-use link, valid for five minutes.
   Require an active owner or admin, not a recipient profile. Create no
   account on issue or on opening the link. Check the inviter's authority
   again at redemption and enforce the 16-account limit. Only the holder
   who successfully submits a valid, available username and display name
   joins as a member and pairs their first device. This grants neither
   friendship nor access to anyone else's bots.
3. Keep the `#pair=` format and the [native address field](0152-pair-with-the-server-address.md).
   The engine's page handles onboarding. Only a valid member invitation
   gets `422` on the initial device pairing request. That asks for both
   profile fields without spending the link. Send them with the same token
   to the same endpoint. Correcting a name does not extend the deadline.
   Requests with profile fields cannot redeem ordinary device or node
   links. See the [wire contract](../security.md#member-invitations).

## Alternatives considered

- Keeping invitations in Add friend mixes a management action with a
  social request, even when the action is hidden from ordinary members.
- Reserving a profile in advance puts the choice back on the inviter
  and leaves unused accounts when links expire.

## Consequences

Anyone holding the link can choose a profile and claim the account first.
Send it privately and verify the engine address. A handle is still not a
login or proof of identity. There is no public registration or recovery of
an existing account by name. The engine and its web client must agree on
this new pairing step; the native shell needs no second token field.
See [instructions](../../README.md#local-accounts) and
[review targets](../quality.md#shared-room-checks).

## Open questions

None yet.
