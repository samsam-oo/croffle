#!/bin/sh
# Run from the repository root with postgres:18-alpine cached locally.
# No Compose project, host network, published ports or existing data volumes.
set -eu
exec docker run --rm -i --pull=never --network=none --user postgres \
	--mount "type=bind,src=$PWD/deploy/postgres,dst=/checks,readonly" \
	--entrypoint sh postgres:18-alpine -eu <<'TEST'
export POSTGRES_USER=postgres POSTGRES_DB=postgres
PGDATA=$(mktemp -d)
POSTGRES_PASSWORD=$(head -c 32 /dev/urandom | base64)
CROFFLE_DB_PASSWORD=$(head -c 32 /dev/urandom | base64)
export PGDATA POSTGRES_PASSWORD CROFFLE_DB_PASSWORD
initdb --auth-local=trust --auth-host=scram-sha-256 --pwfile=/dev/stdin <<EOF
$POSTGRES_PASSWORD
EOF
pg_ctl -w -l /tmp/server.log -o '-h 127.0.0.1' start
trap 'pg_ctl -m fast -w stop' EXIT
sh /checks/initdb/10-croffle-engine-role.sh
pg_ctl -w -l /tmp/server.log restart

admin() {
	PGPASSWORD=$POSTGRES_PASSWORD psql -XwqAt -v ON_ERROR_STOP=1 -U postgres -d postgres -c "$1"
}
engine() {
	PGPASSWORD=$CROFFLE_DB_PASSWORD psql -XwqAt -v ON_ERROR_STOP=1 -h 127.0.0.1 -U croffle_engine -d "$1" -c "$2"
}
refused() {
	if "$@" 2>/dev/null; then
		echo 'expected access to be refused' >&2
		exit 1
	fi
}

# Fresh install. Downgrade only the two settings changed by the upgrade,
# leaving a real table behind to check that existing data survives.
engine croffle 'CREATE TABLE saved AS SELECT 42 AS answer'
[ "$(admin "SELECT rolcreatedb FROM pg_roles WHERE rolname='croffle_engine'")" = t ]
cp "$PGDATA/pg_hba.conf" /tmp/fresh
admin 'ALTER ROLE croffle_engine NOCREATEDB'
cat > /tmp/old <<'EOF'
# TYPE  DATABASE  USER            ADDRESS  METHOD
local   all       postgres           scram-sha-256
host    croffle   croffle_engine  samenet  scram-sha-256
EOF
cp /tmp/old "$PGDATA/pg_hba.conf"
pg_ctl -w -l /tmp/server.log restart

# A custom authentication policy or extra privilege must block both changes.
echo '# operator change' >> "$PGDATA/pg_hba.conf"
cp "$PGDATA/pg_hba.conf" /tmp/custom
refused sh /checks/upgrade-members.sh
cmp /tmp/custom "$PGDATA/pg_hba.conf"
[ "$(admin "SELECT rolcreatedb FROM pg_roles WHERE rolname='croffle_engine'")" = f ]
cp /tmp/old "$PGDATA/pg_hba.conf"
admin 'ALTER ROLE croffle_engine CREATEROLE'
refused sh /checks/upgrade-members.sh
cmp /tmp/old "$PGDATA/pg_hba.conf"
admin 'ALTER ROLE croffle_engine NOCREATEROLE'

sh /checks/upgrade-members.sh
cmp /tmp/fresh "$PGDATA/pg_hba.conf"
[ "$(engine croffle 'SELECT answer FROM saved')" = 42 ]
member=croffle_user_0123456789abcdef0123456789abcdef
engine croffle "CREATE DATABASE $member"
engine "$member" 'CREATE TABLE private_data (id int)'
sh /checks/upgrade-members.sh
engine "$member" 'INSERT INTO private_data VALUES (1)'
refused engine croffle 'CREATE ROLE other'
PGPASSWORD=$POSTGRES_PASSWORD refused psql -Xw -h 127.0.0.1 -U postgres -d croffle -c 'SELECT 1'
# Ensure denials are due to authentication rules rather than missing DBs.
for other in "${member}0" "${member%?}" "${member%?}g" "${member%?}F" "x$member"; do
	engine croffle "CREATE DATABASE \"$other\""
	refused engine "$other" 'SELECT 1'
done
TEST
