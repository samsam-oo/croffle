#!/bin/sh
# Runs once, when the postgres container starts with an empty data volume.
# Must stay executable (git mode 100755): the image executes it instead of
# sourcing it, so `set -eu` does not leak into the entrypoint.
# The migration login owns the shared database; runtime is a non-owner login.
# Runtime reaches only the shared database; the owner can read legacy imports.
# The superuser may connect only through the socket inside the container.
set -eu

: "${POSTGRES_USER:?}"
: "${CROFFLE_DB_PASSWORD:?CROFFLE_DB_PASSWORD is required}"
CROFFLE_RUNTIME_PASSWORD=${CROFFLE_RUNTIME_PASSWORD:-$CROFFLE_DB_PASSWORD}
export CROFFLE_RUNTIME_PASSWORD

# Written before any role exists. The temporary init server keeps the rules it
# started with; the real server loads these when it starts after init.
cat >"$PGDATA/pg_hba.conf" <<EOF
# TYPE  DATABASE  USER            ADDRESS  METHOD
local   all       $POSTGRES_USER           scram-sha-256
host    croffle   croffle_engine,croffle_runtime  samenet  scram-sha-256
# Legacy import sources only; no new member databases are created.
host    /^croffle_user_[0-9a-f]{32}$    croffle_engine    samenet    scram-sha-256
EOF

# The password is read from the environment inside psql, never put on argv.
psql --no-psqlrc --set=ON_ERROR_STOP=1 \
	--username="$POSTGRES_USER" --dbname="$POSTGRES_DB" <<'SQL'
\getenv engine_password CROFFLE_DB_PASSWORD
\getenv runtime_password CROFFLE_RUNTIME_PASSWORD
CREATE ROLE croffle_engine WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
	NOREPLICATION NOBYPASSRLS PASSWORD :'engine_password';
CREATE ROLE croffle_runtime WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
	NOREPLICATION NOBYPASSRLS PASSWORD :'runtime_password';
CREATE DATABASE croffle OWNER croffle_engine;
REVOKE ALL ON DATABASE croffle FROM PUBLIC;
GRANT CONNECT ON DATABASE croffle TO croffle_runtime;
REVOKE CONNECT, TEMPORARY ON DATABASE postgres FROM PUBLIC;
SQL
