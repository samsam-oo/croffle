# 0077 — One engine secret key, generated when none is set

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Direction: on 2026-12-22 the owner approved implementing the following:
  one secret key used only by the engine, `CROFFLE_SECRET_KEY`, with a key
  derived from it per purpose; safe generation of that key when none is
  set, kept outside the `ai-profiles` volume; keeping what is already
  encrypted; and removing `CROFFLE_MCP_OAUTH_KEY` without an alias. The
  database passwords and the proxy key stay separate secrets.
- Drafted for this change and not separately approved by the owner: the
  paths and modes, the derivation, the file format, the startup checks,
  and the wording below.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Supersedes, in part:
  - [0012](0012-security-principles.md), only as an exception: this one
    generated key may be kept in a plain file on the engine's own disk,
    apart from the data it encrypts. Everything else there stands, and a
    key supplied from outside the disk stays possible and preferred.
  - [0068](0068-oauth-sign-in-for-mcp-servers.md) item 2 (the key's name,
    who creates it, and an engine that starts without it) and, in item 6,
    the key that encrypts the files. What items 5, 9, and 12 say about a
    missing key follows from item 2.
  - [0070](0070-optional-integration-providers.md) item 10, for the key
    variable and an engine without it, and the remark in its item 6 that
    the operator sets up a sealing key.
- The texts of these ADRs are not rewritten beyond a note.
- Used by: [0076](0076-channel-connections-owned-by-one-bot.md) item 10
  (proposed), whose channel secrets take a purpose key of their own, and
  [0107](0107-phone-notifications-without-an-account.md) (proposed), the
  same for the send tokens of phone notifications. As with the others, a
  damaged file of these stops the start while the database names it.
- Used by [0127](0127-notifications-on-mac-iphone-and-web.md) (proposed)
  for sealed browser subscriptions and a separate derivation for the
  engine's Web Push signing identity.
- Used by [0130](0130-notification-previews-and-opening-the-chat.md)
  (proposed) to seal an Apple preview key with its send token.
- Used by [0159](0159-independent-accounts.md) (proposed) to derive
  credentials for rooms hosted by other engines. The engine secret key
  itself is never shared with a host.
- Builds on: [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  (no secret in PostgreSQL), which stays as it is.
- Note: for API keys and channel secrets, the rule that item 9 repeats is
  replaced by [0084](0084-integration-and-channel-credentials-over-http.md)
  (proposed). For signing in to MCP servers it stands.

## Context

The engine encrypts OAuth sign-ins to MCP servers
([0068](0068-oauth-sign-in-for-mcp-servers.md)) and integration API keys
([0070](0070-optional-integration-providers.md)) in files on the
`ai-profiles` volume. The key was the optional `CROFFLE_MCP_OAUTH_KEY`,
which the operator had to create first.

- The name no longer fits: the key also protects integration keys, and
  the channel connections of
  [0076](0076-channel-connections-owned-by-one-bot.md) add tokens, signing
  secrets, and outgoing URLs.
- Someone who only wants to connect an app in Settings had to run a
  command, edit `.env`, and restart the engine first.
- A missing or mistyped key only turned features off, so a mistake looked
  like a feature that does not exist.
- [0012](0012-security-principles.md) wants the key from outside the disk
  and never in a plain file. A key that the engine creates by itself
  cannot meet that: it has to survive a restart, so it has to be stored.

## Decision

1. **One key, for the engine only.** `CROFFLE_SECRET_KEY` is 64
   hexadecimal characters (32 bytes). Only the engine gets it: not Caddy,
   PostgreSQL, a node, a CLI, the model, or the app. It is never logged,
   put into an event, or stored in PostgreSQL.

2. **Set by the operator, or generated.** A value in the environment
   always wins, and the engine never writes it to disk. Unset and empty
   mean the same, since Compose passes an unset variable as empty. The
   engine then uses its key file and, if there is none, creates one from
   the operating system's random source. It creates none when PostgreSQL
   already names encrypted data: a new key could not open that data, so
   the engine asks for the old one instead (item 5).

3. **Where the generated key is.** In a directory beside the AI home, with
   the AI home's name and `.secrets` appended:

   | Setup | AI home | Key file |
   |---|---|---|
   | Compose stack | `/var/lib/croffle/ai` (volume `ai-profiles`) | `/var/lib/croffle/ai.secrets/engine.key` (volume `engine-secrets`) |
   | `pnpm dev`, in the container | `/ai` | `/ai.secrets/engine.key` |

   The directory is `0700`. The file is `0600` and holds exactly the 64
   characters. It is never put on the `ai-profiles` volume, so a copy or
   backup of that volume alone does not contain it.

4. **A key per purpose.** The engine does not encrypt with
   `CROFFLE_SECRET_KEY` itself. For each kind of data it derives a key
   with HKDF-SHA256, using the salt `croffle.engine.secrets.v2` and, as
   info, the domain that already leads that kind's associated data. After
   startup only the derived keys stay in memory. There are three kinds:
   MCP OAuth sign-ins (`mcp-oauth/`), integration API keys
   (`integrations/`), and the secrets of channel connections
   (`channels/`). A new kind takes a domain of its own, not a new variable.

5. **Startup fails closed.** After the database migrations and before
   serving, the engine loads the key once. It does not start, and says why
   without any value, when

   - the configured or the stored key is not valid,
   - there is no key but PostgreSQL names encrypted entries of any kind,
   - the key does not open a file that PostgreSQL names, also when that
     sign-in already waits for a reconnect, or
   - converting old files (item 6) fails.

   A missing file is not such a case. With a valid key it is treated as
   before, and only that entry has to be signed in or entered again. This
   is also the way out when one file is damaged beyond repair: the operator
   moves that file away with the engine stopped.

6. **Existing data is kept.** Files written under `CROFFLE_MCP_OAUTH_KEY`
   (version 1) are encrypted with AES-256-GCM directly under that key. At
   startup the engine encrypts each one PostgreSQL names again as version 2:
   the same algorithm, associated data, and generation, with the derived
   key and a new random nonce. A run that was cut off continues at the
   next start, since both versions may be present. Only startup reads
   version 1.

7. **The old name is gone.** `CROFFLE_MCP_OAUTH_KEY` is not read, not even
   as a fallback. An operator who set it renames it to
   `CROFFLE_SECRET_KEY` with exactly the same value before starting the
   new version. It is the same key under a new name, not a second one.

8. **Not merged.** `POSTGRES_PASSWORD`, `CROFFLE_DB_PASSWORD`,
   `CROFFLE_PROXY_KEY`, device and node keys, and the channel tokens that
   [0019](0019-m5-channels-hosted-push-and-telemetry.md) takes from the
   environment stay what they are, and none is derived from this key. The
   CLIs' own login files stay unencrypted
   ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)).

9. **Where secrets may be entered does not change.** Having a key does not
   relax [0068](0068-oauth-sign-in-for-mcp-servers.md) item 3: signing in
   to an MCP server and entering an API key or channel secret still need
   `https`, or `localhost` or a loopback address. What needs a web browser
   instead of the desktop app still does.

## Alternatives considered

- Keeping the key mandatory and operator-made: not chosen; it keeps 0012
  whole, but nobody can connect an app without preparing the server first.
- Storing the generated key on the `ai-profiles` volume: not chosen; every
  copy of that volume would carry the key to its own contents.
- Storing it in PostgreSQL: not chosen; no secret goes there
  ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)).
- Reading the old variable as a fallback: not chosen by the owner; two
  names for one key would stay forever.
- Creating a new key whenever none is found: not chosen; losing the key
  volume would silently make all encrypted data useless.
- Deriving the database passwords or the proxy key from it as well: not
  chosen; Caddy and PostgreSQL would then hold values tied to the engine's
  key.
- A variable per purpose: not chosen; derivation separates the purposes
  without giving the operator more to keep.

## Consequences

- A new installation has no key to prepare for MCP sign-ins,
  integrations, and channel connections.
- **A generated key protects less than one from outside.** It protects a
  copy of the `ai-profiles` volume or of the database. It does not protect
  against someone who has the whole disk, a full host or VM backup, both
  volumes, or root on the host. Setting `CROFFLE_SECRET_KEY` from a secret
  manager avoids storing it with the data; a `.env` file on the same disk
  does not.
- The key needs a backup of its own, apart from backups of the data. A
  data backup without the key cannot be opened, and one stored with it is
  not protected by it.
- Losing the key loses every MCP sign-in, integration API key, and channel
  secret at once, and the engine does not start until the operator acts.
  The AI logins, chats, and documents are not encrypted with it.
- **There is no way back without a backup.** An older engine cannot read
  version 2 files. Going back needs the `ai-profiles` volume and the
  database as they were before the upgrade, and the old variable name with
  the same value.
- Older engines on the same database or AI home must be stopped before the
  upgrade; they would write files in the old format.
- A mistyped key, or one damaged file, now stops the whole engine, not one
  feature. Settings cannot help then, so the operator needs the steps in
  [security.md](../security.md#if-the-engine-does-not-start-because-of-the-key).
- There is still no rotation: another key is refused while files under the
  old one are in use.

## Open questions

- Whether this ADR is accepted, and whether the drafted details stay.
- Rotating the key without signing in and entering API keys again.
- Whether the CLIs' login files should be protected too; this ADR leaves
  the open question of [0012](0012-security-principles.md) as it is.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
