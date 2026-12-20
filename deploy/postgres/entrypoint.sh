#!/bin/sh
# Entrypoint of the croffle PostgreSQL image (deploy/postgres.Dockerfile).
# Starts the server through the official entrypoint, unchanged, then, once
# the real server accepts connections, enables pgvector in the croffle
# database as the bootstrap superuser through the socket inside the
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

if running; then
	# The password is passed in the environment, never on argv.
	if PGPASSWORD=$POSTGRES_PASSWORD PGOPTIONS='-c client_min_messages=warning' \
		psql --no-psqlrc --quiet --set=ON_ERROR_STOP=1 \
		--username="$POSTGRES_USER" --dbname=croffle \
		--command='CREATE EXTENSION IF NOT EXISTS vector WITH SCHEMA public' \
		--command='ALTER EXTENSION vector UPDATE'; then
		echo 'croffle: pgvector enabled in database croffle'
	else
		# For example a downgraded image: ALTER EXTENSION never downgrades.
		echo 'croffle: could not enable or update pgvector in database croffle; semantic search may be unavailable' >&2
	fi
fi

# wait returns early when a trapped signal arrives; keep waiting until the
# server has exited, then exit with its status.
while :; do
	wait "$server"
	status=$?
	running || exit "$status"
done
