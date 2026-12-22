# 0042 — Active devices with identifying details, and removal on revoke

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Amends, in part: [0018](0018-m4-app-client-shell-and-device-credentials.md)
  item 2 (the `GET /api/devices` and revoke answer shapes, what a
  revoke does to the stored row, and how the app shows the list), and
  [0016](0016-m2-core-pairing-events-chat-approvals.md) items 2 and 3
  (`actor_id` and the other history columns name an actor number that
  outlives its device, and `croffle-engine devices` lists active rows
  only). The rest of 0018 item 2 stands: who may list and revoke, the
  confirmation before a revoke, and the end of a revoked key's
  connections.
- Note: on 2026-12-20 the project owner, looking at a Devices list that
  showed only "Device 1" to "Device 5", "Node 6", and a Revoke button or
  "Revoked", asked for details that tell the entries apart, such as an
  IP address or device information, and for a much cleaner design.
- Note: later on 2026-12-20, after a draft of this ADR that kept revoked
  entries in a collapsed "Revoked" section, the project owner directed
  that revoked devices need not be listed at all and may be deleted
  from the database entirely ("revoke된건 굳이 애초에 리스트업
  안해도될듯 디비에서 완전 삭제해도될듯"). That direction replaces the
  earlier draft's revoked section, its `revoked` and `revoked_at`
  fields, and its retention of revoked rows.
- Note (2026-12-20, later): at the user's request the Devices shortcut
  at the foot of the left pane was removed as redundant, so item 11's
  list is shown only in Settings → Devices; the list itself is
  unchanged. The text below is unchanged.
- Amended in part by: [0072](0072-node-names.md) (proposed), for nodes
  only: item 6 (entries gain `name` and `hostname`), item 7 (a node's
  connection also records its host name), and item 11 (a node is shown by
  its name or host name, and renamed in its details). The rest of this
  ADR stands.
- Superseded in part by: [0083](0083-names-instead-of-internal-ids.md)
  (proposed; the owner directed on 2026-12-22 that the app show no
  internal IDs), only in item 11: neither the row nor the details show an
  ID. The rest of this ADR stands.
- Owner direction, as above: identifying details and a cleaner list;
  no revoked entries in the list; revoked devices removed from the
  database. Drafted for this change and not approved by the owner:
  everything else below, namely the fields and when they are written,
  the client labels, the `croffle.actors` table and which columns use
  it, migration `0023`, the handling of engines from before it, the
  answer and error shapes, the CLI output, and the layout.

## Context

Since M4 any active device lists and revokes every device and node in
the app ([0018](0018-m4-app-client-shell-and-device-credentials.md)
item 2). The list carried only `id`, `kind`, and `revoked`, so nothing
told the owner which entry was the phone, the laptop, or a lost
browser, and a wrong revoke locks out a device the owner still uses.
Revoking only set `revoked_at`: the row kept its key hash, kind, and
pairing time for good, and every revoked device stayed in the list.

The engine already knows two facts at pairing and at every
authenticated connection: the client address that the ingress policy
admitted, after the trusted-proxy check of
[0015](0015-local-network-transport-and-ingress.md), and the request's
`User-Agent` header. Other tables record which device did something,
as foreign keys to `croffle.devices`: `events.actor_id`,
`bots.created_by`, `approvals.requested_by` and `decided_by`,
`node_grants.granted_by`, `settings.updated_by`,
`document_versions.actor_id`, and `skill_activations.approved_by`. A
plain `DELETE` of a device row would fail on them, and cascading it
would erase the shared conversation.

Constraints: no connection history, logs, or events; no change to
authentication or to `POST /api/pair`; no new dependency; nothing that
turns the raw `User-Agent` into a stored fingerprint
([0012](0012-security-principles.md)); and an engine of the previous
version may still run against the migrated database during a rolling
upgrade.

## Decision

1. **Revoking removes the device.** `POST /api/devices/{id}/revoke`
   and `croffle-engine revoke <id>` delete the device's or node's row
   from `croffle.devices`, with its key hash, kind, pairing time, last
   address, client label, and last connection time. A node's grant
   (`node_grants`, keyed by the node) is deleted with it. The key is
   then unknown, refused like any other unknown key, and live
   connections that used it end at their next check (about 2 s), as
   before. Nothing records that, when, or by whom it was revoked.
2. **Actor numbers.** A new table `croffle.actors` holds only `id`: the
   number of every device or node ever paired, with no kind, time,
   address, or other data. The database registers each new
   `croffle.devices` row there in the same statement that inserts it,
   whichever engine version writes it, and a number is never issued
   twice. The history columns listed in Context reference
   `croffle.actors` instead of `croffle.devices`, so events, bots,
   approvals, grants given, settings, document versions, and skill
   approvals keep the number of a removed device. What that device was
   is no longer stored. `node_grants.node_id` still references
   `croffle.devices` and is deleted with the node. Authorization reads
   only `croffle.devices`: a device or node is active exactly while
   its row exists, and every check that required an active device
   still does.
3. **Idempotent removal.** Revoking a number that was issued but whose
   row is gone (revoked before, by another device or the CLI, or by the
   migration in item 4) succeeds again with the same answer, and
   concurrent revokes of one ID all succeed while the row is deleted
   once. A malformed ID or a number that was never issued is still
   `invalid` in the app and a failure in the CLI.
4. **Migration `0023`.** It creates `croffle.actors`, registers every
   existing device and node ID, revoked or not, moves the history
   columns to it, makes the node grant follow its node, and deletes
   every revoked row together with its key hash, details, and node
   grant. This cannot be undone; the deleted rows remain only in
   database backups taken before it.
5. **Engines from before `0023`.** During a rolling upgrade an older
   engine may still pair, list, and revoke against the migrated
   database. Its inserts are registered as actors by the database, and
   its revocation, which sets `revoked_at`, deletes the row in the same
   statement, so no revoked row stays behind. The `revoked_at` column
   remains only for those engines; no row keeps a value in it.
6. **Wire shape.** `GET /api/devices` returns the active devices and
   nodes only, oldest first, as
   `[{"id","kind","paired_at","last_ip","client","last_connected_at"}]`,
   with no `revoked` or `revoked_at`. `POST /api/devices/{id}/revoke`
   with exactly the body `{}` answers `200` with `{"id"}` and nothing
   else. Times are Unix epoch milliseconds as JSON numbers: `paired_at`
   (the row's creation, always set) and `last_connected_at` (`null`
   until a connection is recorded). `last_ip` is a string or `null`;
   `client` is a label from item 8 or `null`. No key material is ever
   returned.
7. **What is recorded, and when.** Migration `0022` adds three nullable
   columns to `croffle.devices`: the last address (a host address, not
   a prefix), the client label, and the last connection time. Existing
   rows get `NULL` and nothing is backfilled.
   - A successful pairing stores the admitted address and, for a
     device, the client label, in the same statement that creates the
     row. It does not set `last_connected_at`.
   - A successful authenticated connection replaces the address, the
     label, and `last_connected_at`: `/ws` once a device key is
     accepted, and the node link `/node` once a node key is accepted and
     its grant read. This also fills rows paired before the upgrade.
   - Nothing else writes them: not a refused or failed authentication,
     not the screen relay, not an HTTP API call, and not individual
     messages on an open socket.
   - The address is the one the ingress admitted: the forwarded client
     in trusted-proxy mode, otherwise the TCP peer, IPv4-mapped IPv6 as
     IPv4, in full (not the `/64` the pairing rate limit counts).
8. **Client labels.** The engine maps the optional `User-Agent` header
   to a fixed, coarse label from an allowlist, "<Browser> on <OS>" (for
   example "Chrome on macOS", "Safari on iPhone", "Firefox on Linux"):
   the first matching browser of Edge, Opera, Samsung Internet,
   Firefox, Chrome, and Safari, and the first matching platform of
   iPhone, iPad, Android, ChromeOS, Windows, macOS, and Linux. With
   only one of them known, the label is that name alone; with neither,
   a missing or non-ASCII header, or a node, it is `null`. The raw
   header is never stored, logged, or returned.
9. **Retention.** Each detail holds only its latest value, overwritten
   in place, and is deleted with the row when the device is revoked.
   There is no history of addresses or connections, and no event or
   log line is written for them.
10. **Operator CLI.** `croffle-engine devices` prints one line
    `<id> <kind> active` per active device or node, oldest first; a
    revoked one no longer exists and is never listed.
11. **The list in the app.** Settings → Devices and the Devices shortcut
    show the same list of active entries only. The device in use comes
    first, marked as this device, then the other devices and nodes.
    Each entry is a compact row: an icon, its client label, or its kind
    and ID without one, then the address and when it last connected,
    when known; without a recorded connection the address is labelled
    as the one it paired from. On a phone-width screen the row keeps two
    lines, the name and the address, with a long address shortened; the
    last connection time is left out of view there but stays in the
    entry's accessible name, since the details repeat it in full.
    Selecting an entry opens its details in place, one entry at a time:
    its full address, its ID, the full date and time it was paired and
    last connected, and Revoke, which on a phone-width screen takes a
    full-width row of its own below them. The revoke confirmation also
    shows the full address.
    There is no revoked section, revoked time, or revoked state.
    Revoking still asks for confirmation first, and the entry then
    leaves the list.
12. **Active is not online.** "Active" means the key is still accepted.
    Neither the list nor the CLI says whether a device or node is
    connected now; the app shows "last connected", never an online or
    offline state.

## Alternatives considered

- Revoked entries in a collapsed "Revoked" section, rows kept with
  their last details (this ADR's earlier draft): replaced by the
  owner's direction not to list revoked devices and to delete them.
- Hiding revoked rows but keeping them stored: rejected; it keeps the
  key hash, addresses, and labels the owner asked to delete.
- Wiping a revoked row's key and details but keeping it in
  `croffle.devices` as a tombstone: not chosen; every reader would
  have to filter it out again, and its kind and pairing time would
  remain. A separate number-only table keeps `croffle.devices` equal
  to the active set.
- `ON DELETE SET NULL` on the history columns: not chosen; several are
  `NOT NULL`, events of different removed devices could no longer be
  told apart, and a removed ID could not be revoked idempotently.
- `ON DELETE CASCADE` on the history columns: rejected; it would delete
  shared conversation events, bots, and approvals.
- Expiring revoked rows after some time: not chosen; the owner asked
  for no revoked entries at all.
- A connection history or audit log per device: not chosen; it adds a
  table, retention rules, and more personal data than telling entries
  apart needs.
- Storing or returning the raw `User-Agent`: rejected; it is unbounded
  client text and a tracking fingerprint, and a coarse label is enough
  to recognise a device.
- Names the user gives each device: not evaluated in depth; it needs a
  rename route and input rules, and can follow later.
- An online indicator: not chosen; the engine has no presence signal
  shared across instances, and "last connected" is honest about what it
  knows.
- Looking up a location for the address: not chosen; it needs a new
  data source, means nothing for private addresses, and would suggest a
  precision the address does not have.

## Consequences

- A revoke cannot be undone, and after it the database no longer knows
  what the device was, when it was paired or revoked, or who revoked
  it. History keeps only its number; telling which removed device did
  something is no longer possible from croffle's data.
- Upgrading deletes every device and node revoked before it, with
  their key hashes, details, and node grants. Database backups keep
  them until those backups are gone.
- A removed node that pairs again gets a new ID and starts pending, as
  before; its old grant is gone.
- The revoke answer is `{"id"}` and the list has no `revoked` or
  `revoked_at`; clients that read them change with the engine.
- While an engine from before `0023` still runs, its list shows only
  active rows, since revoked ones no longer exist, and it treats a
  removed ID as unknown, unlike the new engine.
- Every active device sees the last address and client label of every
  active device and node, the same trust as listing and revoking. A
  stolen key can read where and with what the owner's devices connect
  from.
- The address is the last one the engine saw, not where a device is
  now. Behind NAT, a VPN, or a proxy it is the gateway's address, so
  several devices can share one, and a device's address can change at
  any time (DHCP, IPv6 temporary addresses, switching networks).
- The label comes from a header the client controls. It helps a person
  recognise an entry; it is not proof of the device, the browser, or
  the operating system, and an unusual browser shows `null`. The native
  shell's label is whatever its web view reports.
- Devices paired before the upgrade show no address or label until
  their next authenticated `/ws` connection; nodes until their next
  `/node` connection. Nodes never have a label.
- Addresses are personal data kept in PostgreSQL in clear while the
  device is active, and in database backups. They are never sent in
  telemetry.
- Each authenticated connection costs one extra row update; open
  sockets cost nothing more.
- Pairing, authentication, and the pairing JSON do not change.

## Open questions

- Whether this ADR is accepted.
- Whether every active device should see the addresses of the others,
  together with the open question of who may revoke whom in
  [0018](0018-m4-app-client-shell-and-device-credentials.md).
- Device names chosen by the user.
