#!/bin/sh
# Existing stock PostgreSQL 18 volumes only. Back up the cluster first. Stop
# the engine, leave postgres running, and use the same project and overlays:
#   docker compose --env-file .env -f deploy/compose.yaml exec -T postgres sh \
#     < deploy/postgres/upgrade-members.sh
# For pnpm dev, substitute -p croffle-hot --env-file .env.hot -f deploy/compose.dev.yaml.
# Start the engine normally after success. Safe to repeat after interruption.
set -eu

refuse() {
	echo "croffle: not a stock deployment ($1); review member database access manually" >&2
	exit 1
}

: "${PGDATA:?}" "${POSTGRES_PASSWORD:?}"
[ "${POSTGRES_USER:-}" = postgres ] && [ "${POSTGRES_DB:-}" = postgres ] &&
	[ "$(id -un)" = postgres ] || refuse 'bootstrap user or database'

# Compare bytes, not just effective rules: never replace a customized file,
# follow a symlink or write a partial file where postgres might read it.
hba=$PGDATA/pg_hba.conf
[ -f "$hba" ] && [ ! -L "$hba" ] || refuse pg_hba.conf
next=$(mktemp "$PGDATA/.pg_hba.XXXXXX")
trap 'rm -f "$next"' EXIT
cat >"$next" <<'EOF'
# TYPE  DATABASE  USER            ADDRESS  METHOD
local   all       postgres           scram-sha-256
host    croffle   croffle_engine  samenet  scram-sha-256
EOF
replace=false
if cmp -s "$next" "$hba"; then
	replace=true
fi
cat >>"$next" <<'EOF'
host    /^croffle_user_[0-9a-f]{32}$    croffle_engine    samenet    scram-sha-256
EOF
if ! "$replace" && ! cmp -s "$next" "$hba"; then
	refuse pg_hba.conf
fi

admin() {
	PGPASSWORD=$POSTGRES_PASSWORD PGOPTIONS='-c search_path=pg_catalog' \
		psql --no-psqlrc --no-password --quiet --tuples-only --no-align \
		--host=/var/run/postgresql --port=5432 --username=postgres --dbname=postgres \
		--set=ON_ERROR_STOP=1
}

# Do not grant a cluster-wide privilege on a shared server, to an inherited
# role, or when the running server would load a different authentication file.
stock=$(admin <<'SQL'
\getenv data PGDATA
SELECT current_setting('server_version_num')::int / 10000 = 18
   AND current_setting('data_directory') = :'data'
   AND current_setting('hba_file') = :'data' || '/pg_hba.conf'
   AND r.rolcanlogin AND r.rolinherit AND NOT r.rolsuper AND NOT r.rolcreaterole
   AND NOT r.rolreplication AND NOT r.rolbypassrls AND r.rolconfig IS NULL
   AND r.rolconnlimit = -1 AND r.rolvaliduntil IS NULL
   AND NOT EXISTS (SELECT FROM pg_auth_members WHERE roleid = r.oid OR member = r.oid)
   AND NOT EXISTS (SELECT FROM pg_roles WHERE rolname !~ '^pg_' AND rolname NOT IN ('postgres', 'croffle_engine'))
   AND NOT has_database_privilege(r.oid, 'postgres', 'CONNECT,TEMPORARY')
   AND EXISTS (
       SELECT FROM pg_database WHERE datname = 'croffle' AND datdba = r.oid
         AND datallowconn AND NOT datistemplate
         AND datacl = ARRAY[makeaclitem(r.oid, r.oid, 'CREATE,CONNECT,TEMPORARY', false)]
   )
   AND NOT EXISTS (
       SELECT FROM pg_database WHERE datname NOT IN ('postgres', 'template0', 'template1', 'croffle')
         AND (datname !~ '^croffle_user_[0-9a-f]{32}$' OR datdba <> r.oid OR NOT r.rolcreatedb)
   )
FROM pg_roles r WHERE r.rolname = 'croffle_engine';
SQL
)
[ "$stock" = t ] || refuse 'cluster, engine role or database ownership'

if "$replace"; then
	mv "$next" "$hba"
fi
# Parse the on-disk rules before granting anything. Reload even on a repeat:
# a previous run may have stopped just after the atomic rename.
admin <<'SQL'
DO $$
BEGIN
    IF EXISTS (SELECT FROM pg_hba_file_rules WHERE error IS NOT NULL) THEN
        RAISE EXCEPTION 'invalid pg_hba.conf';
    END IF;
    IF NOT (SELECT rolcreatedb FROM pg_roles WHERE rolname = 'croffle_engine') THEN
        ALTER ROLE croffle_engine CREATEDB;
    END IF;
    IF NOT pg_reload_conf() THEN
        RAISE EXCEPTION 'could not reload pg_hba.conf';
    END IF;
END
$$;
SQL
echo 'croffle: member database access configured; PostgreSQL reload requested'
