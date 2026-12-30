# 0373 — Workspace row security in one PostgreSQL database

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner (direction); implementation details drafted
- User direction: replace per-user databases with PostgreSQL row-level
  security, including migration of existing users' data; an explicit operator
  procedure is acceptable.
- Supersedes in part: [0163](0163-local-accounts-and-friends.md), item 1 and
  its database-creation/backup consequences. Account identity, pairing,
  friendship, roles, sharing and transport contracts are unchanged.

## Context

Every additional local account previously required its own database and pool,
cluster-wide `CREATEDB`, migrations on each database, and a backup covering
all databases. One shared database avoids database provisioning and reduces
connection overhead, but a forgotten application filter must not expose
another workspace. Existing object numbers collide between databases; events,
files, hidden and retired records, foreign keys, sequence allocations, saved
profiles and engine keys must survive the change.

The trusted directory lives with the original workspace. Copies of its tables
in legacy member databases are not authorities. Migrations `0171`–`0184` may
arrive alongside this change, so an enumerated table list alone cannot enforce
the boundary.

## Decision

1. Use one `croffle` schema. Every physical croffle table, control tables
   included, has `workspace_id text NOT NULL DEFAULT croffle.workspace()`.
   The function reads `nullif(current_setting('croffle.workspace', true), '')`.
   The original workspace and trusted control directory use `primary`; member
   workspaces use their existing stable 32-character lowercase hexadecimal
   IDs. Scope every primary/unique key, unique index and foreign key by
   workspace. Keep IDs unchanged; the same number can belong to two people.
2. Enable and **force** RLS on every table, with both visibility and write
   checks against the current workspace. Every view is `security_invoker`.
   Missing or empty context reveals no rows and cannot insert a row. The
   original directory alone governs membership and shared local timelines;
   imported member directory copies remain non-authoritative.
3. `DATABASE_URL` remains the migration-owner connection. Serving uses a
   separate non-owner LOGIN `croffle_runtime`, with no superuser, database/role
   creation, replication, RLS bypass, object ownership or membership in other
   roles. Grant only database `CONNECT`, croffle schema `USAGE`, table/view
   DML, sequence usage/select and the required function execution. Production
   administrators preinstall this role; migration `0190` only bootstraps a
   missing role when executed by a superuser in disposable test clusters.
   Neither runtime nor migration owner needs `CREATEDB` to add a member.
4. Runtime connects with the original host, database, TLS and other options,
   replacing the username with `croffle_runtime`. It uses the original password
   unless `CROFFLE_RUNTIME_PASSWORD` supplies an independent one. Fresh Compose
   installs use `CROFFLE_DB_PASSWORD` for both by default; independent passwords
   are recommended. This default is compatibility, **not credential privilege
   separation**: a leaked reused password also authenticates as the owner.
5. The engine's scoped pool wraps each runtime query or explicit transaction in
   a real transaction and sets context with
   `SET LOCAL croffle.workspace`. Commit/rollback discards
   it before reuse. Do not use session-level GUCs, `after_connect` workspace
   state, or a caller-supplied account name as authority. Authentication still
   selects the workspace; workers, events and profile paths stay scoped.
6. Upgrade offline with `croffle-engine migrate-workspaces [--dry-run]`. Discover
   pending provisioned members from the trusted directory. Require the exact
   same-server source name `croffle_user_<USER_ID>`, source owner matching the
   migration login, connection permission and binding comment
   `croffle:<PRIMARY_USER_ID>:<USER_ID>`. Reject missing/mismatched sources,
   unsupported schema/migrations or sequences rather than skip data.
7. Upgrade sources only in rollback-only transactions, copy every physical
   croffle table with workspace scope, validate constraints and table counts,
   and advance destination sequences beyond all imported allocations including
   gaps. Destination migrations, all pending member data and
   `users.workspace_imported` markers commit together. Dry-run rolls them back;
   a failure commits no destination cutover. Existing provisioned members start
   unimported, new members imported. Startup refuses to serve until all
   provisioned members, suspended ones included, are imported. A repeat skips
   completed members without overwriting later activity or needing old sources.
8. Never drop or rewrite source databases, move profile directories or replace
   engine keys. Stop every old engine/writer and back up all databases,
   profiles and keys first. Keep source databases offline after cutover until
   the operator accepts it. Rollback restores the complete pre-upgrade set and
   old matching images; it is not an automatic schema downgrade. Follow the
   [operator procedure](../../README.md#offline-workspace-migration).
9. New migrations must add workspace keys, forced RLS, invoker views and
   explicit runtime grants. Do not rely on default privileges to expose future
   tables before their isolation is installed. Catalog-wide integration tests
   must detect any missing boundary, including parallel groups' new tables.

## Alternatives considered

- Keep separate databases: retains database provisioning, connection and backup
  overhead, and does not meet the requested shared-database direction.
- Add ordinary `WHERE user_id = ...` filters only: one missed filter or join
  leaves no database-enforced workspace boundary.
- Session-scoped workspace settings: a reused connection can retain another
  account's context after success, cancellation or error.
- Serve as owner or `BYPASSRLS`: defeats the intended runtime permission
  boundary. Force RLS is required even though the serving role is non-owner.
- Renumber imported IDs: risks breaking identifiers embedded in events, files,
  documents and external references; composite workspace keys preserve them.
- Online dual-write migration: not implemented; cross-database snapshots and
  reconciliation would need a separate design and verification.

## Consequences

Migration `0190`, scoped database access, account provisioning and the operator
importer implement this direction. The ADR remains proposed; owner direction
is not acceptance of every implementation detail. Verification commands and
operational gaps are recorded in
[quality](../quality.md#workspace-row-security-and-migration); no production
migration or backup/restore rehearsal is claimed here.

There is still one trusted engine process, OS identity and root secret, and
up to 16 local accounts. RLS limits correctly scoped database operations, not
hostile tenants: the engine retains migration authority, and a direct runtime
credential or arbitrary SQL can select another workspace GUC. It is not a
SQL-injection defense, an OS sandbox, or encryption of database content.
Profile volumes and keys remain separate backup assets. A shared database
backup now covers all workspace rows after cutover, but pre-upgrade rollback
requires the original database **and** all old member databases and matching
files/keys. New post-cutover writes are absent from the old databases.

Import is offline only. Locks are an additional guard, not permission to leave
writers running; lock acquisition times out rather than waiting indefinitely.
Unknown/nontransactional migrations, schema mismatches and non-unit/cycling
custom sequences are rejected. There is no automatic merge-back, tenant
export, source deletion or zero-downtime upgrade.

## Open questions

Recovery after loss of every paired device, installation-wide resource quotas
and stronger isolation for less trusted tenants remain open in
[CONTEXT.md](../../CONTEXT.md). A future deployment could separate migration
credentials from the serving process entirely; independent role passwords
alone do not do that. Cross-major PostgreSQL restore and real operational
backup/rollback rehearsals require operator verification.
