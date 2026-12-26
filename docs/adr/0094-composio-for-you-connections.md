# 0094 — Use your own Composio For You connections

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized): the connections missing from
  croffle are the personal ones made on Composio's site, in Composio For
  You, not those of a developer project. croffle should offer them now,
  beside the optional project flow that exists.
- Drafted for this change and not approved by the owner: everything else
  below, namely the user API key as the way in, telling the two kinds of
  key apart by their prefix, the organization choice, the rules for
  replacing a key, the stored form, and the wording.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Amends, in part:
  - [0070](0070-optional-integration-providers.md) item 9: a profile is a
    Composio project or one person's Composio For You, and
    "Organization-wide user keys are not supported" no longer holds for
    the second kind;
  - [0091](0091-use-existing-composio-connections.md) items 2 and 4: in a
    For You profile only that person's connections are listed, and the
    "Composio User ID" is never asked for.
- The texts of these ADRs are not rewritten beyond a note.

## Context

Composio keeps two places for connections, and an API key opens only one
kind of them:

| | Composio For You | Developer project |
|---|---|---|
| For | Your own apps, used through Composio Connect, its CLI, and its agent plugins | An application and its users |
| Connections live in | The one [consumer project](https://docs.composio.dev/docs/consumer-agents#run-sessions-in-your-organizations-consumer-project) of your organization, under your own user | That project, under user IDs the application chose |
| Opened with | A [user API key](https://docs.composio.dev/reference/authenticating-to-composio#user-api-key), `uak_…` | A [project API key](https://docs.composio.dev/reference/authenticating-to-composio#project-api-key), `ak_…` |

croffle took only project keys. With one, "Use existing"
([0091](0091-use-existing-composio-connections.md)) lists that project
and cannot show what a person connected in For You.

Forces:

- Composio never gives out an API key of the consumer project, so a
  project key cannot be the way in.
- A user key acts as its owner. It
  [reaches every project its owner can reach](https://docs.composio.dev/reference/authenticating-to-composio#user-api-key),
  so it is worth more to a thief than a project key.
- The consumer project holds the connections of every member of the
  organization.
- Without a scope, a user key addresses a developer project. A missing
  header would silently show the wrong connections.

## Decision

1. **Two kinds of profile, side by side.** "Add profile" has one field,
   "API key". A key that starts with `uak_` makes a **Composio For You**
   profile, any other a project profile as before. The app names the kind
   of every profile. Neither is ever turned into, exchanged for, or used
   in place of the other, and project profiles do not change. The list of
   a project's connections offers the way to add a For You profile.

2. **The organization is chosen, not guessed.** The engine asks Composio
   for the organizations the key's owner belongs to. One is taken; with
   several nothing is stored and the app shows a list named
   "Organization". The choice is sent with the key again and checked
   against a fresh list. Changing the key drops the list.

3. **The scope comes from Composio.** For that organization the engine
   asks Composio for the consumer project and the owner's user in it, and
   accepts only an answer for the same organization, of the type
   `CONSUMER`, with a project and a user. Neither can be entered in the
   app or named by a bot. Composio creates the consumer project if the
   organization has none.

4. **Every later request carries that scope.** The key goes only into the
   `x-user-api-key` header, never `x-api-key`, with `x-org-id` and
   `x-project-id`; only listing the organizations has no scope, and
   finding the consumer project names just the organization. Every list of
   connections is limited to the owner's user, and an entry Composio
   reports for someone else is not shown. The engine never falls back to
   a developer project.

5. **The rest is as for a project profile.** Nothing is granted by adding
   a profile: "Use existing" lists the connections, and each is added on
   its own with a label and bots (0091). "Connect new" signs in under the
   same user, so that connection is in Composio For You too. Sessions stay
   limited to one app and one connection (0070 item 9), the account
   choice and approvals are unchanged, and an added existing connection
   is never revoked, deleted, or reconnected by croffle.

6. **Replacing the key.** Only another user key, for which Composio
   reports the same organization, project, and user, is accepted, also
   while the profile has no accounts. Reaching an account the profile
   already has is not enough, as it is for a project key. Another person
   or organization is `conflict`, the other kind of key or one Composio
   refuses `invalid`, and the old key stays. The comparison needs the
   stored form (item 7): if its file is lost, the profile has to be
   removed and added again.

7. **Storage and contract.** No migration.
   - The profile's `provider` is `composio_personal`, set by the engine
     from the key. Clients still send `composio`, and
     `GET /api/integrations` answers either.
   - The encrypted file of the profile holds the key together with its
     organization, project, and user. A key from the app is always read as
     a plain key, never as that stored form.
   - `{"op":"add_profile","provider":"composio","name","api_key","org_id"?}`
     answers `{"id"}`, or `{"organizations":[{"id","name"},…]}` when there
     are two or more to choose from. `org_id` is only for a user key. A
     key or organization that is not accepted is `invalid`.
   - Nothing else about the routes changes. No answer, event, log, or tool
     result contains the key or the owner's user ID.

## Alternatives considered

- Asking for a project API key of the consumer project: not possible;
  Composio does not give one out.
- Moving or copying For You connections into a developer project: not
  chosen; it needs every sign-in again, which is what this avoids.
- The MCP address of Composio Connect as an ordinary MCP server: not
  chosen; it offers all apps through
  [meta tools](https://docs.composio.dev/docs/composio-connect), so bots
  could not be given single accounts (0070 item 9).
- Reading the key from the Composio CLI's files: not chosen; the engine
  usually runs on another computer or in a container, and it would take a
  credential nobody handed to it.
- Taking the first organization, or the one the CLI uses: not chosen; it
  could show the connections of the wrong organization.
- Two separate fields or forms for the keys: not chosen; the prefix
  already tells them apart.

## Consequences

- Connections made on Composio's site can be used without signing in
  again or having a developer project.
- The engine holds a wider credential than before. The app and
  [security.md](../security.md#integrations) say so; a project key stays
  the narrower choice for anyone who does not need For You.
- Getting the key takes Composio's CLI. The key croffle stores is then
  the CLI's own, so revoking it signs out both.
- A person with several organizations needs one profile for each they
  want to use.
- Composio documents
  [revoking a connection](https://docs.composio.dev/reference/api-reference/connected-accounts/postConnectedAccountsByNanoidRevoke)
  only for project keys. For a For You account "Remove and revoke access"
  still tries it; if Composio refuses, the sign-in is deleted at Composio
  and reported as not revoked, and the app itself may still trust
  Composio.
- Composio marks the
  [consumer project route](https://docs.composio.dev/docs/consumer-agents#run-sessions-in-your-organizations-consumer-project)
  as internal in its API description, so it may change without notice.
- Not run against a real Composio account. That the user filter and the
  scope hold is Composio's documentation plus the engine's checks.

## Open questions

- Whether this ADR is accepted.
- Whether the first run with a real account lists the same connections as
  Composio's site, and what an organization whose members share one bot
  identity (an option Composio's API mentions) shows there.
- Whether Composio will offer a user key with a narrower reach, or a way
  to get one without the CLI.
- See also [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
