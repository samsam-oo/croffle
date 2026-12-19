#!/usr/bin/env bash
# Root quality runner: runs every required gate from docs/quality.md for the
# Rust workspace (engine, node, proto), the protobuf schema, and the web UI,
# and stops with a non-zero exit status at the first failing gate.
#
# Rust tests get a real, throwaway PostgreSQL cluster: it listens only on a
# Unix socket inside a fresh private temporary directory (no TCP), and is
# stopped and deleted when this script exits. PostgreSQL binaries are looked
# up in this order: $PG_BINDIR, `pg_config --bindir`, `initdb` on PATH, the
# newest /usr/lib/postgresql/*/bin. Nothing is installed by this script.
set -euo pipefail

repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd -- "$repo_root"

# Only the Rust test step receives a database URL. Clear inherited libpq
# settings so neither the cluster nor any client is redirected elsewhere.
unset DATABASE_URL
for var in "${!PG@}"; do
  if [[ $var != PG_BINDIR ]]; then
    unset "$var"
  fi
done

readonly pg_user=croffle
readonly pg_database=croffle_test
readonly pg_port=5432
pg_bin=""
pg_tmp=""

cleanup() {
  local status=$?
  [[ -n $pg_tmp ]] || exit "$status"
  if ((status != 0)) && [[ -s $pg_tmp/postgres.log ]]; then
    printf '\n--- last PostgreSQL log lines ---\n' >&2
    tail -n 40 -- "$pg_tmp/postgres.log" >&2
  fi
  # Never delete the data directory of a server that may still be running.
  if [[ -f $pg_tmp/data/postmaster.pid ]] &&
    ! "$pg_bin/pg_ctl" --pgdata="$pg_tmp/data" --mode=fast --wait --silent stop; then
    printf 'quality: could not stop the test PostgreSQL server; left %s in place\n' "$pg_tmp" >&2
    exit 1
  fi
  rm -rf -- "$pg_tmp"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

fail() {
  printf 'quality: %s\n' "$*" >&2
  exit 1
}

passed=()
step() {
  local name=$1
  shift
  local started=$SECONDS
  printf '\n==> %s\n    $ %s\n' "$name" "$*"
  "$@"
  passed+=("$name ($((SECONDS - started))s)")
}

find_pg_bindir() {
  local dir="" candidates=()
  if [[ -n ${PG_BINDIR:-} ]]; then
    dir=$PG_BINDIR
  elif command -v pg_config >/dev/null 2>&1 && [[ -x $(pg_config --bindir)/initdb ]]; then
    dir=$(pg_config --bindir)
  elif command -v initdb >/dev/null 2>&1; then
    dir=$(dirname -- "$(command -v initdb)")
  else
    shopt -s nullglob
    candidates=(/usr/lib/postgresql/*/bin)
    shopt -u nullglob
    if ((${#candidates[@]} > 0)); then
      dir=$(printf '%s\n' "${candidates[@]}" | sort -V | tail -n 1)
    fi
  fi
  [[ -n $dir ]] || fail "PostgreSQL server binaries not found; set PG_BINDIR to the directory containing initdb and pg_ctl"
  local tool
  for tool in initdb pg_ctl createdb; do
    [[ -x $dir/$tool ]] || fail "$dir/$tool is missing or not executable (PG_BINDIR must contain initdb, pg_ctl, createdb)"
  done
  printf '%s\n' "$dir"
}

start_postgres() {
  ((EUID != 0)) || fail "PostgreSQL refuses to run as root; run the quality gate as an unprivileged user"
  pg_bin=$(find_pg_bindir)
  printf '    using %s (%s)\n' "$pg_bin" "$("$pg_bin/initdb" --version)"

  pg_tmp=$(mktemp -d "${TMPDIR:-/tmp}/croffle-pg.XXXXXX")
  chmod 700 -- "$pg_tmp"
  local data=$pg_tmp/data socket_dir=$pg_tmp/socket
  # The path is embedded in postgresql.conf and DATABASE_URL, and Unix socket
  # paths are limited to about 107 bytes.
  [[ $socket_dir =~ ^[A-Za-z0-9._/-]+$ ]] || fail "temporary path '$socket_dir' contains unsupported characters; set TMPDIR"
  ((${#socket_dir} + 16 < 104)) || fail "temporary path '$socket_dir' is too long for a Unix socket; set a shorter TMPDIR"
  mkdir -m 700 -- "$socket_dir"

  "$pg_bin/initdb" --pgdata="$data" --username="$pg_user" --auth=trust \
    --encoding=UTF8 --locale=C --no-sync >"$pg_tmp/initdb.log" 2>&1 ||
    {
      cat -- "$pg_tmp/initdb.log" >&2
      fail "initdb failed"
    }
  # Trust auth is safe here: no TCP listener, and the socket lives in a
  # directory only the current user can enter.
  cat >>"$data/postgresql.conf" <<EOF

# croffle quality runner: throwaway local test cluster
listen_addresses = ''
port = $pg_port
unix_socket_directories = '$socket_dir'
unix_socket_permissions = 0700
fsync = off
synchronous_commit = off
full_page_writes = off
EOF
  "$pg_bin/pg_ctl" --pgdata="$data" --log="$pg_tmp/postgres.log" --wait --timeout=60 --silent start ||
    fail "PostgreSQL did not start"
  "$pg_bin/createdb" --host="$socket_dir" --port="$pg_port" --username="$pg_user" "$pg_database"

  test_database_url="postgres://$pg_user@localhost:$pg_port/$pg_database?host=$socket_dir"
}

rust_tests() {
  start_postgres
  DATABASE_URL=$test_database_url cargo test --workspace --locked
}

web() {
  pnpm --dir web "$@"
}

step "install web dependencies (frozen lockfile)" pnpm install --frozen-lockfile

step "rust: format check" cargo fmt --all --check
step "web: format check" web run format:check
step "proto: format check" web exec buf format --diff --exit-code ../proto

step "rust: lint (clippy, warnings denied)" cargo clippy --workspace --all-targets --locked -- -D warnings
step "proto: lint" web exec buf lint ../proto
step "web: lint (incl. design-system rules)" web run lint

step "rust: type check" cargo check --workspace --all-targets --locked
step "web: type check" web run typecheck

step "rust: tests (ephemeral PostgreSQL)" rust_tests
step "web: tests (incl. design rule tests)" web run test

step "rust: release build" cargo build --workspace --release --locked
step "web: build" web run build

printf '\nAll quality gates passed:\n'
printf '  - %s\n' "${passed[@]}"
