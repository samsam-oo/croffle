# 0072 — Node names: the host name by default, changeable in the app

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the project owner asked that a node's name default
  to its hostname and be changeable ("노드 이름은 hostname을 기본값으로
  하고 바꿀 수 있게 하면 좋을듯"). Everything else below (when the host
  name is sent, the wire field and its announcement, the API, the limits,
  and where a node is renamed) is drafted while implementing it and is not
  owner-approved.
- Amends, in part:
  [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) item 3
  (`NodeFrame` gains `hostname` 6, used only by `auth`), and
  [0042](0042-device-list-details.md) items 6, 7, and 11 (two more fields
  in the device list, one more value recorded for a node's connection,
  and the name shown for a node). Its open question on device names stays
  open for devices that are not nodes.
- Superseded in part by: [0083](0083-names-instead-of-internal-ids.md)
  (proposed; the owner directed on 2026-12-22 that the app show no
  internal IDs), only in items 1 and 3: a node without a name or host
  name is an "Unnamed node", and no number stands beside a name. The
  number still selects a node in commands, grants, and the API.
- Note (2026-12-24, drafted with the dialogs of
  [0071](0071-nodes-in-settings-and-a-floating-screen.md)): in Settings →
  Nodes the field of item 6 is in the node's "Details" dialog, on a phone a
  sheet. The dialog can be closed while a name is being saved; if that then
  fails, the app's general error shows the reason, and the name and the
  reason are in the field when "Details" is opened again. How the field
  saves and Settings → Devices are unchanged. The text below is unchanged.

## Context

The app showed every node as "Node 7", the number the engine gave it at
pairing. With more than one computer the user had to remember which number
was which. The number is still what selects a node (`/run@7`), and the
node key is what authenticates it.

A host name can contain a person's name or an internal domain, so it
should go only to the engine the computer was paired with. The node wire
is strict: an engine refuses an `auth` frame with a field it does not
know, so a node that always sent one could not connect to an engine from
before this change.

## Decision

1. **Shown name.** The app shows the user's name for a node, else the
   host name the node last reported, else "Node <id>". Names need not be
   unique. They select, identify, and authorize nothing: `@<node-id>`,
   grants, keys, and history keep using the number, which stays visible
   beside a name.
2. **Host name.** The node reports the full host name as the system gives
   it, `.local` or a domain included: `uname` on macOS and Linux,
   `COMPUTERNAME` on Windows. It reads it again for every link. A name
   that is not 1 to 255 bytes of letters and digits of any script, `-`,
   `_`, and `.` is not sent.
3. **When it is sent.** Only in the `auth` frame of the `/node` link,
   together with the node key, and only when the engine's upgrade
   response carries the header `x-croffle-node-hostname`. The pairing
   request and the upgrade request never carry it. A node therefore shows
   as "Node <id>" from pairing until its first `croffle-node run`. An
   older engine gets the frame it always got; an older node sends no host
   name and is shown by its number.
4. **Storage.** Migration `0034` adds `name` and `hostname` to
   `croffle.devices`, for nodes only, and `0038` raises the `hostname`
   limit from 64 to 255 bytes. Each authenticated link replaces
   `hostname`, or clears it when none was sent, and never touches `name`.
   Both are deleted with the node. Neither is logged or written as an
   event.
5. **API.** `GET /api/nodes` and `GET /api/devices` entries gain `name`
   and `hostname`, each a string or `null`. `POST /api/nodes/{id}/name`
   with exactly `{"name": <string or null>}` from any active device
   stores a name of 1 to 64 characters, trimmed and without control
   characters, or with `null` removes it, and answers the node as listed.
   The link and the grant are left alone.
6. **Where it is changed.** Settings → Nodes and Settings → Devices, in
   the node's details on either page, with the same field: it saves on
   Enter or when focus leaves it, Escape keeps the old name, and an empty
   field goes back to the host name. A name that could not be saved stays
   in the field with the reason and, unless the name itself is not
   allowed, "Try again" below it; its details stay open meanwhile. If the
   field is no longer on screen, the app's general error shows the reason.

## Alternatives considered

- Sending the host name with the pairing request: not chosen. The name
  would show before approval, but the request also goes out with a link
  that turns out to be invalid, and older engines refuse the unknown
  field.
- Sending it as a header of the upgrade request: not chosen. Older
  engines would ignore it, but it would leave the computer before the
  engine accepted the link.
- Storing the host name as the name once, at the first connection: not
  chosen. A computer renamed later would keep its old name, and a name the
  user chose could not be told from a reported one.
- A `CROFFLE_NODE_NAME` variable on the node: not chosen. A second place
  to set the name would need a rule for which one wins.
- Only the first label of the host name, without `.local` or a domain: not
  chosen. The request was for the hostname, and two computers in different
  domains would look alike.

## Consequences

- Every active device sees the host names of all nodes, like the
  addresses of 0042. They are kept in clear in PostgreSQL and its backups
  until the node is revoked.
- A node cannot opt out of reporting its host name. A name set in the app
  hides it in lists but does not stop the report.
- Two computers with the same host name look alike until one is renamed;
  the number tells them apart.
- On macOS the host name can change with the network or Bonjour; an
  unnamed node follows it at its next connection.
- The AI agent's `/nodes` still answers numbers only, so a bot does not
  know a node by its name.
- Not run on a real Mac or on Windows.

## Open questions

- Whether this ADR is accepted.
- Whether the agent should see node names, which would send host names to
  the AI provider.
- Whether a node should be able to withhold its host name.
