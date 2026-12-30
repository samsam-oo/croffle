#!/bin/sh
# Role provisioning checks, including the legacy filename's member boundary.
# Run from the repository root with postgres:18-alpine cached locally.
# No Compose project, host network, published ports or existing data volumes.
set -eu
exec docker run --rm -i --pull=never --network=none --user postgres \
	--mount "type=bind,src=$PWD/deploy/postgres,dst=/checks,readonly" \
	--entrypoint sh postgres:18-alpine -eu <<'TEST'
export POSTGRES_USER=postgres POSTGRES_DB=postgres
POSTGRES_PASSWORD=$(head -c 32 /dev/urandom | base64)
CROFFLE_DB_PASSWORD=$(head -c 32 /dev/urandom | base64)
export POSTGRES_PASSWORD CROFFLE_DB_PASSWORD

admin() {
	PGPASSWORD=$POSTGRES_PASSWORD psql -XwqAt -v ON_ERROR_STOP=1 -U postgres -d postgres -c "$1"
}
engine() {
	PGPASSWORD=$CROFFLE_DB_PASSWORD psql -XwqAt -v ON_ERROR_STOP=1 -h 127.0.0.1 -U croffle_engine -d croffle -c "$1"
}
runtime() {
	PGPASSWORD=${CROFFLE_RUNTIME_PASSWORD:-$CROFFLE_DB_PASSWORD} psql -XwqAt -v ON_ERROR_STOP=1 -h 127.0.0.1 -U croffle_runtime -d croffle -c "$1"
}
refused() {
	if "$@" 2>/dev/null; then
		echo 'expected access to be refused' >&2
		exit 1
	fi
}

# Both supported fresh-install credential choices exercise the real init script.
for credentials in shared independent; do
	if [ "$credentials" = independent ]; then
		CROFFLE_RUNTIME_PASSWORD=$(head -c 32 /dev/urandom | base64)
		export CROFFLE_RUNTIME_PASSWORD
	else
		unset CROFFLE_RUNTIME_PASSWORD
	fi
	PGDATA=$(mktemp -d)
	export PGDATA
	initdb --auth-local=trust --auth-host=scram-sha-256 --pwfile=/dev/stdin <<EOF
$POSTGRES_PASSWORD
EOF
	pg_ctl -w -l "$PGDATA/server.log" -o '-h 127.0.0.1' start
	trap 'pg_ctl -m fast -w stop' EXIT
	sh /checks/initdb/10-croffle-engine-role.sh
	pg_ctl -w -l "$PGDATA/server.log" restart

	[ "$(admin "SELECT count(*) FROM pg_roles WHERE rolname IN ('croffle_engine','croffle_runtime') AND rolcanlogin AND NOT rolcreatedb AND NOT rolsuper AND NOT rolcreaterole AND NOT rolreplication AND NOT rolbypassrls")" = 2 ]
	[ "$(admin "SELECT NOT pg_has_role('croffle_runtime','croffle_engine','MEMBER')")" = t ]
	PGPASSWORD=$CROFFLE_DB_PASSWORD refused psql -Xw -U croffle_engine -d croffle -c 'SELECT 1'
	PGPASSWORD=$POSTGRES_PASSWORD refused psql -Xw -h 127.0.0.1 -U postgres -d croffle -c 'SELECT 1'
	refused engine 'CREATE DATABASE unwanted'
	refused engine 'CREATE ROLE unwanted'
	refused runtime 'CREATE SCHEMA unwanted'
	refused runtime 'SET ROLE croffle_engine'
	refused runtime 'CREATE DATABASE unwanted'
	if [ "$credentials" = independent ]; then
		PGPASSWORD=$CROFFLE_DB_PASSWORD refused psql -Xw -h 127.0.0.1 -U croffle_runtime -d croffle -c 'SELECT 1'
		PGPASSWORD=$CROFFLE_RUNTIME_PASSWORD refused psql -Xw -h 127.0.0.1 -U croffle_engine -d croffle -c 'SELECT 1'
	fi

	engine "CREATE SCHEMA croffle;
		REVOKE ALL ON SCHEMA croffle FROM PUBLIC;
		CREATE TABLE croffle.saved (workspace_id text NOT NULL DEFAULT nullif(current_setting('croffle.workspace', true), ''), id int, PRIMARY KEY (workspace_id, id));
		ALTER TABLE croffle.saved ENABLE ROW LEVEL SECURITY;
		ALTER TABLE croffle.saved FORCE ROW LEVEL SECURITY;
		CREATE POLICY workspace ON croffle.saved USING (workspace_id = nullif(current_setting('croffle.workspace', true), '')) WITH CHECK (workspace_id = nullif(current_setting('croffle.workspace', true), ''));
		GRANT USAGE ON SCHEMA croffle TO croffle_runtime;
		GRANT SELECT, INSERT, UPDATE, DELETE ON croffle.saved TO croffle_runtime;
		CREATE VIEW croffle.visible WITH (security_invoker = true) AS SELECT * FROM croffle.saved;
		GRANT SELECT ON croffle.visible TO croffle_runtime;"
	runtime "BEGIN; SET LOCAL croffle.workspace='primary'; INSERT INTO croffle.saved (id) VALUES (42); COMMIT"
	[ "$(runtime 'SELECT count(*) FROM croffle.visible')" = 0 ]
	[ "$(runtime "BEGIN; SET LOCAL croffle.workspace='primary'; SELECT id FROM croffle.visible; COMMIT")" = 42 ]
	[ "$(runtime "BEGIN; SET LOCAL croffle.workspace='0123456789abcdef0123456789abcdef'; SELECT count(*) FROM croffle.visible; COMMIT")" = 0 ]
	refused runtime 'INSERT INTO croffle.saved (id) VALUES (1)'
	refused runtime "BEGIN; SET LOCAL croffle.workspace='primary'; INSERT INTO croffle.saved VALUES ('0123456789abcdef0123456789abcdef', 1); COMMIT"
	refused runtime 'DROP TABLE croffle.saved'
	# Even a real legacy database is not a runtime connection target.
	admin 'CREATE DATABASE croffle_user_0123456789abcdef0123456789abcdef OWNER croffle_engine'
	PGPASSWORD=$CROFFLE_DB_PASSWORD psql -XwqAt -v ON_ERROR_STOP=1 -h 127.0.0.1 -U croffle_engine -d croffle_user_0123456789abcdef0123456789abcdef -c 'SELECT 1'
	PGPASSWORD=${CROFFLE_RUNTIME_PASSWORD:-$CROFFLE_DB_PASSWORD} refused psql -Xw -h 127.0.0.1 -U croffle_runtime -d croffle_user_0123456789abcdef0123456789abcdef -c 'SELECT 1'
	pg_ctl -m fast -w stop
	trap - EXIT
done
TEST
