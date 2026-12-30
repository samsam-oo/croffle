# 0382 — Optional Vault use notices

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (direction); details drafted, pending review
- Owner direction, given in chat on 2026-12-31 (translated from Korean):
  "Security notifications, about reading key values, should be switchable in
  notification settings, off by default."
- Amends [0292](0292-the-bot-enters-emails-and-names-itself.md) item 8 and
  [0322](0322-no-alerts-for-sent-private-values.md) item 2 in part. The latter's
  no-alert rule for sent values stays unchanged.

## Context

The existing notices were not all alerts: secure browser dispatches and node
desktop typing appeared as private Vault rows in Inbox and counted on its
bell, but could not raise push or live alerts. Successful `/secrets` `read`
was only in Vault activity. Questions, approvals and failed turns have their
own delivery paths; a waiting secure form appears only in its open chat.

## Decision

The default-off workspace choice is the owner's direction. These API and
retention details are drafted implementation choices, not separately approved:

1. An active paired device reads or changes the workspace's choice with
   `GET` or `POST /api/notifications/security`. The POST object and both
   responses are `{"enabled":bool}`. The registered settings key is
   `notifications.security`; absence means false. Nodes, revoked devices and
   credentials of other kinds cannot change it. Other workspaces are separate.
2. Only Vault use notices are controlled. A browser dispatch, including an
   automatic one, desktop typing, or a successful `/secrets` read made while
   enabled gets a notice stamp. Off-time uses and pre-upgrade activity are not
   retroactively turned into notices. An attempt stopped before dispatch, or
   a read with no readable fields, gets no use notice.
3. OFF immediately hides these Vault rows, including their unread contribution
   to the bell. It does not erase their account-wide read marks. Turning ON
   again restores previously opted-in rows still in the existing seven-day,
   latest-100-activity window, with their read marks. Other Inbox rows, pending
   counts and all Vault activity are unaffected.
4. Sent values still never alert: no push, live alert, preview, retry or held
   phone delivery. Actual reads made during the current enabled interval can
   alert through the existing Important activity policy, foreground suppression,
   registration start time, phone hold and retry checks. Alerts use the existing
   generic open-only Inbox target. No values, fields, bot, account or site
   details are included. Re-enabling never alerts old occurrences, even ones
   previously opted in; repeating the same choice does not reset the interval.
5. Inbox validators include the preference, the notice set and its expiry.
   The setting is read fresh, not cached for a turn. There is no new event
   containing use details: preference changes use `settings_changed` as usual.
6. This setting grants no access and changes no read, fill or approval checks.
   `/secrets` reads still return only eligible email, text and URL fields, not
   passwords or keys. The bounded audit keeps every outcome whether ON or OFF.

## Alternatives considered

- Gate push alone: it was already disabled for dispatched values and would
  leave today's visible Inbox rows and bell unchanged.
- Enable push for sent values too: contrary to the earlier owner direction.
- Hide audit activity: would remove the record rather than reduce notices.
- Show or alert every old use on opt-in: would turn enabling into a backlog
  and create notices for uses made without the preference.

## Consequences

Engine API/data paths are implemented with migration `0177`, adding a nullable
notice timestamp to existing activity, not a new table. Inbox uses the existing
`vault` kind and destination. Successful reads can now reach notification
transports only with both the workspace opt-in and the destination's existing
policy. The preference has no UI yet: visual settings changes await design
confirmation. No web, native or protocol changes are included. Real AI models,
providers, push services and devices have not been verified for this change.

## Open questions

- Owner acceptance of the drafted historical-visibility and delivery details.
- The setting's label and placement in the redesigned notification settings;
  no new visual design has been built. See [current status](../../CONTEXT.md#current-status).
