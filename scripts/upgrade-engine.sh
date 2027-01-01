#!/usr/bin/env bash
# Checked, single-writer replacement. No builds, pulls or automatic rollback.
# See README.md#checked-compose-engine-upgrade. Requires Bash and Docker Compose.
set -euo pipefail

fail() { printf 'upgrade: %s\n' "$*" >&2; exit 1; }
usage() {
	printf 'Usage: bash scripts/upgrade-engine.sh LOCAL_IMAGE -- -f deploy/compose.yaml [Compose options]\n' >&2
	exit 2
}
[[ $# -ge 4 && $2 == -- && $1 != -* ]] || usage
target=$1
shift 2
compose_options=()
has_file=false
while (( $# )); do
	case $1 in
		-f|--file|--env-file|-p|--project-name|--project-directory|--profile)
			[[ $# -ge 2 && -n $2 && $2 != - && $2 != -* ]] || usage
			[[ $1 != -f && $1 != --file ]] || has_file=true
			compose_options+=("$1" "$2")
			shift 2
			;;
		*) usage ;;
	esac
done
$has_file || usage
wait_seconds=${CROFFLE_UPGRADE_WAIT_SECONDS:-90}
[[ $wait_seconds =~ ^[1-9][0-9]{0,2}$ && $wait_seconds -le 600 ]] ||
	fail 'CROFFLE_UPGRADE_WAIT_SECONDS must be 1..600'

dc() { docker compose "${compose_options[@]}" "$@"; }
# Quiet validation: never render interpolated configuration or credentials.
dc config --quiet
old=$(dc ps --all --quiet engine)
[[ -n $old && $old != *$'\n'* ]] || fail 'expected exactly one existing engine container'
case $(docker inspect --format '{{.State.Status}}' "$old") in
	running|exited) ;;
	*) fail 'existing engine must be running or stopped, not restarting/paused' ;;
esac
[[ $(docker inspect --format '{{.HostConfig.RestartPolicy.Name}}' "$old") == unless-stopped ]] ||
	fail 'engine restart policy must be unless-stopped for a fail-closed upgrade'
project=$(docker inspect --format '{{index .Config.Labels "com.docker.compose.project"}}' "$old")
[[ $project =~ ^[a-z0-9][a-z0-9_-]*$ ]] || fail 'missing Compose project label'
image=$(docker image inspect --format '{{.Id}}' "$target")
[[ $image =~ ^sha256:[a-f0-9]{64}$ ]] || fail 'target must resolve to a local image ID'
old_image=$(docker inspect --format '{{.Image}}' "$old")

# A stopped marker container is a daemon-wide lock, including remote Docker
# clients. An untrappable crash leaves it behind deliberately; never steal it.
lock=$(docker create --pull never --name "$project-engine-upgrade-lock" --network none \
	--entrypoint /usr/local/bin/true "$image") ||
	fail 'upgrade lock exists or cannot be created; inspect it before any manual recovery'
work=''
candidate=''
takeover=false
stopped=false
complete=false
cleanup() {
	status=$?
	trap - EXIT INT TERM
	set +e
	if ! $complete; then
		if $takeover; then
			dc stop --timeout 15 engine || printf 'upgrade: STOP FAILED; stop the new engine manually before recovery\n' >&2
		fi
		if $stopped; then
			printf 'upgrade: FAILED; no old-image restart attempted. Keep every engine stopped for recovery; verify this if a stop failed. Migrations may have committed. Do not restart an old image on this database.\n' >&2
			printf 'upgrade: previous image: %s; candidate image: %s\n' "$old_image" "$image" >&2
		fi
	fi
	if [[ -n $candidate ]]; then
		docker rm --force "$candidate" >/dev/null || {
			printf 'upgrade: candidate cleanup failed; remove it before retrying\n' >&2
			status=1
		}
	fi
	[[ -z $work ]] || rm -rf -- "$work"
	docker rm "$lock" >/dev/null || status=1
	exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
work=$(mktemp -d)
# Last override wins even when an operator file hardcodes an image. Neither
# tag movement nor an env-file value can change the checked image on takeover.
printf 'services:\n  engine:\n    image: %s\n    pull_policy: never\n    entrypoint: ["/usr/local/bin/croffle-engine"]\n    command: []\n' "$image" >"$work/image.yaml"
compose_options+=(-f "$work/image.yaml")
dc config --quiet
[[ $(dc ps --all --quiet engine) == "$old" ]] ||
	fail 'engine changed while acquiring the upgrade lock; retry'
if docker inspect --format '{{.Id}}' "$project-engine-upgrade-check" >/dev/null 2>&1; then
	fail 'a previous check container exists; inspect and remove it before retrying'
fi

wait_healthy() {
	local container=$1 deadline=$((SECONDS + wait_seconds)) state
	while (( SECONDS < deadline )); do
		state=$(docker inspect --format '{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{else}}missing{{end}}' "$container") || return 1
		case $state in
			'running healthy') return 0 ;;
			'running starting') sleep 1 ;;
			*) printf 'upgrade: container did not become ready (%s)\n' "$state" >&2; return 1 ;;
		esac
	done
	printf 'upgrade: readiness deadline exceeded\n' >&2
	return 1
}

printf 'upgrade: draining the old engine\n'
# Set before stop: a failed/interrupting stop must never trigger an automatic
# old-image restart. A successful return alone does not prove process exit.
stopped=true
dc stop --timeout 15 engine
[[ $(docker inspect --format '{{.State.Running}}' "$old") == false ]] ||
	fail 'old engine is still running; no candidate started'

printf 'upgrade: applying migrations and checking isolated readiness\n'
# No service ports, aliases, recovery or background workers. No dependency
# startup: in particular, no vendor CLI installer on the restart hot path.
candidate="$project-engine-upgrade-check"
dc run --detach --no-deps --name "$candidate" engine upgrade-check >/dev/null
[[ $(docker inspect --format '{{.Image}}' "$candidate") == "$image" ]] ||
	fail 'candidate image differs from the pinned image'
wait_healthy "$candidate" || fail 'candidate check failed; inspect its logs securely before retrying'
# Stop the check process before the real engine may own startup/recovery.
docker rm --force "$candidate" >/dev/null
candidate=''

printf 'upgrade: readiness passed; starting the checked engine\n'
takeover=true
dc up --detach --no-deps --no-build --pull never --force-recreate engine
current=$(dc ps --all --quiet engine)
[[ -n $current && $current != *$'\n'* ]] || fail 'expected exactly one replacement engine'
[[ $(docker inspect --format '{{.Image}}' "$current") == "$image" ]] ||
	fail 'replacement image differs from the checked image'
wait_healthy "$current" || fail 'replacement failed readiness'
complete=true
printf 'upgrade: complete. Persist the target image in your deployment configuration before the next Compose command.\n'
