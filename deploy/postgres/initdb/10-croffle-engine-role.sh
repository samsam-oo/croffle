#!/bin/sh
# Runs once, when the postgres container starts with an empty data volume.
# Must stay executable (git mode 100755): the image executes it instead of
# sourcing it, so `set -eu` does not leak into the entrypoint.
# The engine owns the primary database and creates a database per member.
# On existing volumes use deploy/postgres/upgrade-members.sh instead.
#   - only those database names admit the engine over the Compose network;
#   - the superuser may connect only through the socket inside the container.
set -eu

: "${POSTGRES_USER:?}"
: "${CROFFLE_DB_PASSWORD:?CROFFLE_DB_PASSWORD is required}"

# Written before any role exists. The temporary init server keeps the rules it
# started with; the real server loads these when it starts after init.
cat >"$PGDATA/pg_hba.conf" <<EOF
# TYPE  DATABASE  USER            ADDRESS  METHOD
local   all       $POSTGRES_USER           scram-sha-256
host    croffle   croffle_engine  samenet  scram-sha-256
host    /^croffle_user_[0-9a-f]{32}$    croffle_engine    samenet    scram-sha-256
EOF

# The password is read from the environment inside psql, never put on argv.
psql --no-psqlrc --set=ON_ERROR_STOP=1 \
	--username="$POSTGRES_USER" --dbname="$POSTGRES_DB" <<'SQL'
\getenv engine_password CROFFLE_DB_PASSWORD
CREATE ROLE croffle_engine WITH LOGIN NOSUPERUSER CREATEDB NOCREATEROLE
	NOREPLICATION NOBYPASSRLS PASSWORD :'engine_password';
CREATE DATABASE croffle OWNER croffle_engine;
REVOKE ALL ON DATABASE croffle FROM PUBLIC;
REVOKE CONNECT, TEMPORARY ON DATABASE postgres FROM PUBLIC;
SQL
