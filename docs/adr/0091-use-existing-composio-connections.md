# 0091 — Use connections that already exist in a Composio project

- Status: proposed
- Account choice superseded by [0235](0235-use-assigned-app-accounts-by-id.md)
  (proposed), including for imported connections.
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized):
  - after a Composio project key is entered, the connections that already
    exist in that project show up by themselves; the user picks one and
    gives it a label and bots, without signing in to the app again;
  - connecting something new is a separate action;
  - several accounts can be added, one at a time;
  - people whose profile is already saved get there just as easily;
  - every connection of the project shows up, not only some of them
    (said after an earlier draft listed only usable, not yet added ones);
  - it works over plain HTTP too
    ([0084](0084-integration-and-channel-credentials-over-http.md)).
- Drafted for this change and not approved by the owner: everything else
  below, namely the owner check and the "Composio User ID" field, how
  connections that cannot be added are shown, loading all pages without
  asking, the "View connections" action, that croffle never revokes,
  deletes, or reconnects an added connection, the limits, and the routes.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Amends, in part, [0070](0070-optional-integration-providers.md):
  - item 6: a sign-in is no longer the only way to add an account, and
    "Reconnect" and "Remove and revoke access" do not exist for an
    account added this way;
  - item 8: the adapter can also list existing connections and check one
    of them for adding;
  - item 9: the profile's own `user_id` is no longer the only one in use.
- Amended in part by:
  [0094](0094-composio-for-you-connections.md) (proposed,
  owner-directed), in items 2 and 4, only for profiles with a user API
  key: they list that person's Composio For You connections, and no
  "Composio User ID" is asked for. The text below, which is about project
  keys, is unchanged.
- Answers the open question of 0070 whether existing accounts can be
  imported. The text of 0070 is not rewritten beyond a note.

## Context

Under 0070 every account starts with a sign-in from croffle. Someone who
already connected Gmail or GitHub in their Composio project has to sign in
again and ends up with a second connection beside the first.

Forces:

- A project key opens the whole project, and a project can hold the
  connections of many people. Showing a connection must not give it to a
  bot.
- Composio ties a connection to a user ID, and by default
  [only that user can use it](https://docs.composio.dev/docs/extending-sessions/shared-connections#shared-vs-private).
  Its list can be
  [filtered by user ID, but no longer promises to return it](https://docs.composio.dev/reference/api-reference/connected-accounts/getConnectedAccounts).
- Other programs may depend on a connection that croffle did not make.

## Decision

1. **Existing connections first.** "Connect app" and adding a project key
   open the same dialog. "Use existing" loads the project's connections by
   itself, and "Connect new" is the sign-in of 0070. Each saved profile
   also has "View connections", which opens the same list for that
   profile. Only when the project has no connection at all does the app
   list for a new sign-in show at once; connections that cannot be added
   keep "Use existing" open. "Connect new" can be chosen at any time, also
   while the list loads or after it failed.

2. **What is listed.** Every connection of the selected profile's
   project, private and shared, in any state, also of apps for which
   Composio offers no ready sign-in. No other project is asked. Each shows
   its app and, when Composio reports them, a display name and an alias,
   as untrusted text.
   - One that cannot be added stays in the list, cannot be picked, and
     says why:

     | Shown | `reason` | When |
     |---|---|---|
     | Already added | `added` | croffle has it, also through another profile; this comes before every other reason |
     | Disabled | `disabled` | the connection or its auth config is disabled |
     | Expired | `expired` | the sign-in expired |
     | Pending | `pending` | the sign-in was started and not finished |
     | Failed | `failed` | the sign-in failed |
     | Unavailable | `unavailable` | anything else croffle cannot use: revoked, inactive, an unknown state, or an owner it cannot use |

   - An entry whose connection ID or app name croffle cannot safely read
     is never offered for adding and may not appear at all, so the list is
     complete only for entries it can read.
   - The engine asks Composio for 20 connections at a time, and a page can
     be empty although more follow. The dialog loads all pages one after
     another and shows what it has so far. When a page fails, the
     connections already found stay and "Try again" loads the rest.

3. **Nothing is granted by listing.** Adding takes one connection, a
   label, and an explicit choice of bots; a request without that choice is
   refused. There is no "add all". Every added connection is an account of
   its own, with its own ID, label, and bots (0070 items 2 and 3), and
   counts toward the limit of 64. For another one, open the dialog again.
   At the limit "View connections" still shows the list, but nothing can
   be added until an account is removed.
   As for a sign-in, a label already used for that app and a verified
   identity already connected in that profile are refused.

4. **The owner is checked, not assumed.** Before storing, the engine asks
   Composio again for exactly this connection.
   - *Private:* it must belong to the user ID croffle will use for it.
     When croffle cannot tell which that is, the dialog asks for the
     "Composio User ID", which the project's own dashboard or program
     knows. A wrong one adds nothing.
   - *Shared:* it is used under the profile's own user ID and named
     explicitly, and is added only if Composio lets that user open a
     session with it. croffle does not change its access list.
   - A connection that is not usable at that moment, changed, or was added
     meanwhile is refused, whatever the list said: the list informs, this
     check decides. The user ID comes from the paired device or from
     Composio, never from a bot.

5. **The same closed session afterwards.** Tools and calls run as in 0070
   item 9: one session, one app, exactly this connection, everything wider
   off, now under the verified user ID. The connection and its owner are
   checked again each time. Approvals and the account choice are
   unchanged.

6. **The connection stays Composio's.** croffle only forgets such an
   account; it never revokes, deletes, or replaces the connection, and
   the engine refuses it too, not only the app. When the sign-in expires,
   the user repairs it in Composio. If it stays unusable in croffle, they
   remove the account and add it again, which makes a new ID and needs its
   bots chosen again.

7. **Contract.** `POST /api/integrations` gets two operations:
   - `{"op":"existing","profile_id","cursor"?}` →
     `{"accounts":[{"id","app","identity","alias","needs_user_id","reason"?}],"next_cursor"}`,
     one page; `reason` is a value of the table in item 2 and is absent
     when the connection can be added;
   - `{"op":"import","profile_id","id","app","identity","user_id"?,"label","bot_ids"}`
     → `{"id"}`, the local account ID. `bot_ids` is required; `null`
     means all bots.

   `id` in both is Composio's connection ID. `GET /api/integrations`
   marks such accounts with `"imported":true`. No answer, event, or tool
   result contains a user ID, a token, or more of a connection's state at
   Composio than `reason` tells. The user ID is stored in PostgreSQL
   beside the connection ID (migration `0055`); neither gives access
   without the project key.

## Alternatives considered

- Adding every connection of the project automatically: not chosen; a
  project can hold other people's accounts, and an account without a
  decision about its bots is what 0070 avoids.
- Listing only connections of the profile's own user ID: not chosen; that
  ID is made by croffle, so connections from elsewhere would never show.
- Listing only connections that can be added: drafted first and dropped;
  people missed connections they knew they had and could not see why.
- A button for each further page: dropped for the same reason; a list that
  stops early looks complete.
- Showing the user IDs Composio may return, to pick from: not chosen; they
  can be names or addresses of other people.
- Offering "Remove and revoke access" here too: not chosen; it could cut
  off other programs. Composio's own dashboard does it.

## Consequences

- One sign-in at Composio is enough, and a sign-in finished there but
  never added in croffle can be picked up.
- Any paired device can see which apps are or were connected in the
  project, with display names, aliases, and states, also of other people.
  A project used only for croffle avoids that.
- A project with many connections takes several requests to list in full,
  each time the list is opened.
- Removing such an account from croffle ends croffle's use, not
  Composio's access to the app.
- Whether a shared connection works depends on its access list at
  Composio, which can change at any time.
- Not run against a real Composio project. Owner filtering and shared
  sessions rest on Composio's documentation, which calls sharing
  experimental.

## Open questions

- Whether this ADR is accepted.
- Whether the first real run shows the owner filter and shared
  connections behaving as documented (0070 item 11, stage 1).
- Whether finding the Composio User ID needs more help in the dialog.
