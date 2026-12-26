#!/bin/sh
# Entrypoint of the croffle PostgreSQL image (deploy/postgres.Dockerfile).
# Starts the server through the official entrypoint, unchanged, then, once
# the real server accepts connections, enables pgvector for each workspace
# as the bootstrap superuser through the socket inside the
# container. It runs on every start, so a data volume created before
# pgvector was added gets the extension too, and ALTER EXTENSION brings its
# SQL objects up to the installed library after an image update. The engine
# connects as croffle_engine, which is no superuser and can do neither.
# A failure is logged and leaves the server running: semantic search then
# reports itself unavailable, and everything else keeps working.
set -u

: "${POSTGRES_USER:?}"
: "${POSTGRES_PASSWORD:?}"

docker-entrypoint.sh "$@" &
server=$!
# The image stops with SIGINT (fast shutdown); pass every stop signal on.
trap 'kill -INT "$server" 2>/dev/null' INT
trap 'kill -TERM "$server" 2>/dev/null' TERM
trap 'kill -QUIT "$server" 2>/dev/null' QUIT

# True while the server process exists and has not exited (a zombie still
# answers kill -0).
running() {
	state=$(sed -n 's/.*) \(.\).*/\1/p' "/proc/$server/stat" 2>/dev/null)
	[ -n "$state" ] && [ "$state" != Z ]
}

# Only the real server listens on TCP; the temporary server of the
# first-start initialization uses the socket only.
until pg_isready --quiet --host=127.0.0.1 --port=5432 \
	--dbname=croffle --username=croffle_engine; do
	running || break
	sleep 1
done

admin() {
	# The password is passed in the environment, never on argv.
	PGPASSWORD=$POSTGRES_PASSWORD PGOPTIONS='-c client_min_messages=warning -c search_path=pg_catalog' \
		psql --no-psqlrc --no-password --quiet --set=ON_ERROR_STOP=1 \
		--username="$POSTGRES_USER" "$@"
}

enable_vector() {
	if ! admin --dbname="$1" \
		--command='CREATE EXTENSION IF NOT EXISTS vector WITH SCHEMA public' \
		--command='ALTER EXTENSION vector UPDATE'; then
		# For example a downgraded image: ALTER EXTENSION never downgrades.
		echo 'croffle: could not enable or update pgvector; semantic search may be unavailable' >&2
	fi
}

if running; then
	# New member databases copy template1. Existing ones need their own
	# update; do not connect to a database still being provisioned.
	enable_vector template1
	enable_vector croffle
	if members=$(admin --dbname=postgres --tuples-only --no-align <<'SQL'
SELECT datname FROM pg_database
WHERE datname ~ '^croffle_user_[0-9a-f]{32}$'
  AND datdba = 'croffle_engine'::regrole AND datallowconn AND NOT datistemplate;
SQL
	); then
		# The anchored pattern admits neither whitespace nor shell metacharacters.
		for member in $members; do
			enable_vector "$member"
		done
	else
		echo 'croffle: could not list member databases; semantic search may be unavailable' >&2
	fi
fi

# wait returns early when a trapped signal arrives; keep waiting until the
# server has exited, then exit with its status.
while :; do
	wait "$server"
	status=$?
	running || exit "$status"
done
