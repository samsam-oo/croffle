#!/usr/bin/env bash
# Run the gates in docs/quality.md in order. Stop at the first failed gate.
# The final gate runs the demo parts in parallel and reports all failures.
#
# Rust tests and the demo share a throwaway PostgreSQL cluster. It uses a
# Unix socket inside a fresh private temporary directory (no TCP), and is
# stopped and deleted when this script exits. PostgreSQL binaries are looked
# up in this order: $PG_BINDIR, `pg_config --bindir`, `initdb` on PATH, the
# newest /usr/lib/postgresql/*/bin. Nothing is installed by this script.
#
# Each part of web/e2e/demo.mjs uses the release binaries and web/dist,
# a fresh database, a clean environment, its own HOME and TMPDIR, and random
# loopback ports. CROFFLE_E2E_JOBS overrides the default of one part per
# core (at least two). Install the Playwright Chromium headless shell for the
# current user (`pnpm --dir web exec playwright install --only-shell
# chromium`); a missing browser fails the gate.
#
# Rust tests run with cargo-nextest, which must be installed (docs/quality.md).
set -euo pipefail

repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd -- "$repo_root"

# Only Rust tests and demo parts receive database URLs. Clear inherited libpq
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
# The major version the Compose stacks run; migration 0032 fails before 17.
readonly pg_min_major=18
pg_bin=""
pg_tmp=""
e2e_tmp=""
current_step=""
rust_log=""

# On GitHub, names the failed gate where no log is needed to read it. Of the
# Rust tests only names and source lines: a panic message can hold anything.
# GitHub shows ten annotations of a step at most.
annotate() {
  [[ ${GITHUB_ACTIONS:-} == true && -n $current_step ]] || return 0
  printf '::error title=Quality gate failed::%s\n' "$current_step"
  [[ -n $rust_log ]] || return 0
  sed -nE \
    -e 's/^ *test ([A-Za-z0-9_:]+)( - should panic)? \.\.\. FAILED$/::error title=Rust test failed::\1/p' \
    -e "s/^ *thread '([A-Za-z0-9_:]+)' .*panicked at ([A-Za-z0-9_.\/-]+:[0-9]+):[0-9]+:\$/::error title=Rust test panicked::\1 at \2/p" \
    -e 's/^error: could not compile `([A-Za-z0-9_-]+)`.*/::error title=Rust build failed::\1/p' \
    -e 's/.*\((signal: [0-9]+, SIG[A-Z]+).*/::error title=Rust process killed::\1/p' \
    -e 's/.*(No space left on device).*/::error title=Rust gate::\1/p' \
    -- "$rust_log" | awk '!seen[$0]++' | head -n 9
}

cleanup() {
  local status=$? pid
  trap '' INT TERM
  if ((status != 0)); then
    annotate || true
  fi
  # Background jobs ignore Ctrl-C. Give them TERM and time to clean up.
  for pid in $(jobs -pr); do
    kill -TERM "$pid" 2>/dev/null || true
  done
  wait
  if [[ -n $rust_log ]]; then
    rm -f -- "$rust_log"
  fi
  if [[ -n $e2e_tmp ]]; then
    rm -rf -- "$e2e_tmp"
  fi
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
  current_step=$name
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
  pg_bin=$(find_pg_bindir) || exit 1
  local version major
  version=$("$pg_bin/initdb" --version) || fail "cannot run initdb"
  printf '    using %s (%s)\n' "$pg_bin" "$version"
  [[ $version =~ \(PostgreSQL\)\ ([0-9]+) ]] || fail "cannot read the PostgreSQL version from '$version'"
  major=${BASH_REMATCH[1]}
  ((major >= pg_min_major)) ||
    fail "PostgreSQL $major in $pg_bin is too old; the tests need $pg_min_major or later (set PG_BINDIR)"

  pg_tmp=$(mktemp -d "${TMPDIR:-/tmp}/croffle-pg.XXXXXX") || exit 1
  chmod 700 -- "$pg_tmp" || exit 1
  local data=$pg_tmp/data socket_dir=$pg_tmp/socket
  # The path is embedded in postgresql.conf and DATABASE_URL, and Unix socket
  # paths are limited to about 107 bytes.
  [[ $socket_dir =~ ^[A-Za-z0-9._/-]+$ ]] || fail "temporary path '$socket_dir' contains unsupported characters; set TMPDIR"
  ((${#socket_dir} + 16 < 104)) || fail "temporary path '$socket_dir' is too long for a Unix socket; set a shorter TMPDIR"
  mkdir -m 700 -- "$socket_dir" || exit 1

  "$pg_bin/initdb" --pgdata="$data" --username="$pg_user" --auth=trust \
    --encoding=UTF8 --locale=C --no-sync >"$pg_tmp/initdb.log" 2>&1 ||
    {
      cat -- "$pg_tmp/initdb.log" >&2
      fail "initdb failed"
    }
  # Trust auth is safe here: no TCP listener, and the socket lives in a
  # directory only the current user can enter.
  # Migration 0190 rewrites every table in one transaction and holds about
  # 3000 locks. Tests that migrate from an empty database run it side by side,
  # one per test slot, which the default of 64 locks per transaction cannot
  # hold (SQLSTATE 53200).
  # Every test runs one or more engines, each with a pool of its own. Together
  # they need more than the default of 100 connections; one refused (SQLSTATE
  # 53300) makes a test of linked servers time out now and then.
  cat >>"$data/postgresql.conf" <<EOF || exit 1

# croffle quality runner: throwaway local test cluster
listen_addresses = ''
port = $pg_port
unix_socket_directories = '$socket_dir'
unix_socket_permissions = 0700
fsync = off
synchronous_commit = off
full_page_writes = off
max_locks_per_transaction = 1024
max_connections = 400
EOF
  "$pg_bin/pg_ctl" --pgdata="$data" --log="$pg_tmp/postgres.log" --wait --timeout=60 --silent start ||
    fail "PostgreSQL did not start"
  "$pg_bin/createdb" --host="$socket_dir" --port="$pg_port" --username="$pg_user" "$pg_database" ||
    fail "could not create $pg_database"

  test_database_url="postgres://$pg_user@localhost:$pg_port/$pg_database?host=$socket_dir"
}

rust_tests() {
  start_postgres
  rust_log=$(mktemp "${TMPDIR:-/tmp}/croffle-rust.XXXXXX")
  DATABASE_URL=$test_database_url cargo nextest run --workspace --locked --no-fail-fast 2>&1 | tee -- "$rust_log"
  # nextest runs no documentation tests.
  DATABASE_URL=$test_database_url cargo test --workspace --locked --doc 2>&1 | tee -a -- "$rust_log"
  rm -f -- "$rust_log"
  rust_log=""
}

web() {
  pnpm --dir web "$@"
}

# Where Playwright keeps browsers for the current user, resolved before the
# demo gets its own HOME.
playwright_browsers() {
  if [[ -n ${PLAYWRIGHT_BROWSERS_PATH:-} ]]; then
    printf '%s\n' "$PLAYWRIGHT_BROWSERS_PATH"
  elif [[ $(uname -s) == Darwin ]]; then
    printf '%s\n' "$HOME/Library/Caches/ms-playwright"
  else
    printf '%s\n' "${XDG_CACHE_HOME:-$HOME/.cache}/ms-playwright"
  fi
}

# The launcher does setup in the foreground and starts one job with &.
run_parallel() {
  local limit=$1 log_dir=$2 launch=$3
  shift 3
  local -A running=() started=()
  local name pid status elapsed failed=()
  while (($# || ${#running[@]})); do
    if (($# && ${#running[@]} < limit)); then
      name=$1
      shift
      started[$name]=$SECONDS
      if "$launch" "$name" >"$log_dir/$name.log" 2>&1; then
        running[$!]=$name
        continue
      fi
      status=1
    else
      # Bash 5.0 has wait -n but not -p. Collect each exit status by PID.
      name=""
      for pid in "${!running[@]}"; do
        if ! kill -0 "$pid" 2>/dev/null; then
          name=${running[$pid]}
          unset 'running[$pid]'
          status=0
          wait "$pid" || status=$?
          break
        fi
      done
      if [[ -z $name ]]; then
        wait -n || true
        continue
      fi
    fi

    elapsed=$((SECONDS - started[$name]))
    if ((status == 0)); then
      printf '\n==> %s passed (%ds)\n' "$name" "$elapsed"
      sed '/axe: no violations/d' "$log_dir/$name.log" || exit 1
    else
      failed+=("$name")
      printf '\n==> %s FAILED (%ds)\n' "$name" "$elapsed" >&2
      cat -- "$log_dir/$name.log" >&2 || exit 1
    fi
  done
  ((${#failed[@]} == 0)) || fail "failed: ${failed[*]}"
}

start_e2e_part() {
  local part=$1 database=croffle_e2e_$1 socket_dir=$pg_tmp/socket
  local home=$e2e_tmp/home-$part tmp=$e2e_tmp/tmp-$part
  mkdir -m 700 -- "$home" "$tmp" || return 1
  "$pg_bin/createdb" --host="$socket_dir" --port="$pg_port" --username="$pg_user" "$database" || return 1
  # Keep terminal signals away from Node and its children during cleanup.
  setsid env -i "${env_vars[@]}" HOME="$home" TMPDIR="$tmp" CROFFLE_E2E_PART="$part" \
    DATABASE_URL="postgres://$pg_user@localhost:$pg_port/$database?host=$socket_dir" \
    node web/e2e/demo.mjs &
}

e2e() {
  local listing parts part browsers jobs=${CROFFLE_E2E_JOBS:-}
  listing=$(node web/e2e/demo.mjs --parts) || fail "could not list demo parts"
  [[ -n $listing ]] || fail "no demo parts listed"
  mapfile -t parts <<<"$listing"
  for part in "${parts[@]}"; do
    [[ $part =~ ^[a-zA-Z0-9_-]+$ ]] || fail "invalid demo part: $part"
  done
  if [[ -z $jobs ]]; then
    jobs=$(nproc) || fail "could not count CPUs"
    ((jobs >= 2)) || jobs=2
  fi
  if [[ ! $jobs =~ ^[1-9][0-9]*$ ]] || ((jobs <= 0)); then
    fail "CROFFLE_E2E_JOBS must be a positive integer"
  fi

  [[ -n $pg_tmp ]] || start_postgres
  browsers=$(playwright_browsers) || exit 1
  [[ -d $browsers ]] ||
    fail "Playwright browsers not found in $browsers; run: pnpm --dir web exec playwright install --only-shell chromium"

  e2e_tmp=$(mktemp -d "${TMPDIR:-/tmp}/croffle-e2e.XXXXXX") || exit 1
  local env_vars=(PATH="$PATH" LANG=C.UTF-8 PLAYWRIGHT_BROWSERS_PATH="$browsers")
  if [[ -n ${CROFFLE_E2E_SCREENSHOTS:-} ]]; then
    env_vars+=(CROFFLE_E2E_SCREENSHOTS="$CROFFLE_E2E_SCREENSHOTS")
  fi
  run_parallel "$jobs" "$e2e_tmp" start_e2e_part "${parts[@]}"
}

cargo nextest --version >/dev/null 2>&1 ||
  fail "cargo-nextest not found; install the version docs/quality.md names"

step "install web dependencies (frozen lockfile)" pnpm install --frozen-lockfile

step "rust: format check" cargo fmt --all --check
step "web: format check" web run format:check
step "proto: format check" web exec buf format --diff --exit-code ../proto

# Clippy runs the same compiler front end as `cargo check`, so this is also the
# Rust type check (ADR 0389).
step "rust: lint and type check (clippy, warnings denied)" cargo clippy --workspace --all-targets --locked -- -D warnings
step "proto: lint" web exec buf lint ../proto
step "web: lint (incl. design-system rules)" web run lint

step "web: type check" web run typecheck

step "rust: tests (ephemeral PostgreSQL)" rust_tests
step "web: tests (incl. design rule tests)" web run test
step "image: offline tests" bash image/tests/run.sh
step "deploy: offline CLI installer tests" sh deploy/test-install-cli.sh
step "deploy: isolated engine upgrade tests" bash deploy/test-upgrade-engine.sh

# Machine config can turn incremental on for every profile; keep it off here.
step "rust: release build" env CARGO_INCREMENTAL=0 cargo build --workspace --release --locked
step "web: build" web run build

step "e2e: app demo (release engine and node, Chromium, mock VNC)" e2e

printf '\nAll quality gates passed:\n'
printf '  - %s\n' "${passed[@]}"
