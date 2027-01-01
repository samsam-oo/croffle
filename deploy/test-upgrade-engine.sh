#!/usr/bin/env bash
# Isolated orchestration regressions: Docker is a strict stand-in, never a daemon.
# Run: bash deploy/test-upgrade-engine.sh
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/bin"
export FAKE_IMAGE="sha256:$(printf '%064d' 1)"
export FAKE_OLD_IMAGE="sha256:$(printf '%064d' 2)"
cat >"$work/bin/docker" <<'DOCKER'
#!/usr/bin/env bash
set -euo pipefail
bad() { printf 'unexpected Docker operation: %s\n' "$*" >&2; exit 80; }
event() { printf '%s\n' "$1" >>"$CASE/events"; }
case $1 in
	image)
		[[ $* == 'image inspect --format {{.Id}} target:next' ]] || bad "$@"
		[[ $MODE != missing_image ]] || exit 1
		printf '%s\n' "$FAKE_IMAGE"
		;;
	create)
		[[ $* == "create --pull never --name test-engine-upgrade-lock --network none --entrypoint /usr/local/bin/true $FAKE_IMAGE" ]] || bad "$@"
		[[ ! -e $CASE/lock ]] || exit 1
		touch "$CASE/lock"
		event lock
		echo owned-lock
		;;
	inspect)
		[[ $# == 4 && $2 == --format ]] || bad "$@"
		format=$3 container=$4
		case $container in
			old) file=old ;;
			new) file=new ;;
			test-engine-upgrade-check) file=candidate ;;
			*) bad "$@" ;;
		esac
		[[ -f $CASE/$file ]] || exit 1
		case $format in
			'{{.State.Status}}') cat "$CASE/$file" ;;
			'{{.HostConfig.RestartPolicy.Name}}') echo unless-stopped ;;
			'{{index .Config.Labels "com.docker.compose.project"}}') echo test ;;
			'{{.Id}}') echo "$container" ;;
			'{{.Image}}')
				if [[ $container == old || ( $MODE == wrong_image && $file == candidate ) ||
					( $MODE == wrong_takeover_image && $file == new ) ]]; then
					echo "$FAKE_OLD_IMAGE"
				else echo "$FAKE_IMAGE"; fi ;;
			'{{.State.Running}}') [[ $(cat "$CASE/$file") != running ]] && echo false || echo true ;;
			'{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{else}}missing{{end}}')
				if [[ $file == candidate ]]; then
					case $MODE in
						migration_failure) echo 'exited unhealthy' ;;
						unhealthy) echo 'running unhealthy' ;;
						timeout) echo 'running starting' ;;
						*) event candidate-ready; echo 'running healthy' ;;
					esac
				elif [[ $MODE == takeover_failure ]]; then echo 'running unhealthy'
				else event serving-ready; echo 'running healthy'; fi ;;
			*) bad "$@" ;;
		esac
		;;
	rm)
		case $* in
			'rm --force test-engine-upgrade-check')
				[[ -e $CASE/candidate ]] || exit 1
				rm "$CASE/candidate"; event candidate-removed ;;
			'rm owned-lock') rm "$CASE/lock"; event unlock ;;
			*) bad "$@" ;;
		esac
		;;
	compose)
		shift
		# Original env, project and complete file list survive every operation,
		# including spaces. A final private file may only pin the engine image.
		[[ $1 == --env-file && $2 == "$CASE/env file" && $3 == -f && $4 == "$CASE/base file" && $5 == -p && $6 == test ]] || bad "$@"
		shift 6
		if [[ $1 == -f ]]; then
			grep -Fxq "    image: $FAKE_IMAGE" "$2" || bad 'unpinned image'
			shift 2
		fi
		case $* in
			'config --quiet') ;;
			'ps --all --quiet engine') [[ -e $CASE/new ]] && echo new || echo old ;;
			'stop --timeout 15 engine')
				event stop
				[[ $MODE != stop_failure ]] || exit 1
				if [[ $MODE == stubborn_old ]]; then exit 0; fi
				if [[ -e $CASE/new ]]; then echo exited >"$CASE/new"
				else echo exited >"$CASE/old"; fi ;;
			'run --detach --no-deps --name test-engine-upgrade-check engine upgrade-check')
				[[ $(cat "$CASE/old") == exited && ! -e $CASE/new ]] || bad 'overlapping engine'
				echo running >"$CASE/candidate"; event candidate-started
				[[ $MODE != run_failure ]] || exit 1
				if [[ $MODE == interrupted ]]; then
					read -r pid <"$CASE/upgrade.pid"
					[[ $pid =~ ^[1-9][0-9]+$ ]] || bad 'invalid upgrade PID'
					{
						IFS= read -r -d '' shell
						IFS= read -r -d '' script
					} <"/proc/$pid/cmdline" || bad 'cannot identify upgrade process'
					[[ $shell == /bin/bash && $script == "$UPGRADE_SCRIPT" ]] || bad 'wrong upgrade process'
					kill -TERM "$pid"
					event signalled-upgrade
				fi
				echo test-engine-upgrade-check ;;
			'up --detach --no-deps --no-build --pull never --force-recreate engine')
				[[ $(cat "$CASE/old") == exited && ! -e $CASE/candidate ]] || bad 'overlapping startup'
				grep -Fxq candidate-ready "$CASE/events" || bad 'takeover before readiness'
				echo running >"$CASE/new"; event takeover ;;
			*) bad "$@" ;;
		esac
		;;
	*) bad "$@" ;;
esac
DOCKER
chmod 0755 "$work/bin/docker"
# Even accidental network/service calls must fail, never escape the harness.
for tool in curl wget systemctl launchctl; do
	printf '#!/bin/sh\necho forbidden external tool >&2\nexit 90\n' >"$work/bin/$tool"
	chmod 0755 "$work/bin/$tool"
done
export PATH="$work/bin:$PATH"
export UPGRADE_SCRIPT="$root/scripts/upgrade-engine.sh"
passed=0
die() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }
run_case() {
	export MODE=$1 CASE="$work/$1"
	mkdir "$CASE"
	printf 'running\n' >"$CASE/old"
	[[ $MODE != offline ]] || echo exited >"$CASE/old"
	: >"$CASE/events"
	[[ $MODE != locked ]] || touch "$CASE/lock"
	[[ $MODE != stale_candidate ]] || echo running >"$CASE/candidate"
	result=0
	(
		printf '%s\n' "$BASHPID" >"$CASE/upgrade.pid"
		export CROFFLE_UPGRADE_WAIT_SECONDS=1
		exec /bin/bash "$UPGRADE_SCRIPT" target:next -- \
			--env-file "$CASE/env file" -f "$CASE/base file" -p test
	) >"$CASE/stdout" 2>"$CASE/stderr" &
	local child=$!
	wait "$child" || result=$?
	if [[ $MODE == interrupted ]]; then
		[[ $(cat "$CASE/upgrade.pid") == "$child" ]] && grep -Fxq signalled-upgrade "$CASE/events" ||
			die 'interruption did not signal the test child'
	fi
	if grep -q 'unexpected Docker operation' "$CASE/stderr"; then
		cat "$CASE/stderr" >&2; die "$MODE escaped the stand-in contract"
	fi
}
assert_stopped() {
	[[ $(cat "$CASE/old") == exited ]] || die "$MODE left old engine running"
	[[ ! -e $CASE/candidate ]] || die "$MODE left a staging process"
	[[ ! -e $CASE/lock ]] || die "$MODE leaked its lock"
	[[ ! -e $CASE/new || $(cat "$CASE/new") == exited ]] || die "$MODE left a failed replacement running"
}
ok() { passed=$((passed + 1)); printf 'ok: %s\n' "$1"; }

run_case success
[[ $result == 0 && $(cat "$CASE/new") == running ]] || die 'healthy replacement did not take over'
[[ $(cat "$CASE/old") == exited && ! -e $CASE/candidate && ! -e $CASE/lock ]] || die 'success left old/staging engine or lock'
ok 'health-gated pinned takeover; no overlapping writer or dependency startup'

run_case offline
[[ $result == 0 && $(cat "$CASE/new") == running && ! -e $CASE/candidate ]] ||
	die 'stopped installation could not upgrade after an offline backup'
ok 'already stopped engine upgrades without restarting the old image'

for mode in migration_failure unhealthy timeout wrong_image run_failure interrupted; do
	run_case "$mode"
	[[ $result != 0 && ! -e $CASE/new ]] || die "$mode switched before readiness"
	assert_stopped
	grep -q 'Migrations may have committed' "$CASE/stderr" || die "$mode omitted recovery warning"
	ok "$mode leaves old stopped, never switches, removes staging process"
done

for mode in takeover_failure wrong_takeover_image; do
	run_case "$mode"
	[[ $result != 0 ]] || die "$mode replacement accepted"
	assert_stopped
	ok "$mode is stopped, never downgraded automatically"
done

for mode in locked missing_image stale_candidate stop_failure stubborn_old; do
	run_case "$mode"
	[[ $result != 0 && $(cat "$CASE/old") == running && ! -e $CASE/new ]] || die "$mode changed serving engine"
	! grep -q candidate-started "$CASE/events" || die "$mode started a candidate"
	if [[ $mode != locked ]]; then [[ ! -e $CASE/lock ]] || die "$mode leaked lock"; fi
	if [[ $mode == stale_candidate ]]; then
		[[ -e $CASE/candidate ]] || die 'removed another attempt staging container'
	fi
	ok "$mode refuses takeover without touching another attempt"
done
printf '%d isolated upgrade tests passed\n' "$passed"
